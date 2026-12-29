// A release build is a console program on purpose: cmd and PowerShell wait for a console application, so every
// subcommand keeps its exit code in %ERRORLEVEL% / $LASTEXITCODE. Window starts hide and release the console again
// before they open their window (desktop/src/entry.rs::release_console). A debug build keeps the console for logs.
fn main() -> std::process::ExitCode {
    openscq30_desktop::entry::main_entry()
}
