// A release build is a windowed program; a debug build keeps its console for the logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> anyhow::Result<()> {
    openscq30_desktop::logs::init()?;
    openscq30_desktop::logs::open_file(&openscq30_desktop::config_directory()?);
    // The closed pilot is a separate entry point: it opens its own window and modular session instead of the
    // release window and its legacy controller.
    if openscq30_desktop::pilot::requested(std::env::args().skip(1)) {
        return openscq30_desktop::pilot::run();
    }
    openscq30_desktop::run()
}
