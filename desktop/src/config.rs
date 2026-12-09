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
    pub presets: bool,
    pub ldac: bool,
}

impl Default for TrayItems {
    fn default() -> Self {
        Self {
            battery: true,
            modes: true,
            presets: true,
            ldac: true,
        }
    }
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
            partial.tray_items.battery && partial.tray_items.modes && partial.tray_items.presets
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
}
