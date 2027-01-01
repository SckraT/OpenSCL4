//! The Slint window and tray share one modular session.

#[cfg(test)]
mod accessibility;
mod app;
mod art;
mod config;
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
#[cfg(test)]
mod page_width_layout;
pub mod pilot;
mod presentation;
#[cfg(test)]
mod responsive_layout;
#[cfg(test)]
mod section_page_layout;
mod single_instance;
mod system_settings;
#[cfg(test)]
mod test_window;
pub mod tray_window;
#[cfg(test)]
mod ui_kit_layout;
mod view;
mod window_chrome;

use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use anyhow::{Context, ensure};
pub use pilot::run;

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
/// The debug virtual opener requires its own existing directory below the system temporary directory.
pub fn config_directory() -> anyhow::Result<PathBuf> {
    let requested = std::env::var_os("OPENSCL4_CONFIG_DIR");
    if cfg!(debug_assertions)
        && let Some(test_opener) = std::env::var_os("OPENSCL4_PILOT_TEST_OPENER")
    {
        ensure!(
            !test_opener.is_empty(),
            "OPENSCL4_PILOT_TEST_OPENER requires a non-empty value"
        );
        ensure!(
            std::env::var_os("OPENSCL4_PILOT_WINDOW").is_none(),
            "OPENSCL4_PILOT_TEST_OPENER requires the main window (unset OPENSCL4_PILOT_WINDOW)"
        );
        let standard = dirs::config_dir().map(|directory| directory.join("openscl4"));
        return isolated_test_config_directory(
            requested.as_deref(),
            &std::env::temp_dir(),
            standard.as_deref(),
        );
    }
    match requested {
        Some(dir) => Ok(PathBuf::from(dir)),
        None => Ok(dirs::config_dir()
            .context("no config folder")?
            .join("openscl4")),
    }
}

fn isolated_test_config_directory(
    requested: Option<&OsStr>,
    temporary: &Path,
    standard: Option<&Path>,
) -> anyhow::Result<PathBuf> {
    const REQUIRED: &str = "OPENSCL4_PILOT_TEST_OPENER requires OPENSCL4_CONFIG_DIR to name an existing absolute directory below the system temporary directory";
    let directory = requested.map(Path::new).filter(|path| path.is_absolute());
    let directory = directory
        .context(REQUIRED)?
        .canonicalize()
        .context(REQUIRED)?;
    let temporary = temporary.canonicalize().context(REQUIRED)?;
    ensure!(
        directory.is_dir() && directory != temporary && directory.starts_with(&temporary),
        REQUIRED
    );
    if let Some(standard) = standard.and_then(|path| path.canonicalize().ok()) {
        ensure!(
            !directory.starts_with(standard),
            "OPENSCL4_PILOT_TEST_OPENER requires a directory separate from the regular OpenSCL4 configuration"
        );
    }
    Ok(directory)
}

#[cfg(test)]
mod config_directory_tests {
    use super::*;

    #[test]
    fn the_virtual_opener_requires_an_isolated_configuration_directory() {
        let directory = tempfile::tempdir().expect("temporary test parent");
        let temporary = directory.path().join("temp");
        let isolated = temporary.join("uia");
        let standard = temporary.join("config").join("openscl4");
        let standard_child = standard.join("nested");
        std::fs::create_dir_all(&isolated).expect("isolated configuration directory");
        std::fs::create_dir_all(&standard_child).expect("stand-in for the regular configuration");
        let default_alias = isolated.join("..").join("config").join("openscl4");

        for requested in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("relative")),
            Some(temporary.as_os_str()),
            Some(directory.path().as_os_str()),
            Some(temporary.join("missing").as_os_str()),
            Some(standard.as_os_str()),
            Some(default_alias.as_os_str()),
            Some(standard_child.as_os_str()),
        ] {
            assert!(
                isolated_test_config_directory(requested, &temporary, Some(&standard)).is_err(),
                "the virtual opener must reject {requested:?}"
            );
        }
        assert_eq!(
            isolated
                .canonicalize()
                .expect("absolute isolated directory"),
            isolated_test_config_directory(Some(isolated.as_os_str()), &temporary, Some(&standard))
                .expect("an existing configuration directory below the temporary root is accepted")
        );
    }
}
