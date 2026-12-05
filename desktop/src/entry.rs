//! The public `openscl4` command.
//!
//! A start without arguments opens the release window, `--desktop-pilot` opens the closed pilot, and every other
//! argument list runs the command line from `openscq30-cli`, including `--help`, `--version` and argument errors.
//! The headless `openscl4-cli` binary runs the same command line without this dispatch, so CI builds and runs the
//! command line without a graphics dependency.

use std::{ffi::OsString, process::ExitCode};

/// The public command name: help, usage errors, the version and shell completions show it.
pub const PROGRAM_NAME: &str = openscq30_cli::PROGRAM_NAME;

/// What the public command starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    /// No arguments: the release window.
    Desktop,
    /// `--desktop-pilot`: the closed pilot window instead of the release window.
    DesktopPilot,
    /// Any other argument list: the command line.
    CommandLine,
}

/// Selects the start from the arguments after the program name.
///
/// An empty argument list is the release window. `--desktop-pilot` keeps selecting the closed pilot wherever it
/// appears, as the pilot's own selector did. Everything else, help and argument errors included, belongs to the
/// command line, so `openscl4 --help` and `openscl4 list-models` behave exactly like the headless command line.
pub fn launch_from<I, S>(arguments: I) -> Launch
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut arguments = arguments.into_iter();
    let Some(first) = arguments.next() else {
        return Launch::Desktop;
    };
    if first.as_ref() == "--desktop-pilot"
        || arguments.any(|argument| argument.as_ref() == "--desktop-pilot")
    {
        Launch::DesktopPilot
    } else {
        Launch::CommandLine
    }
}

/// Runs the public command with the process arguments and returns the exit code the process should end with.
pub fn main_entry() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    match launch_from(&arguments) {
        Launch::Desktop => desktop(crate::run),
        Launch::DesktopPilot => desktop(crate::pilot::run),
        Launch::CommandLine => openscq30_cli::main_entry(),
    }
}

/// Runs a windowed start with the desktop log. The command line is not run through this: it sets up its own
/// tracing subscriber for its output instead of the desktop's console and file log.
fn desktop(launch: impl FnOnce() -> anyhow::Result<()>) -> ExitCode {
    if let Err(error) = start_logging() {
        eprintln!("Error: {error:?}");
        return ExitCode::FAILURE;
    }
    match launch() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error:?}");
            ExitCode::FAILURE
        }
    }
}

fn start_logging() -> anyhow::Result<()> {
    crate::logs::init()?;
    crate::logs::open_file(&crate::config_directory()?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Launch, launch_from};

    fn launch<const N: usize>(arguments: [&str; N]) -> Launch {
        launch_from(arguments)
    }

    #[test]
    fn no_arguments_open_the_desktop_window() {
        assert_eq!(Launch::Desktop, launch([]));
    }

    #[test]
    fn the_closed_pilot_flag_opens_the_pilot() {
        assert_eq!(Launch::DesktopPilot, launch(["--desktop-pilot"]));
        assert_eq!(Launch::DesktopPilot, launch(["-v", "--desktop-pilot"]));
        // only the exact flag selects the pilot
        assert_eq!(Launch::CommandLine, launch(["--pilot"]));
    }

    #[test]
    fn every_other_argument_list_runs_the_command_line() {
        for arguments in [
            &["list-models"][..],
            &["list-models", "--json"][..],
            &["--help"][..],
            &["--version"][..],
            &["-v", "pilot"][..],
            &["paired-devices", "list"][..],
            &[
                "device",
                "--mac-address",
                "00:00:00:00:00:00",
                "list-settings",
            ][..],
            // an unknown subcommand is the command line's usage error, not the window
            &["not-a-command"][..],
        ] {
            assert_eq!(
                Launch::CommandLine,
                launch_from(arguments.iter().copied()),
                "{arguments:?}"
            );
        }
    }
}
