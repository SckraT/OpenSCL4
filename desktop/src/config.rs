//! The app's own settings, kept in openscl4-config.toml next to its database.
//!
//! A save writes the document to a temporary file beside the settings and renames it over the old document, so
//! an interrupted save leaves the previous document instead of a partial one.

use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::model::device_art::EarbudsColor;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppTheme {
    /// As in the system
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Accent {
    #[default]
    Purple,
    Sage,
    Rose,
}

/// How sound modes are shown on devices that have the 1 to 11 scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SoundModeView {
    Tiles,
    #[default]
    Scale,
}

/// How much larger the window draws its text and shapes than at 100%. The window keeps its size, so a larger scale
/// shows less of the content at once, as zooming a page does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ContentScale {
    #[default]
    #[serde(rename = "100")]
    Percent100,
    #[serde(rename = "110")]
    Percent110,
    #[serde(rename = "125")]
    Percent125,
}

impl ContentScale {
    /// The choice's place on the settings page, from 0 to 2.
    pub fn index(self) -> i32 {
        match self {
            Self::Percent100 => 0,
            Self::Percent110 => 1,
            Self::Percent125 => 2,
        }
    }

    /// The choice at that place on the settings page.
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Percent110,
            2 => Self::Percent125,
            _ => Self::Percent100,
        }
    }

    /// What the theme multiplies its sizes by.
    pub fn factor(self) -> f32 {
        match self {
            Self::Percent100 => 1.0,
            Self::Percent110 => 1.1,
            Self::Percent125 => 1.25,
        }
    }
}

/// What the tray icon's menu shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TrayItems {
    pub battery: bool,
    pub modes: bool,
    pub airplane_mode: bool,
    pub presets: bool,
    pub ldac: bool,
}

impl Default for TrayItems {
    fn default() -> Self {
        Self {
            battery: true,
            modes: true,
            airplane_mode: true,
            presets: true,
            ldac: true,
        }
    }
}

impl TrayItems {
    /// Applies one settings-page switch: 0 battery, 1 modes, 2 presets, 3 LDAC, 4 Airplane Mode in the tray.
    /// The indices stay stable even where LDAC is hidden on Windows, and an index outside that range changes
    /// nothing. Returns whether the index named a switch.
    pub fn set(&mut self, index: i32, enabled: bool) -> bool {
        match index {
            0 => self.battery = enabled,
            1 => self.modes = enabled,
            2 => self.presets = enabled,
            3 => self.ldac = enabled,
            4 => self.airplane_mode = enabled,
            _ => return false,
        }
        true
    }

    /// The one rule for optional tray-menu items and tray-panel sections: a section may be shown only while the
    /// icon is actually hosted, the user enabled it, and the confirmed model or surface can offer it.
    ///
    /// Windows never shows LDAC here, even with `ldac = true` saved and an LDAC-capable model. Linux keeps the
    /// previous behaviour. This only computes visibility and never changes the saved `TrayItems`. The tray panel
    /// has no LDAC section and maps only `battery`, `modes` and `presets`.
    pub fn visibility(
        &self,
        platform: TrayPlatform,
        hosted: bool,
        capabilities: TrayCapabilities,
    ) -> TrayVisibility {
        let shown = |enabled: bool, supported: bool| hosted && enabled && supported;
        TrayVisibility {
            battery: shown(self.battery, capabilities.battery),
            modes: shown(self.modes, capabilities.modes),
            presets: shown(self.presets, capabilities.presets),
            ldac: platform.offers_ldac() && shown(self.ldac, capabilities.ldac),
        }
    }
}

/// The desktop platform whose tray policy applies. The rule takes the platform as a value so tests on either host
/// cover both Windows and Linux; [`Self::current`] selects the compile target in production.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayPlatform {
    Windows,
    Linux,
}

impl TrayPlatform {
    /// The platform this build runs on. The desktop ships on Windows and Linux.
    pub const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else {
            Self::Linux
        }
    }

    /// Whether LDAC may be offered in the tray and in the tray settings composition. Windows never offers it
    /// there; Linux keeps the tray choice as before. The device pages are not affected by this rule.
    pub const fn offers_ldac(self) -> bool {
        matches!(self, Self::Linux)
    }
}

