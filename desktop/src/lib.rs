//! OpenSCL4 desktop client. The window is described in ui/*.slint; `model` works out what it shows from the device,
//! `controller` talks to the device, and `app` keeps the window up to date.

#[cfg(test)]
mod accessibility;
mod app;
mod art;
mod config;
mod controller;
mod curve;
pub mod entry;
mod equalizer;
#[cfg(any(target_os = "linux", test))]
mod linux_appearance;
#[cfg(any(target_os = "linux", test))]
mod linux_scale;
#[cfg(any(target_os = "linux", test))]
mod linux_tray;
pub mod logs;
pub mod messages;
pub mod model;
mod models;
mod overview;
#[cfg(test)]
mod overview_layout;
pub mod pilot;
mod presentation;
mod presets;
#[cfg(test)]
mod responsive_layout;
mod rows;
#[cfg(test)]
mod section_page_layout;
mod single_instance;
mod system_settings;
#[cfg(test)]
mod test_window;
pub mod tray_window;
mod view;
mod window_chrome;

use anyhow::Context;
use slint::ComponentHandle;

slint::include_modules!();

mod tray_ui {
    include!(concat!(env!("OUT_DIR"), "/tray.rs"));
}
pub use tray_ui::{Tray, TrayPreset};

// The compact tray panel (#441) is a root component of its own: its theme, content scale and language are that
// compilation unit's globals, separate from the window's. W7 places it through the separate `tray_panel_window_ui`
// wrapper below, whose host sets that window unit's own Theme/PaletteChoice globals.
pub mod tray_panel_ui {
    include!(concat!(env!("OUT_DIR"), "/tray_panel.rs"));
}
pub use tray_panel_ui::{
    TrayPanel, TrayPanelBattery, TrayPanelConnection, TrayPanelMode, TrayPanelPreset,
};

// The frameless Window wrapper around the panel (#445): its own compilation unit because a Slint unit exporting
// a Window only generates code for its window components. Its Theme/PaletteChoice globals are separate from both
// the main window and the standalone panel unit.
pub mod tray_panel_window_ui {
    include!(concat!(env!("OUT_DIR"), "/tray_panel_window.rs"));
}
pub use tray_panel_window_ui::TrayPanelWindow;

/// Where the app keeps its database, settings and logs. `OPENSCL4_CONFIG_DIR` overrides it.
pub fn config_directory() -> anyhow::Result<std::path::PathBuf> {
    match std::env::var_os("OPENSCL4_CONFIG_DIR") {
        Some(dir) => Ok(std::path::PathBuf::from(dir)),
        None => Ok(dirs::config_dir()
            .context("no config folder")?
            .join("openscl4")),
    }
}

/// Opens the main window and runs until it is closed.
pub fn run() -> anyhow::Result<()> {
    // before the window: Slint reads the scale factor when it makes it
    #[cfg(target_os = "linux")]
    linux_scale::init();
    window_chrome::init(app::keep_title_bar)?;
    let config_dir = config_directory()?;
    let window = AppWindow::new()?;
    #[cfg(windows)]
    single_instance::hold_setup_mutex();
    if !single_instance::claim(&config_dir, app::show_from_elsewhere) {
        return Ok(());
    }
    // OPENSCQ30_SIZE=1280x820 opens the window at that size, for screenshots; debug builds only
    if cfg!(debug_assertions)
        && let Some((width, height)) = std::env::var("OPENSCQ30_SIZE").ok().and_then(|size| {
            let (w, h) = size.split_once('x')?;
            Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
        })
    {
        window
            .window()
            .set_size(slint::LogicalSize::new(width, height));
    }
    app::start(&window, &config_dir)?;
    let result = (|| {
        window.show()?;
        tracing::debug!(
            "window {:?} at scale {}",
            window.window().size(),
            window.window().scale_factor()
        );
        app::shown();
        slint::run_event_loop()
    })();
    app::stop();
    result?;
    Ok(())
}
