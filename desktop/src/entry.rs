//! The public `openscl4` command.
//!
//! A release build is a console program, so `cmd` and PowerShell wait for it and keep the command's exit code on
//! `%ERRORLEVEL%` / `$LASTEXITCODE`. A start without arguments opens the release window and `--desktop-pilot` the
//! closed pilot; those window starts hide and release the console before showing their window. Every other argument
//! list runs the command line from `openscq30-cli`, including `--help`, `--version` and argument errors. The
//! headless `openscl4-cli` binary runs the same command line without this dispatch, so CI builds and runs it
//! without a graphics dependency.

use std::{ffi::OsString, process::ExitCode};

/// The public command name: help, usage errors, the version and shell completions show it.
const PUBLIC_COMMAND: &str = "openscl4";

/// What the public command starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Launch {
    /// No arguments: the release window.
    Desktop,
    /// `--desktop-pilot` as the only argument: the closed pilot window instead of the release window.
    DesktopPilot,
    /// Any other argument list: the command line.
    CommandLine,
}

/// Selects the start from the arguments after the program name.
///
/// An empty argument list is the release window, and the closed pilot is its own explicit mode: `--desktop-pilot`
/// selects it only when it is the whole argument list. Any other argument list, help and argument errors included,
/// belongs to the command line, so a command after `--desktop-pilot` is never hidden behind the pilot and
/// `openscl4 --help` behaves exactly like the headless command line.
fn launch_from<I, S>(arguments: I) -> Launch
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut arguments = arguments.into_iter();
    let Some(first) = arguments.next() else {
        return Launch::Desktop;
    };
    if first.as_ref() == "--desktop-pilot" && arguments.next().is_none() {
        Launch::DesktopPilot
    } else {
        Launch::CommandLine
    }
}

/// Runs the public command with the process arguments and returns the exit code the process should end with.
pub fn main_entry() -> ExitCode {
    let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
    match launch_from(&arguments) {
        Launch::Desktop => window(crate::run),
        Launch::DesktopPilot => window(crate::pilot::run),
        Launch::CommandLine => openscq30_cli::main_entry(PUBLIC_COMMAND, true),
    }
}

/// Runs a windowed start. A console program is waited for by the shell that started it; the window does not need
/// that console, so a release build hides and releases it first, and a start from Explorer or a shortcut does not
/// leave a console behind.
fn window(launch: impl FnOnce() -> anyhow::Result<()>) -> ExitCode {
    #[cfg(all(windows, not(debug_assertions)))]
    release_console();
    desktop(launch)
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

/// Hides and releases the console of a release build before a window opens. The Windows release program is a
/// console application so that a terminal waits for a subcommand and keeps its exit code; a window start does not
/// need the console, and from Explorer the console is this process's own window, which disappears when it is
/// released. A debug build keeps its console for the logs.
#[cfg(all(windows, not(debug_assertions)))]
fn release_console() {
    use windows::Win32::{
        System::Console::{FreeConsole, GetConsoleWindow},
        UI::WindowsAndMessaging::{SW_HIDE, ShowWindow},
    };

    // SAFETY: GetConsoleWindow reads this process's console window and returns null without a console; ShowWindow
    // only hides that window, and FreeConsole only detaches this process from its console. Both calls leave a
    // console that the parent shell owns untouched, and failures are ignored because a window must still open.
    unsafe {
        let console = GetConsoleWindow();
        if !console.is_invalid() {
            let _ = ShowWindow(console, SW_HIDE);
        }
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
    fn no_arguments_open_the_desktop_window() {
        assert_eq!(Launch::Desktop, launch([]));
    }

    #[test]
    fn the_closed_pilot_is_its_own_explicit_mode() {
        assert_eq!(Launch::DesktopPilot, launch(["--desktop-pilot"]));
        // The flag is not a modifier: it must not hide a command line, its help or its errors.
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
            // a command named like the pilot flag is still the command line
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