/// What the confirmed model and the current tray surface can actually offer.
///
/// The caller derives these flags from data it already has and leaves a flag false when the confirmed snapshot,
/// model or surface does not provide that section. `ldac` means the confirmed model reports LDAC, not that LDAC
/// is currently enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayCapabilities {
    pub battery: bool,
    pub modes: bool,
    pub presets: bool,
    pub ldac: bool,
}

/// The optional sections a tray surface may show after the user's settings, a hosted icon and the confirmed
/// model's capabilities are applied. `ldac` is only the native menu's optional item: the tray panel has no LDAC
/// section and maps only `battery`, `modes` and `presets`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayVisibility {
    pub battery: bool,
    pub modes: bool,
    pub presets: bool,
    pub ldac: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub theme: AppTheme,
    pub accent: Accent,
    /// How much larger the window draws its content; 100% otherwise.
    pub content_scale: ContentScale,
    /// None follows the theme.
    pub earbuds_color: Option<EarbudsColor>,
    pub sound_mode_view: SoundModeView,
    pub one_earbud_badge: bool,
    /// A language such as "ru", or None for the system's.
    pub language: Option<String>,
    /// As OverviewLayout::serialize writes it.
    pub overview_layout: Option<String>,
    /// The quick toggles chosen for each device model.
    pub quick_toggles: HashMap<String, Vec<String>>,
    /// The device opened last, by its address.
    pub last_device: Option<String>,
    /// The icon in the notification area.
    pub tray: bool,
    pub tray_items: TrayItems,
    /// Closing the window leaves the app in the notification area, while the icon is there.
    pub close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: AppTheme::default(),
            accent: Accent::default(),
            content_scale: ContentScale::default(),
            earbuds_color: None,
            sound_mode_view: SoundModeView::default(),
            one_earbud_badge: true,
            language: None,
            overview_layout: None,
            quick_toggles: HashMap::new(),
            last_device: None,
            tray: true,
            tray_items: TrayItems::default(),
            close_to_tray: true,
        }
    }
}

pub struct Config {
    path: PathBuf,
    pub settings: Settings,
}

impl Config {
    /// The saved settings, or the defaults when there are none or they can not be read.
    pub fn load(path: PathBuf) -> Self {
        let settings = match fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|err| {
                tracing::warn!("ignoring unreadable settings in {}: {err}", path.display());
                Settings::default()
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(err) => {
                tracing::warn!("could not read {}: {err}", path.display());
                Settings::default()
            }
        };
        Self { path, settings }
    }

    pub fn save(&self) {
        let result = toml::to_string_pretty(&self.settings)
            .map_err(anyhow::Error::from)
            .and_then(|text| write_atomically(&self.path, &text));
        if let Err(err) = result {
            tracing::error!(
                "could not save settings to {}: {err:?}",
                self.path.display()
            );
        }
    }
}

/// Writes `text` beside `path` and replaces `path` with it in one rename, once the complete document is on
/// disk.
///
/// The temporary file is in the same directory, so the rename stays on one volume, and the rename replaces the
/// existing document, including on Windows.
fn write_atomically(path: &Path, text: &str) -> anyhow::Result<()> {
    write_atomically_with(path, text, |staged, path| {
        staged.persist(path).map_err(|error| error.error)?;
        Ok(())
    })
}

