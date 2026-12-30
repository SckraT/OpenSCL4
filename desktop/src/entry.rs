//! The public `openscl4` command.
//!
//! A release build is a console program, so `cmd` and PowerShell wait for it and keep the command's exit code on
//! `%ERRORLEVEL%` / `$LASTEXITCODE`. A plain start opens the Slint window and releases the console.
//! Any argument goes to `openscq30-cli`, including help and argument errors. The
//! headless `openscl4-cli` binary runs the same command line without this dispatch, so CI builds and runs it
//! without a graphics dependency.

use std::process::ExitCode;

/// The public command name: help, usage errors, the version and shell completions show it.
const PUBLIC_COMMAND: &str = "openscl4";

/// What the public command starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
    /// The standard Slint window using the modular session.
    ModularDesktop,
    /// Any other argument list: the command line.
    CommandLine,
}

/// Selects the start from the arguments after the program name.
fn launch_from(arguments: impl IntoIterator) -> Launch {
    if arguments.into_iter().next().is_none() {
        Launch::ModularDesktop
    } else {
        Launch::CommandLine
    }
}

/// Runs the public command with the process arguments.
pub fn main_entry() -> ExitCode {
    match launch_from(std::env::args_os().skip(1)) {
        Launch::ModularDesktop => window(),
        Launch::CommandLine => openscq30_cli::main_entry(PUBLIC_COMMAND, true),
    }
}

/// Only a window start releases the console and opens the desktop log. The CLI sets up its own tracing.
fn window() -> ExitCode {
    #[cfg(all(windows, not(debug_assertions)))]
    release_console();
    match start_logging().and_then(|()| crate::run()) {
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

/// Releases the console of a release build before a window opens. The Windows release program is a console
/// application so that a terminal waits for a subcommand and keeps its exit code; a window start does not need the
/// console. Only this process detaches: a console shared with the shell that started the window stays visible, and a
/// console created for this process alone closes when it is released. A debug build keeps its console for the logs.
#[cfg(all(windows, not(debug_assertions)))]
fn release_console() {
    use windows::Win32::System::Console::FreeConsole;

    // SAFETY: FreeConsole only detaches this process from its console. It never touches another process's console
    // window, and a shared console stays open because the shell remains attached to it. A failure is ignored
    // because the window must open even when there is no console.
    unsafe {
        let _ = FreeConsole();
    }
}

#[cfg(test)]
mod tests {
    use super::{Launch, launch_from};

    fn launch<const N: usize>(arguments: [&str; N]) -> Launch {
        launch_from(arguments)
    }

    #[test]
    fn no_arguments_open_the_modular_window() {
        assert_eq!(Launch::ModularDesktop, launch([]));
    }

    #[test]
    fn retired_window_options_always_reach_the_command_line() {
        assert_eq!(Launch::CommandLine, launch(["--desktop-pilot"]));
        assert_eq!(Launch::CommandLine, launch(["--pilot"]));
        assert_eq!(
            Launch::CommandLine,
            launch(["--desktop-pilot", "list-models"])
        );
        assert_eq!(
            Launch::CommandLine,
            launch(["list-models", "--desktop-pilot"])
        );
        assert_eq!(Launch::CommandLine, launch(["--desktop-pilot", "--help"]));
    }

    #[test]
    fn subcommands_and_their_help_belong_to_the_command_line() {
        for arguments in [
            &["list-models"][..],
            &["list-models", "--json"][..],
            &["--help"][..],
            &["--version"][..],
            &["-v", "scenario"][..],
            &["paired-devices", "list"][..],
            &[
                "device",
                "--mac-address",
                "00:00:00:00:00:00",
                "list-settings",
            ][..],
            // an unknown subcommand is the command line's usage error, not the window
            &["not-a-command"][..],
            &[""][..],
            &["--desktop-pilot", "device", "--bad-option"][..],
        ] {
            assert_eq!(
                Launch::CommandLine,
                launch_from(arguments.iter().copied()),
                "{arguments:?}"
            );
        }
    }
}
