//! The headless command line: CI and the standalone CLI build run it. The public `openscl4` command in `desktop`
//! runs the same crate, with the Slint window as its no-argument action.

fn main() -> std::process::ExitCode {
    openscq30_cli::main_entry("openscl4-cli", false)
}