/// [`write_atomically`] with the replacement of the document exposed, so a test can fail the save after the
/// complete new document is staged and check that the previous document survives. Production always replaces
/// the document with one rename.
fn write_atomically_with(
    path: &Path,
    text: &str,
    replace: impl FnOnce(NamedTempFile, &Path) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let directory = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(directory)?;

    let mut staged = NamedTempFile::new_in(directory)?;
    staged.write_all(text.as_bytes())?;
    // The complete document reaches the disk before the rename publishes it: a crash after the rename leaves
    // the new document, a crash before it leaves the old one.
    staged.as_file().sync_all()?;
    replace(staged, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the temporary files a save stages beside the settings document.
    fn temporary_siblings(directory: &Path) -> Vec<String> {
        let mut names = fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".tmp"))
            .collect::<Vec<_>>();
        names.sort_unstable();
        names
    }

    #[test]
    fn settings_survive_saving_and_missing_ones_get_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut config = Config::load(path.clone());
        assert_eq!(Settings::default(), config.settings);
        config.settings.theme = AppTheme::Dark;
        config.settings.tray = false;
        config.settings.close_to_tray = false;
        config.settings.tray_items.modes = false;
        config
            .settings
            .quick_toggles
            .insert("SoundcoreA3954".to_string(), vec!["ldac".to_string()]);
        config.save();
        assert_eq!(config.settings, Config::load(path.clone()).settings);

        fs::write(&path, "theme = \"light\"\n").unwrap();
        let loaded = Config::load(path);
        assert_eq!(AppTheme::Light, loaded.settings.theme);
        assert!(loaded.settings.one_earbud_badge);
        assert!(loaded.settings.tray && loaded.settings.close_to_tray);
        assert_eq!(TrayItems::default(), loaded.settings.tray_items);
        assert!(loaded.settings.tray_items.ldac);
        let partial: Settings = toml::from_str("[trayItems]\nldac = false\n").unwrap();
        assert!(!partial.tray_items.ldac);
        assert!(
            partial.tray_items.battery
                && partial.tray_items.modes
                && partial.tray_items.presets
                && partial.tray_items.airplane_mode
        );
    }

    #[test]
    fn content_scale_is_100_percent_by_default_and_survives_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let mut config = Config::load(path.clone());
        assert_eq!(ContentScale::Percent100, config.settings.content_scale);
        config.settings.content_scale = ContentScale::Percent125;
        config.save();
        assert_eq!(
            ContentScale::Percent125,
            Config::load(path.clone()).settings.content_scale
        );

        // a file written before the setting existed
        fs::write(&path, "theme = \"dark\"\n").unwrap();
        assert_eq!(
            ContentScale::Percent100,
            Config::load(path).settings.content_scale
        );

        // the settings page's three choices, there and back
        for scale in [
            ContentScale::Percent100,
            ContentScale::Percent110,
            ContentScale::Percent125,
        ] {
            assert_eq!(scale, ContentScale::from_index(scale.index()));
        }
        assert_eq!(ContentScale::Percent100, ContentScale::from_index(7));
        assert_eq!(1.0_f32, ContentScale::Percent100.factor());
        assert_eq!(1.25_f32, ContentScale::Percent125.factor());
    }

    /// A save that fails before the rename publishes nothing: the previous document stays as it was, and the
    /// staged temporary file is removed.
    #[test]
    fn an_interrupted_save_keeps_the_previous_settings_document() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        let mut config = Config::load(path.clone());
        config.settings.theme = AppTheme::Dark;
        config.save();
        let previous = fs::read(&path).unwrap();

        // The complete new document is staged beside the old one, and the save fails before the rename that
        // would make it the settings document.
        let error = write_atomically_with(&path, "theme = \"light\"\n", |staged, destination| {
            assert_eq!(
                Some(directory.path()),
                staged.path().parent(),
                "the new document is staged beside the old one"
            );
            assert_eq!(
                path.as_path(),
                destination,
                "it replaces the settings document"
            );
            Err(anyhow::anyhow!("the document could not be replaced"))
        })
        .expect_err("the interrupted save reports its error");
        assert_eq!("the document could not be replaced", error.to_string());
        assert_eq!(
            previous,
            fs::read(&path).unwrap(),
            "the previous settings document is untouched"
        );
        assert_eq!(
            AppTheme::Dark,
            Config::load(path).settings.theme,
            "the previous settings are what loads"
        );
        assert_eq!(
            Vec::<String>::new(),
            temporary_siblings(directory.path()),
            "the staged document is removed"
        );
    }

    /// A destination that can not be replaced reports its error instead of leaving a partial document or a
    /// staged temporary file behind.
    #[test]
    fn a_failed_replace_reports_the_error_and_leaves_no_temporary_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        // A directory can not be replaced by a file, the way a destination that is held open can not.
        fs::create_dir(&path).unwrap();

        let error = write_atomically(&path, "theme = \"light\"\n")
            .expect_err("the failed replace is reported");
        assert!(
            error.downcast_ref::<std::io::Error>().is_some(),
            "the underlying I/O error is kept: {error}"
        );
        assert!(path.is_dir(), "the destination is left as it was");
        assert_eq!(
            Vec::<String>::new(),
            temporary_siblings(directory.path()),
            "the staged document is removed"
        );
    }

    /// A missing or unreadable document keeps giving the defaults: the start does not fail and the document is
    /// not rewritten.
    #[test]
    fn a_missing_or_unreadable_document_gives_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        assert_eq!(
            Settings::default(),
            Config::load(path.clone()).settings,
            "a missing document gives the defaults"
        );

        for document in [
            // a value this build does not know
            "theme = \"ultraviolet\"\n",
            // a truncated document from an older write
            "[trayItems\n",
        ] {
            fs::write(&path, document).unwrap();
            assert_eq!(
                Settings::default(),
                Config::load(path.clone()).settings,
                "an unreadable document gives the defaults: {document:?}"
            );
        }

        fs::write(&path, [0xff, 0xfe]).unwrap();
        let unreadable = fs::read(&path).unwrap();
        assert_eq!(
            Settings::default(),
            Config::load(path.clone()).settings,
            "a document that is not text gives the defaults"
        );
        assert_eq!(
            unreadable,
            fs::read(&path).unwrap(),
            "loading does not rewrite the document"
        );

        fs::remove_file(&path).unwrap();
        fs::create_dir(&path).unwrap();
        assert_eq!(
            Settings::default(),
            Config::load(path).settings,
            "a document that can not be read gives the defaults"
        );
    }

    #[test]
    fn saving_replaces_the_existing_document_and_leaves_no_temporary_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");
        let mut config = Config::load(path.clone());
        config.settings.theme = AppTheme::Dark;
        config.save();
        config.settings.theme = AppTheme::Light;
        config.settings.language = Some("ru".to_string());
        config.save();

        let loaded = Config::load(path);
        assert_eq!(
            AppTheme::Light,
            loaded.settings.theme,
            "the last save replaces the document"
        );
        assert_eq!(Some("ru".to_string()), loaded.settings.language);

        let mut names = fs::read_dir(directory.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        names.sort_unstable();
        assert_eq!(
            vec!["config.toml".to_string()],
            names,
            "the document is published without leaving a temporary file"
        );
    }

    /// A first save creates the configuration directory, as the direct write did.
    #[test]
    fn a_save_creates_the_configuration_directory() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested").join("config.toml");
        let mut config = Config::load(path.clone());
        config.settings.tray = false;
        config.save();

        let loaded = Config::load(path);
        assert!(!loaded.settings.tray);
    }

    /// The settings document holds the app's settings only: the app remembers the last device it opened, but
    /// never the state the device reported (battery, firmware, equalizer, volume and the like).
    #[test]
    fn the_settings_document_holds_app_settings_and_not_device_state() {
        let settings = Settings {
            theme: AppTheme::Dark,
            accent: Accent::Rose,
            content_scale: ContentScale::Percent125,
            earbuds_color: Some(EarbudsColor::Black),
            language: Some("ru".to_string()),
            overview_layout: Some("!soundModes".to_string()),
            last_device: Some("00:11:22:33:44:55".to_string()),
            ..Settings::default()
        };
        let document = toml::to_string_pretty(&settings).unwrap();
        let document: toml::Value = toml::from_str(&document).unwrap();
        let mut keys = document
            .as_table()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        keys.sort_unstable();
        assert_eq!(
            vec![
                "accent",
                "closeToTray",
                "contentScale",
                "earbudsColor",
                "language",
                "lastDevice",
                "oneEarbudBadge",
                "overviewLayout",
                "quickToggles",
                "soundModeView",
                "theme",
                "tray",
                "trayItems",
            ],
            keys,
            "the settings document holds the app's settings; device state is not part of it"
        );
    }

    fn all_tray_capabilities() -> TrayCapabilities {
        TrayCapabilities {
            battery: true,
            modes: true,
            presets: true,
            ldac: true,
        }
    }

    /// The old `trayItems` document, including `ldac = true`, is read, saved and read again without losing or
    /// rewriting any field. A missing table and a partial table use the defaults for every omitted field.
    #[test]
    fn tray_items_keep_their_saved_fields_including_ldac_across_configurations() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.toml");

        for ldac in [true, false] {
            fs::write(
                &path,
                format!(
                    "language = \"en\"\n[trayItems]\nbattery = false\nmodes = true\npresets = false\nldac = {ldac}\n"
                ),
            )
            .unwrap();
            let expected = TrayItems {
                battery: false,
                modes: true,
                airplane_mode: true,
                presets: false,
                ldac,
            };
            let config = Config::load(path.clone());
            assert_eq!(expected, config.settings.tray_items);

            config.save();
            let saved: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            let items = saved.get("trayItems").unwrap().as_table().unwrap();
            assert_eq!(Some(&toml::Value::Boolean(false)), items.get("battery"));
            assert_eq!(Some(&toml::Value::Boolean(true)), items.get("modes"));
            assert_eq!(Some(&toml::Value::Boolean(false)), items.get("presets"));
            assert_eq!(Some(&toml::Value::Boolean(ldac)), items.get("ldac"));
            assert_eq!(
                Some(&toml::Value::Boolean(true)),
                items.get("airplaneMode"),
                "a document without airplaneMode gets the default true on save"
            );
            assert_eq!(expected, Config::load(path.clone()).settings.tray_items);
        }

        // The new optional tray item round-trips as false without disturbing the older fields.
        fs::write(
            &path,
            "[trayItems]\nbattery = true\nmodes = true\npresets = true\nldac = true\nairplaneMode = false\n",
        )
        .unwrap();
        let expected = TrayItems {
            airplane_mode: false,
            ..TrayItems::default()
        };
        let config = Config::load(path.clone());
        assert_eq!(expected, config.settings.tray_items);
        config.save();
        let saved: toml::Value = toml::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let items = saved.get("trayItems").unwrap().as_table().unwrap();
        assert_eq!(
            Some(&toml::Value::Boolean(false)),
            items.get("airplaneMode")
        );
        assert_eq!(expected, Config::load(path.clone()).settings.tray_items);

        // The whole table is absent in an old document.
        fs::write(&path, "theme = \"light\"\n").unwrap();
        assert_eq!(
            TrayItems::default(),
            Config::load(path.clone()).settings.tray_items
        );

        // A table that predates the later fields keeps the defaults for every missing switch.
        fs::write(&path, "[trayItems]\nbattery = false\n").unwrap();
        assert_eq!(
            TrayItems {
                battery: false,
                ..TrayItems::default()
            },
            Config::load(path.clone()).settings.tray_items
        );
        fs::write(&path, "[trayItems]\nldac = true\n").unwrap();
        assert_eq!(
            TrayItems::default(),
            Config::load(path.clone()).settings.tray_items
        );
        fs::write(&path, "[trayItems]\nldac = false\n").unwrap();
        assert_eq!(
            TrayItems {
                ldac: false,
                ..TrayItems::default()
            },
            Config::load(path).settings.tray_items
        );
    }

    /// The settings-page indices are part of the saved contract: 0 battery, 1 modes, 2 presets, 3 LDAC, 4 Airplane
    /// Mode in the tray. A switch changes its own field, leaves the rest (including a hidden LDAC choice) alone,
    /// and an unknown index is a no-op.
    #[test]
    fn tray_item_indices_stay_stable_and_only_change_their_own_field() {
        let mut items = TrayItems::default();

        assert!(items.set(0, false));
        assert_eq!(
            TrayItems {
                battery: false,
                airplane_mode: true,
                ..TrayItems::default()
            },
            items
        );
        assert!(items.set(1, false));
        assert_eq!(
            TrayItems {
                battery: false,
                modes: false,
                airplane_mode: true,
                ..TrayItems::default()
            },
            items
        );
        assert!(items.set(2, false));
        assert_eq!(
            TrayItems {
                battery: false,
                modes: false,
                presets: false,
                airplane_mode: true,
                ldac: true,
            },
            items
        );
        assert!(items.set(3, false));
        assert_eq!(
            TrayItems {
                battery: false,
                modes: false,
                presets: false,
                airplane_mode: true,
                ldac: false,
            },
            items
        );
        assert!(items.set(3, true));
        assert!(items.ldac, "the LDAC switch is still index 3");
        assert!(!items.battery && !items.modes && !items.presets);
        assert!(items.airplane_mode);

        assert!(items.set(4, false));
        assert_eq!(
            TrayItems {
                battery: false,
                modes: false,
                presets: false,
                ldac: true,
                airplane_mode: false,
            },
            items,
            "index 4 changes only the tray Airplane Mode switch"
        );
        assert!(items.set(4, true));
        assert!(items.airplane_mode, "Airplane Mode is index 4");
        assert!(!items.battery && !items.modes && !items.presets && items.ldac);

        let unchanged = items;
        assert!(!items.set(5, true));
        assert!(!items.set(-1, true));
        assert_eq!(unchanged, items);
    }

    /// The one rule for tray menu items and tray-panel sections: the icon must actually be hosted, the user must
    /// have enabled that section, and the confirmed model must offer it. LDAC is never visible on Windows, even
    /// when the user's saved choice is true and the model reports LDAC; the saved value stays untouched.
    #[test]
    fn tray_visibility_requires_hosting_the_users_choice_and_model_support() {
        let all = TrayItems::default();
        let capabilities = all_tray_capabilities();
        let linux = TrayPlatform::Linux;
        let windows = TrayPlatform::Windows;

        assert_eq!(
            TrayVisibility {
                battery: true,
                modes: true,
                presets: true,
                ldac: true,
            },
            all.visibility(linux, true, capabilities),
            "Linux keeps all four sections with their switch on"
        );
        assert_eq!(
            TrayVisibility {
                battery: true,
                modes: true,
                presets: true,
                ldac: false,
            },
            all.visibility(windows, true, capabilities),
            "Windows hides LDAC from the menu while the other sections stay available"
        );
        assert!(
            all.ldac,
            "computing visibility does not rewrite the saved LDAC choice"
        );

        let all_visible = all.visibility(linux, true, capabilities);
        assert_eq!(
            TrayVisibility::default(),
            all.visibility(linux, false, capabilities),
            "no hosted icon, no optional sections"
        );

        for section in 0..4 {
            let mut items = all;
            match section {
                0 => items.battery = false,
                1 => items.modes = false,
                2 => items.presets = false,
                _ => items.ldac = false,
            }
            let visibility = items.visibility(linux, true, capabilities);
            let expected = match section {
                0 => TrayVisibility {
                    battery: false,
                    ..all_visible
                },
                1 => TrayVisibility {
                    modes: false,
                    ..all_visible
                },
                2 => TrayVisibility {
                    presets: false,
                    ..all_visible
                },
                _ => TrayVisibility {
                    ldac: false,
                    ..all_visible
                },
            };
            assert_eq!(
                expected, visibility,
                "the user's switch {section} hides only its section"
            );
        }

        for section in 0..4 {
            let mut supported = capabilities;
            match section {
                0 => supported.battery = false,
                1 => supported.modes = false,
                2 => supported.presets = false,
                _ => supported.ldac = false,
            }
            let visibility = all.visibility(linux, true, supported);
            let expected = match section {
                0 => TrayVisibility {
                    battery: false,
                    ..all_visible
                },
                1 => TrayVisibility {
                    modes: false,
                    ..all_visible
                },
                2 => TrayVisibility {
                    presets: false,
                    ..all_visible
                },
                _ => TrayVisibility {
                    ldac: false,
                    ..all_visible
                },
            };
            assert_eq!(
                expected, visibility,
                "a model without section {section} hides only that section"
            );
        }

        let without_ldac = TrayCapabilities {
            ldac: false,
            ..capabilities
        };
        assert!(
            !all.visibility(linux, true, without_ldac).ldac,
            "Linux still needs the model to support LDAC"
        );
        assert_eq!(
            TrayVisibility::default(),
            all.visibility(linux, true, TrayCapabilities::default()),
            "no supported model sections means no optional items"
        );
    }

    #[test]
    fn the_current_platform_offers_ldac_only_off_windows() {
        assert_eq!(
            cfg!(target_os = "windows"),
            TrayPlatform::current() == TrayPlatform::Windows
        );
        assert!(!TrayPlatform::Windows.offers_ldac());
        assert!(TrayPlatform::Linux.offers_ldac());
        assert_eq!(
            !cfg!(target_os = "windows"),
            TrayPlatform::current().offers_ldac()
        );
        let visibility =
            TrayItems::default().visibility(TrayPlatform::current(), true, all_tray_capabilities());
        assert_eq!(
            !cfg!(target_os = "windows"),
            visibility.ldac,
            "the compiled platform selects the same rule the tests parameterize"
        );
    }
}
