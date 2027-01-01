//! The saved window presentation: theme, accent, content scale and overview card order.
//!
//! #273 keeps these in the release client's own `openscl4-config.toml`; the 1.x import never rewrites it
//! during profile migration.
use slint::ComponentHandle;

use crate::{
    AppWindow, PaletteChoice, Theme,
    config::{Accent, AppTheme, Settings},
    model::overview::OverviewLayout,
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

    /// The resolved accent, so a second Slint unit (the tray panel) can apply the same palette.
    pub fn palette(&self) -> PaletteChoice {
        self.palette
    }

    /// The resolved content scale, shared with the tray panel's separate Slint unit.
    pub fn content_scale(&self) -> f32 {
        self.content_scale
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

#[cfg(test)]
mod tests {
    use std::{fs, path::Path};

    use slint::platform::{
        Platform, PlatformError, WindowAdapter,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    };

    use super::*;
    use crate::config::Config;

    /// The saved settings a user who chose a dark, larger and accent-coloured window with a moved card keeps in
    /// `openscl4-config.toml`; the 1.x import is required not to rewrite it in `bindings::migration`.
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

    /// Every dimensional theme token already includes the content scale: at 100% it draws its base value,
    /// and at a raised scale exactly that value times the scale. A token the window multiplied by the scale
    /// again would grow the shapes twice as fast as the text, so the test pins all three points for every one
    /// of the theme's dimensional tokens instead of trusting the stylesheet to stay free of a second
    /// multiplication.
    #[test]
    fn the_size_tokens_include_the_content_scale_once() {
        with_saved_presentation(|window, _| {
            let check = |scale: f32| {
                let theme = window.global::<Theme>();
                theme.set_content_scale(scale);
                let tokens: [(&str, f32, f32); 26] = [
                    ("space-1", 4.0, theme.get_space_1()),
                    ("space-2", 8.0, theme.get_space_2()),
                    ("space-3", 12.0, theme.get_space_3()),
                    ("space-4", 16.0, theme.get_space_4()),
                    ("space-5", 20.0, theme.get_space_5()),
                    ("space-6", 24.0, theme.get_space_6()),
                    ("space-7", 28.0, theme.get_space_7()),
                    ("space-8", 32.0, theme.get_space_8()),
                    ("radius-small", 8.0, theme.get_radius_small()),
                    ("radius-chip", 10.0, theme.get_radius_chip()),
                    ("radius-control", 12.0, theme.get_radius_control()),
                    ("radius-card", 17.0, theme.get_radius_card()),
                    ("radius-panel", 24.0, theme.get_radius_panel()),
                    ("control-height", 37.0, theme.get_control_height()),
                    (
                        "control-height-compact",
                        31.0,
                        theme.get_control_height_compact(),
                    ),
                    ("icon-small", 16.0, theme.get_icon_small()),
                    ("icon-medium", 20.0, theme.get_icon_medium()),
                    ("icon-large", 26.0, theme.get_icon_large()),
                    ("font-caption", 11.0, theme.get_font_caption()),
                    ("font-small", 12.0, theme.get_font_small()),
                    ("font-body", 13.0, theme.get_font_body()),
                    ("font-section", 15.0, theme.get_font_section()),
                    ("font-title", 17.0, theme.get_font_title()),
                    ("font-device", 24.0, theme.get_font_device()),
                    ("font-metric", 20.0, theme.get_font_metric()),
                    ("font-slogan", 30.0, theme.get_font_slogan()),
                ];
                for (name, base, value) in tokens {
                    let expected = base * scale;
                    assert!(
                        (value - expected).abs() < 0.001,
                        "{name} at {scale}: {value}, expected {expected} (the token already includes the scale)"
                    );
                }
            };
            check(1.0);
            check(1.1);
            check(1.25);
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
