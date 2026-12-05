//! The public `openscl4` command.
//!
//! A start without arguments opens the release window, `--desktop-pilot` opens the closed pilot, and every other
//! argument list runs the command line from `openscq30-cli`, including `--help`, `--version` and argument errors.
//! The headless `openscl4-cli` binary runs the same command line without this dispatch, so CI builds and runs the
//! command line without a graphics dependency.

use std::{ffi::OsString, process::ExitCode};

/// The public command name: help, usage errors, the version and shell completions show it.
const PUBLIC_COMMAND: &str = "openscl4";

/// What the public command starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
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
fn launch_from<I, S>(arguments: I) -> Launch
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
        Launch::CommandLine => {
            #[cfg(windows)]
            attach_parent_console();
            openscq30_cli::main_entry(PUBLIC_COMMAND)
        }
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

/// A release build is a windowed program, so it has no console of its own. The command line still has to print
/// into the terminal that started it: attach to that terminal's console and point the standard streams at it,
/// unless the caller redirected them (pipes, files) — those keep their handles, so scripts and CI read the output
/// exactly as before.
#[cfg(windows)]
fn attach_parent_console() {
    use std::{fs::OpenOptions, os::windows::io::AsRawHandle};

    use windows::Win32::{
        Foundation::HANDLE,
        System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE,
            STD_OUTPUT_HANDLE, SetStdHandle,
        },
    };

    /// Whether the process was given a usable standard stream. A windowed program started from Explorer gets
    /// neither; one started from a terminal gets the terminal's handles.
    fn has_stream(which: STD_HANDLE) -> bool {
        let handle = unsafe { GetStdHandle(which) };
        handle.is_ok_and(|handle| {
            let raw = handle.0 as isize;
            raw != 0 && raw != -1
        })
    }

    let stdout = has_stream(STD_OUTPUT_HANDLE);
    let stderr = has_stream(STD_ERROR_HANDLE);
    // Attach even when handles were inherited: a console handle from the parent only works after the child is
    // attached to that console. Without a parent console (Explorer, a service) the call fails and nothing changes.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
    if stdout && stderr {
        return;
    }
    let Ok(console) = OpenOptions::new().read(true).write(true).open("CONOUT$") else {
        return;
    };
    let handle = HANDLE(console.as_raw_handle());
    unsafe {
        if !stdout {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, handle);
        }
        if !stderr {
            let _ = SetStdHandle(STD_ERROR_HANDLE, handle);
        }
    }
    // The standard handles have to stay valid for the whole process; Rust reads them on first use.
    std::mem::forget(console);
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
