//! The saved window presentation: theme, accent, content scale and overview card order.
//!
//! #273 keeps these in the release client's own `openscl4-config.toml`; the 1.x import never rewrites it
//! (#139). The release window ([`crate::run`] -> [`crate::app`]) shows the saved values, and the closed
//! Desktop pilot's combined AppWindow entry has to show the same ones instead of the defaults of a fresh
//! window: the window is part of what an update from OpenSCL4 1.x preserves. Resolving and applying the saved
//! values lives here once, so the entry points can share it instead of reading the file twice.
//!
//! The migration branch still opens its own `PilotWindow` stand; wiring this module into the combined
//! `--desktop-pilot` AppWindow entry is integration-only (`codex/integration-1.3-desktop-review`, #293).

use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{
    AppState, AppWindow, Page, PaletteChoice, Theme,
    config::{Accent, AppTheme, Settings},
    controller::DeviceSnapshot,
    model::overview::{OverviewLayout, OverviewPreset},
    overview,
};

/// What the stored settings ask the window to show, resolved against the system theme once.
#[derive(Clone, Debug, PartialEq)]
pub struct Presentation {
    theme: AppTheme,
    dark: bool,
    palette: PaletteChoice,
    content_scale: f32,
    layout: OverviewLayout,
}

impl Presentation {
    /// Resolves the saved settings. `system_prefers_dark` is asked only when the theme follows the system, so
    /// a fixed theme never reads the platform preference.
    pub fn resolve(settings: &Settings, system_prefers_dark: impl FnOnce() -> bool) -> Self {
        let dark = match settings.theme {
            AppTheme::System => system_prefers_dark(),
            AppTheme::Light => false,
            AppTheme::Dark => true,
        };
        Self {
            theme: settings.theme,
            dark,
            palette: palette(settings.accent),
            content_scale: settings.content_scale.factor(),
            layout: OverviewLayout::parse(settings.overview_layout.as_deref()),
        }
    }

    /// Whether the window draws its dark colours.
    pub fn dark(&self) -> bool {
        self.dark
    }

    /// The user's card order and visibility.
    pub fn layout(&self) -> &OverviewLayout {
        &self.layout
    }

    /// Applies the saved theme, accent and content scale to an open window.
    pub fn apply(&self, window: &AppWindow) {
        let theme = window.global::<Theme>();
        theme.set_dark(self.dark);
        theme.set_content_scale(self.content_scale);
        theme.set_palette(self.palette);
    }

    /// Applies the saved theme to the system title bar, as the release window does.
    ///
    /// The combined AppWindow entry keeps the release window's chrome; it calls this with its own
    /// [`crate::window_chrome::TitleBar`] after [`crate::window_chrome::init`].
    pub fn apply_title_bar(
        &self,
        window: &AppWindow,
        title_bar: &mut crate::window_chrome::TitleBar,
    ) {
        title_bar.set(window.window(), self.theme, self.dark);
    }
}

/// The saved accent as the window's palette choice.
fn palette(accent: Accent) -> PaletteChoice {
    match accent {
        Accent::Purple => PaletteChoice::Purple,
        Accent::Sage => PaletteChoice::Sage,
        Accent::Rose => PaletteChoice::Rose,
    }
}

