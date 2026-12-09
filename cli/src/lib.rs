//! The command line behind the public `openscl4` command.
//!
//! `openscl4` opens the Slint window when it is started without arguments; every subcommand runs here. The
//! desktop client links this crate and dispatches to it, while the headless `openscl4-cli` binary runs only this
//! code, so the command line builds and runs without a graphics dependency. Each binary names itself in help,
//! usage errors, the version and shell completions.

mod cli;
mod fmt;
mod parse;
mod session;
// The settings catalog is the user-facing mapping from the modular device state to the legacy setting ids,
// availability and commands. The closed desktop pilot shows the same settings, so it reads this one mapping
// instead of keeping a second copy in `desktop/src/`: the ids, option codes and write commands are the contract
// both clients share. Only the catalog is public; the rest of the command line's modules stay private.
pub use session::catalog;
mod virtual_device;

use std::{ffi::OsString, path::PathBuf, process::ExitCode};

use anyhow::anyhow;
use clap::ArgMatches;
use dirs::config_dir;
use openscq30_lib::OpenSCQ30Session;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::{EnvFilter, filter::filter_fn, prelude::*};

/// Runs the command line from the process arguments and returns the exit code the process should end with.
///
/// `program_name` is what help, usage errors, the version and completions call the command: the public desktop
/// binary passes `openscl4`, the headless binary `openscl4-cli`. `has_window` tells the help which kind of build
/// this is: the desktop command opens a window when it is started without arguments, the headless build does not.
pub fn main_entry(program_name: &'static str, has_window: bool) -> ExitCode {
    run(program_name, has_window, std::env::args_os())
}

/// Parses `arguments` (the program name first) and runs the selected subcommand.
///
/// `--help`, `--version` and argument errors keep clap's exit codes: 0 after printing help or the version, 2 for
/// a usage error.
fn run<I, T>(program_name: &'static str, has_window: bool, arguments: I) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let matches = match cli::build(program_name, has_window).try_get_matches_from(arguments) {
        Ok(matches) => matches,
        Err(error) => {
            let exit_code = error.exit_code();
            let _ = error.print();
            return ExitCode::from(u8::try_from(exit_code).unwrap_or(1));
        }
    };
    // Keep the multi-thread runtime the command line had as a binary: the session commands drive transports and
    // their tasks from it, and the desktop command line shares this entry point.
    // Keep the multi-thread runtime the command line had as a binary: the session commands drive transports and
    // their tasks from it, and the desktop command line shares this entry point.
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("Error: {error}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(run_matches(&matches, program_name, has_window))
}

async fn run_matches(
    matches: &ArgMatches,
    program_name: &'static str,
    has_window: bool,
) -> ExitCode {
    if let Err(err) = initialize_logging(matches) {
        eprintln!("Logging error: {err:?}");
        return ExitCode::FAILURE;
    }

    if let Err(err) = cli::handle(matches, program_name, has_window).await {
        if matches.get_count("verbose") > 0 || matches.get_flag("debug-errors") {
            eprintln!("Error: {err:?}");
        } else {
            // display anyhow context chain on one line
            eprintln!("Error: {err:#}");
        }
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

pub(crate) async fn openscq30_session() -> anyhow::Result<OpenSCQ30Session> {
    OpenSCQ30Session::new(database_path()?)
        .await
        .map_err(Into::into)
}

/// The sqlite database the command line keeps its saved devices and profiles in.
pub(crate) fn database_path() -> anyhow::Result<PathBuf> {
    match std::env::var_os("OPENSCQ30_DATABASE_PATH") {
        Some(path) => Ok(PathBuf::from(path)),
        None => Ok(config_dir()
            .ok_or_else(|| anyhow!("failed to find config dir"))?
            .join("openscq30")
            .join("database.sqlite")),
    }
}

fn initialize_logging(matches: &ArgMatches) -> anyhow::Result<()> {
    let log_level_filter = match matches.get_count("verbose") {
        0 => None,
        1 => Some(LevelFilter::WARN),
        2 => Some(LevelFilter::INFO),
        3 => Some(LevelFilter::DEBUG),
        _ => Some(LevelFilter::TRACE),
    };

    if let Some(log_level_filter) = log_level_filter {
        // The session commands open native Bluetooth transports, and those
        // libraries may trace device addresses and D-Bus paths. Only this
        // repository's own session crates may log in those modes.
        let session_command = matches!(matches.subcommand_name(), Some("pilot" | "device"));
        let output = tracing_subscriber::fmt::layer()
            .with_file(true)
            .with_line_number(true)
            .with_target(true)
            .with_writer(std::io::stderr)
            .pretty()
            .with_filter(filter_fn(move |metadata| {
                !session_command || metadata.target().starts_with("openscl4_")
            }));
        tracing_subscriber::registry()
            .with(
                EnvFilter::builder()
                    .with_default_directive(log_level_filter.into())
                    .from_env()?,
            )
            .with(output)
            .init();
    }
    Ok(())
}
