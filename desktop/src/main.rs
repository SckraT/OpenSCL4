// A release build is a windowed program; a debug build keeps its console for the logs and the command line.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    openscq30_desktop::entry::main_entry()
}