/// Fills the overview's card models in the saved order and visibility, so the window shows the user's card
/// order and not the default one.
pub fn apply_overview(
    state: &AppState<'_>,
    layout: &OverviewLayout,
    snapshot: &DeviceSnapshot,
    sound: &[Page],
    device: &[Page],
) {
    state.set_overview_rows(ModelRc::new(VecModel::from(overview::rows(
        layout, snapshot, sound, device,
    ))));
    state.set_layout_blocks(ModelRc::new(VecModel::from(overview::layout_blocks(
        layout, snapshot, sound, device,
    ))));
    state.set_layout_preset(
        layout
            .preset()
            .and_then(|preset| {
                OverviewPreset::ALL
                    .iter()
                    .position(|known| *known == preset)
            })
            .map_or(-1, |index| index as i32),
    );
}

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use macaddr::MacAddr6;
    use openscq30_lib::{
        DeviceModel,
        client::SettingMap,
        settings::{CategoryId, Equalizer, Setting, SettingId},
    };
    use slint::{
        Model,
        platform::{
            Platform, PlatformError, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };

    use super::*;
    use crate::{BlockKind, config::Config, view};

    /// The saved settings a user who chose a dark, larger and accent-coloured window with a moved card keeps in
    /// `openscl4-config.toml`; the 1.x import is required not to rewrite it in `pilot::migration`.
    const SAVED_SETTINGS: &str = "theme = \"dark\"\n\
         accent = \"rose\"\n\
         contentScale = \"125\"\n\
         overviewLayout = \"equalizer,soundMode,!quickPresets\"\n";

    /// Opens the release window headlessly, resolves the settings saved in `config_dir` and applies them, as
    /// the AppWindow entry does before its first confirmed snapshot.
    fn with_saved_presentation(test: impl FnOnce(&AppWindow, &Presentation)) {
        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(
                &self,
            ) -> Result<std::rc::Rc<dyn WindowAdapter>, PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        crate::test_window::hold_window();
        slint::platform::set_platform(Box::new(Headless))
            .expect("this test thread's Slint context is free");
        let window = AppWindow::new().expect("the release window opens in tests");
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let settings = saved_settings(directory.path());
        let presentation = Presentation::resolve(&settings, || false);
        presentation.apply(&window);
        test(&window, &presentation);
    }

    fn saved_settings(config_dir: &Path) -> Settings {
        let path = config_dir.join("openscl4-config.toml");
        fs::write(&path, SAVED_SETTINGS).expect("write the saved settings");
        Config::load(path).settings
    }

    /// The confirmed Liberty 4 Pro settings the overview needs to show the equalizer and sound-mode cards.
    fn snapshot() -> DeviceSnapshot {
        DeviceSnapshot {
            mac_address: MacAddr6::nil(),
            model: DeviceModel::SoundcoreA3954,
            is_demo: true,
            categories: vec![
                (CategoryId::Equalizer, vec![SettingId::VolumeAdjustments]),
                (CategoryId::SoundModes, vec![SettingId::AmbientSoundMode]),
            ],
            settings: SettingMap::from([
                (
                    SettingId::AmbientSoundMode,
                    Setting::Information {
                        value: "normal".to_owned(),
                        translated_value: "Normal".to_owned(),
                    },
                ),
                (
                    SettingId::VolumeAdjustments,
                    Setting::Equalizer {
                        setting: Equalizer {
                            band_hz: vec![100].into(),
                            fraction_digits: 1,
                            min: -120,
                            max: 134,
                        },
                        value: vec![0],
                        read_only: false,
                    },
                ),
            ]),
            presets: Vec::new(),
            last_applied_preset: None,
        }
    }

    #[test]
    fn the_saved_theme_content_scale_and_accent_reach_the_window() {
        with_saved_presentation(|window, _| {
            let theme = window.global::<Theme>();
            assert!(theme.get_dark(), "theme = \"dark\" reaches the window");
            assert_eq!(
                1.25,
                theme.get_content_scale(),
                "content-scale = \"125\" reaches the window"
            );
            assert_eq!(
                PaletteChoice::Rose,
                theme.get_palette(),
                "accent = \"rose\" reaches the window"
            );
        });
    }

    #[test]
    fn the_saved_card_order_reaches_the_overview_models() {
        with_saved_presentation(|window, presentation| {
            let snapshot = snapshot();
            let (sound, device) = view::pages(&snapshot, false);
            let state = window.global::<AppState>();
            apply_overview(&state, presentation.layout(), &snapshot, &sound, &device);

            let layout_blocks = state.get_layout_blocks();
            let kinds: Vec<BlockKind> = layout_blocks.iter().map(|block| block.kind).collect();
            assert_eq!(
                vec![
                    BlockKind::Equalizer,
                    BlockKind::SoundMode,
                    BlockKind::QuickPresets
                ],
                kinds,
                "the saved order puts the equalizer before the sound mode and keeps the hidden card listed"
            );
            assert!(layout_blocks.row_data(0).expect("the block").visible);
            assert!(layout_blocks.row_data(1).expect("the block").visible);
            assert!(
                !layout_blocks.row_data(2).expect("the block").visible,
                "!quickPresets hides the quick-preset card"
            );

            let rows = state.get_overview_rows();
            let first_row: Vec<BlockKind> = rows
                .row_data(0)
                .expect("the overview row")
                .blocks
                .iter()
                .map(|block| block.kind)
                .collect();
            assert_eq!(
                vec![BlockKind::Equalizer, BlockKind::SoundMode],
                first_row,
                "the drawn cards follow the saved order, not the default one"
            );
        });
    }

    #[test]
    fn a_fixed_theme_never_asks_the_system() {
        let settings = Settings {
            theme: AppTheme::Dark,
            ..Settings::default()
        };
        let presentation = Presentation::resolve(&settings, || {
            panic!("a fixed dark theme must not ask the system")
        });
        assert!(presentation.dark());
    }

    #[test]
    fn only_the_system_theme_asks_the_system_for_dark() {
        let dark = |theme, system_prefers_dark| {
            let settings = Settings {
                theme,
                ..Settings::default()
            };
            Presentation::resolve(&settings, || system_prefers_dark)
        };
        assert!(dark(AppTheme::System, true).dark());
        assert!(!dark(AppTheme::System, false).dark());
        assert!(!dark(AppTheme::Light, true).dark());
        assert!(dark(AppTheme::Dark, false).dark());
    }
}
