//! Appearance, language, home screen and notification area settings.
//!
//! The window reads `openscl4-config.toml` through [`Config`] and applies changes immediately through
//! [`Presentation`] and [`crate::app::tray`].
//!
//! A change of the appearance, the device colour, the one-earbud badge, the card order, the app language or the
//! notification area never touches the session: the one [`openscl4_session::SessionHandle`] of the window keeps
//! running while the window redraws. The language is the release client's own live choice: [`crate::model::languages`]
//! selects the bundled translation, so Slint re-evaluates every `@tr` binding, and the words this window materialized
//! from the library are filled again through [`Preferences`]' caller (`Backend::retranslate`). The notification
//! area's new Windows panel/menu sections (battery, sound mode, quick presets) are wired to the same session on
//! Windows; the window keeps its previous Linux behaviour (no optional menu sections or tray composition switches),
//! while the icon itself and `closeToTray` stay live as before.

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{
    AppState, AppWindow, ToastKind,
    app::tray::{TrayBinding, TrayStatus},
    config::{
        Accent, AppTheme, Config, ContentScale, Settings, SoundModeView, TrayCapabilities,
        TrayPlatform, TrayVisibility,
    },
    model::{
        device_art::{EarbudsColor, art_color},
        languages::LANGUAGES,
        overview::{OverviewBlock, OverviewLayout, OverviewPreset},
    },
    presentation::Presentation,
    window_chrome::TitleBar,
};

/// Creates the notification area from the settings, so a change of the icon or of `closeToTray` can rebuild it
/// without a second definition of what the window's tray is.
pub(super) type TrayFactory = Box<dyn Fn(&Settings) -> TrayBinding>;

/// Whether the modular desktop offers the tray-menu composition switches on `platform`.
///
/// #438 requires Linux behaviour to stay unchanged. Before W7 the window hid all optional tray
/// sections there; the Windows panel/menu wiring must not expose new desktop menu sections or
/// saved tray switches on Linux, where no panel is hosted.
fn tray_sections(platform: TrayPlatform) -> bool {
    platform == TrayPlatform::Windows
}

/// The window's LDAC switch availability follows the same Windows-only menu wiring as the other
/// tray switches; the Windows platform rule still keeps LDAC out of its tray entirely.
fn tray_ldac_available(platform: TrayPlatform) -> bool {
    tray_sections(platform) && platform.offers_ldac()
}

/// The native menu/panel visibility the window publishes for `platform`. On Linux no optional
/// section is shown, matching the pre-W7 desktop even when saved settings keep values for Windows.
fn tray_visibility(
    platform: TrayPlatform,
    settings: &Settings,
    hosted: bool,
    capabilities: TrayCapabilities,
) -> TrayVisibility {
    if !tray_sections(platform) {
        return TrayVisibility::default();
    }
    settings
        .tray_items
        .visibility(platform, hosted, capabilities)
}

/// What a settings change makes the window publish again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Republish {
    /// The change is already on screen.
    Nothing,
    /// The saved theme or device colour changed the device art, so the cards and the device hero must be filled
    /// again.
    Art,
    Language(&'static str),
    Modes,
    TrayItems,
}

/// Settings own their persistence and presentation. The window only
/// refreshes projections that also need the current device or tray.
pub(super) enum Change {
    Theme(i32),
    Palette(i32),
    Scale(i32),
    Color(i32),
    Badge(bool),
    Language(i32),
    ModeView(i32),
    Tray(bool),
    TrayItem(i32, bool),
    CloseToTray(bool),
}

pub(super) fn install_actions(actions: &crate::Actions<'_>, apply: fn(Change)) {
    use Change::*;
    actions.on_set_app_theme(move |index| apply(Theme(index)));
    actions.on_set_palette(move |index| apply(Palette(index)));
    actions.on_set_mode_view(move |index| apply(ModeView(index)));
    actions.on_set_content_scale(move |index| apply(Scale(index)));
    actions.on_set_device_color(move |index| apply(Color(index)));
    actions.on_set_badge(move |on| apply(Badge(on)));
    actions.on_set_language(move |index| apply(Language(index)));
    actions.on_set_tray(move |on| apply(Tray(on)));
    actions.on_set_tray_item(move |index, on| apply(TrayItem(index, on)));
    actions.on_set_close_to_tray(move |on| apply(CloseToTray(on)));
}

/// The application's settings page.
pub(super) struct Preferences {
    config: Config,
    presentation: Presentation,
    system_dark: Option<bool>,
    /// The earbud colour the device art is drawn in, from the saved appearance and device colour.
    color: EarbudsColor,
    /// The saved home-screen card order and visibility.
    layout: OverviewLayout,
    /// The system title bar's theme, kept for the platform that asks again after each round of events.
    title_bar: TitleBar,
    /// The notification area, with the icon the settings show.
    tray: TrayBinding,
    make_tray: TrayFactory,
}

impl Preferences {
    /// The saved settings page, its resolved appearance and the notification area the start built.
    pub(super) fn new(
        config: Config,
        title_bar: TitleBar,
        tray: TrayBinding,
        make_tray: TrayFactory,
    ) -> Self {
        let presentation =
            Presentation::resolve(&config.settings, crate::window_chrome::system_prefers_dark);
        let color = art_color(presentation.dark(), config.settings.earbuds_color);
        let layout = presentation.layout().clone();
        Self {
            config,
            presentation,
            system_dark: None,
            color,
            layout,
            title_bar,
            tray,
            make_tray,
        }
    }

    /// Applies the saved appearance to the window before its first snapshot and publishes the page's values.
    pub(super) fn start(&mut self, window: &AppWindow) {
        // The window's own words are selected in the language the saved settings ask for; a later choice is saved
        // and applied on the next start, because the strings already published were worded with this one.
        crate::model::languages::apply(self.config.settings.language.as_deref());
        self.apply_presentation(window);
        self.publish(window);
    }

    /// The earbud colour of the device art.
    pub(super) fn color(&self) -> EarbudsColor {
        self.color
    }

    /// The saved home-screen card order and visibility.
    pub(super) fn layout(&self) -> &OverviewLayout {
        &self.layout
    }

    /// The quick toggles the viewer chose for one model, in the settings document's own storage.
    ///
    /// The key is the release client's storage spelling of the model (`SoundcoreA3954`), so both windows read and
    /// write the same `quickToggles` entry.
    pub(super) fn quick_toggles(&self, model: &str) -> Option<Vec<String>> {
        self.config.settings.quick_toggles.get(model).cloned()
    }

    /// Saves the quick-toggle choice for one model in that same `quickToggles` entry; the document's shape does not
    /// change.
    pub(super) fn set_quick_toggles(&mut self, model: &'static str, ids: Vec<String>) {
        self.config
            .settings
            .quick_toggles
            .insert(model.to_owned(), ids);
        self.config.save();
    }

    /// The notification area's binding: the close rule, the icon and the menu's session line.
    pub(super) fn tray(&self) -> &TrayBinding {
        &self.tray
    }

    pub(super) fn tray_mut(&mut self) -> &mut TrayBinding {
        &mut self.tray
    }

    /// The saved settings, for the panel's shared visibility rule and device art colour.
    pub(super) fn settings(&self) -> &Settings {
        &self.config.settings
    }

    /// The resolved window appearance applied to the tray panel's own Slint theme globals.
    pub(super) fn presentation(&self) -> &Presentation {
        &self.presentation
    }

    /// The W4 visibility of the battery, modes, presets and LDAC sections for this window's tray state.
    pub(super) fn tray_visibility(&self, capabilities: TrayCapabilities) -> TrayVisibility {
        tray_visibility(
            TrayPlatform::current(),
            &self.config.settings,
            self.tray.hosted(),
            capabilities,
        )
    }

    /// Keeps the system title bar on the saved theme, for the platform that lets Slint set the desktop's own.
    pub(super) fn keep_title_bar(&mut self, window: &AppWindow) {
        self.title_bar.keep(window.window());
    }

    /// Publishes every choice the settings page shows and the values the platform can back.
    pub(super) fn publish(&self, window: &AppWindow) {
        let state = window.global::<AppState>();
        let settings = &self.config.settings;
        state.set_app_theme(match settings.theme {
            AppTheme::System => 0,
            AppTheme::Light => 1,
            AppTheme::Dark => 2,
        });
        state.set_app_palette(match settings.accent {
            Accent::Purple => 0,
            Accent::Sage => 1,
            Accent::Rose => 2,
        });
        state.set_app_content_scale(settings.content_scale.index());
        state.set_app_device_color(match settings.earbuds_color {
            None => 0,
            Some(EarbudsColor::Silver) => 1,
            Some(EarbudsColor::Black) => 2,
        });
        state.set_app_mode_view(match settings.sound_mode_view {
            SoundModeView::Tiles => 0,
            SoundModeView::Scale => 1,
        });
        state.set_app_language(
            settings
                .language
                .as_deref()
                .and_then(|code| LANGUAGES.iter().position(|language| language.code == code))
                .map_or(0, |index| index as i32 + 1),
        );
        // the first choice, in the window's language
        let system = window.global::<crate::Strings>().get_system_language();
        let names: Vec<SharedString> = std::iter::once(system)
            .chain(
                LANGUAGES
                    .iter()
                    .map(|language| SharedString::from(language.name)),
            )
            .collect();
        state.set_language_names(ModelRc::new(VecModel::from(names)));
        state.set_show_one_earbud_badge(settings.one_earbud_badge);
        state.set_app_tray(settings.tray);
        state.set_app_tray_available(self.tray.hosted());
        state.set_app_close_to_tray(settings.close_to_tray);
        state.set_tray_battery(settings.tray_items.battery);
        state.set_tray_modes(settings.tray_items.modes);
        state.set_tray_airplane_mode(settings.tray_items.airplane_mode);
        state.set_tray_presets(settings.tray_items.presets);
        state.set_tray_ldac(settings.tray_items.ldac);
        let platform = TrayPlatform::current();
        state.set_app_tray_ldac_available(tray_ldac_available(platform));
        // W7 wires the Windows panel/menu sections to the session; Linux keeps the window's previous
        // behaviour, where the optional tray composition choices are not offered.
        state.set_app_tray_items_available(tray_sections(platform));
    }

    /// Applies the platform's report about the icon and says whether the shell stopped hosting it.
    pub(super) fn apply_tray_status(&mut self, status: TrayStatus) -> bool {
        self.tray.apply(status)
    }

    /// Saves the settings and resolves the window they ask for.
    fn save_and_apply(&mut self, window: &AppWindow) {
        self.config.save();
        self.apply_presentation(window);
        self.publish(window);
    }

    pub(super) fn system_theme_changed(&mut self, dark: bool) -> bool {
        self.system_dark = Some(dark);
        self.config.settings.theme == AppTheme::System && self.presentation.dark() != dark
    }

    pub(super) fn apply_presentation(&mut self, window: &AppWindow) {
        self.presentation = Presentation::resolve(&self.config.settings, || {
            self.system_dark
                .unwrap_or_else(crate::window_chrome::system_prefers_dark)
        });
        self.presentation.apply(window);
        self.presentation
            .apply_title_bar(window, &mut self.title_bar);
        self.color = art_color(self.presentation.dark(), self.config.settings.earbuds_color);
        self.layout = self.presentation.layout().clone();
    }

    pub(super) fn change(&mut self, window: &AppWindow, change: Change) -> Republish {
        match change {
            Change::Theme(index) => return self.set_theme(window, index),
            Change::Palette(index) => return self.set_palette(window, index),
            Change::Scale(index) => return self.set_content_scale(window, index),
            Change::Color(index) => return self.set_device_color(window, index),
            Change::Badge(on) => self.set_badge(window, on),
            Change::Language(index) => {
                return Republish::Language(self.set_language(window, index));
            }
            Change::ModeView(index) => {
                if window.global::<AppState>().get_app_mode_view_applies() {
                    self.set_mode_view(window, index);
                    return Republish::Modes;
                }
            }
            Change::Tray(on) => self.set_tray(window, on),
            Change::TrayItem(index, on) => {
                self.set_tray_item(window, index, on);
                return Republish::TrayItems;
            }
            Change::CloseToTray(on) => self.set_close_to_tray(window, on),
        }
        Republish::Nothing
    }

    /// The theme choice: as in the system, light, dark.
    fn set_theme(&mut self, window: &AppWindow, index: i32) -> Republish {
        self.config.settings.theme = match index {
            1 => AppTheme::Light,
            2 => AppTheme::Dark,
            _ => AppTheme::System,
        };
        self.save_and_apply(window);
        Republish::Art
    }

    /// The accent choice: purple, sage, rose.
    fn set_palette(&mut self, window: &AppWindow, index: i32) -> Republish {
        self.config.settings.accent = match index {
            1 => Accent::Sage,
            2 => Accent::Rose,
            _ => Accent::Purple,
        };
        self.save_and_apply(window);
        Republish::Nothing
    }

    /// The content scale choice: 100, 110 or 125 percent.
    fn set_content_scale(&mut self, window: &AppWindow, index: i32) -> Republish {
        self.config.settings.content_scale = ContentScale::from_index(index);
        self.save_and_apply(window);
        Republish::Nothing
    }

    fn set_mode_view(&mut self, window: &AppWindow, index: i32) {
        self.config.settings.sound_mode_view = match index {
            0 => SoundModeView::Tiles,
            1 => SoundModeView::Scale,
            _ => return,
        };
        self.save_and_apply(window);
    }

    /// The device colour in pictures: as the theme, silver or black.
    fn set_device_color(&mut self, window: &AppWindow, index: i32) -> Republish {
        self.config.settings.earbuds_color = match index {
            1 => Some(EarbudsColor::Silver),
            2 => Some(EarbudsColor::Black),
            _ => None,
        };
        self.save_and_apply(window);
        Republish::Art
    }

    /// Whether the one-earbud badge is shown.
    fn set_badge(&mut self, window: &AppWindow, on: bool) {
        self.config.settings.one_earbud_badge = on;
        self.save_and_apply(window);
    }

    /// The app's language: the first choice is the system's. The bundled translation is selected at once (Slint
    /// re-evaluates every `@tr` binding and the library's words are read again), the page's own values are published
    /// in it, and the window's bindings fill their materialized words again from [`Backend::retranslate`]. Returns the
    /// language the window now speaks.
    fn set_language(&mut self, window: &AppWindow, index: i32) -> &'static str {
        self.config.settings.language = usize::try_from(index - 1)
            .ok()
            .and_then(|index| LANGUAGES.get(index))
            .map(|language| language.code.to_string());
        self.config.save();
        let language = crate::model::languages::apply(self.config.settings.language.as_deref());
        // The tray panel is a separate Slint unit and re-evaluates its own @tr bindings with this update.
        slint::update_all_translations();
        // The selected language's own names and the page's choice are published in it, without touching the
        // appearance or the session.
        self.publish(window);
        language
    }

    /// Shows or takes away the notification-area icon.
    fn set_tray(&mut self, window: &AppWindow, on: bool) {
        if self.config.settings.tray == on {
            return;
        }
        self.config.settings.tray = on;
        self.config.save();
        self.rebuild_tray();
        self.publish_tray(&window.global::<AppState>());
    }

    /// What the notification area's menu shows, one of its four sections.
    ///
    /// The choice is kept with the other saved settings and published by the same shared visibility rule the native
    /// menu and the tray panel use; the next `render_tray` applies it without a restart.
    fn set_tray_item(&mut self, window: &AppWindow, index: i32, on: bool) {
        if !self.config.settings.tray_items.set(index, on) {
            return;
        }
        self.config.save();
        self.publish(window);
    }

    /// Whether closing the window leaves the app in the notification area.
    fn set_close_to_tray(&mut self, window: &AppWindow, on: bool) {
        if self.config.settings.close_to_tray == on {
            return;
        }
        self.config.settings.close_to_tray = on;
        self.config.save();
        self.tray.set_close_to_tray(on);
        self.publish_tray(&window.global::<AppState>());
    }

    /// Opens the layout editor of the home screen.
    pub(super) fn edit_layout(&self, window: &AppWindow) {
        window.global::<AppState>().set_editing_layout(true);
    }

    /// Shows or hides one block of the home screen, saving the order.
    ///
    /// `block` is a card the layout editor lists, not a position in the full saved order: the editor leaves out the
    /// blocks this backend does not fill, so its row numbers are not the saved order's positions.
    pub(super) fn layout_visible(&mut self, block: OverviewBlock, visible: bool) {
        self.layout = self.layout.with_visibility(block, visible);
        self.save_layout();
    }

    /// Moves one listed block of the home screen to another listed block's place, saving the order.
    ///
    /// Both blocks are cards the layout editor lists, as [`Preferences::layout_visible`] takes them: the move happens
    /// between their positions in the full saved order, past the blocks the editor does not list, and those blocks
    /// keep their places.
    pub(super) fn layout_move(&mut self, from: OverviewBlock, to: OverviewBlock) -> bool {
        let position = |layout: &OverviewLayout, block: OverviewBlock| {
            layout.blocks.iter().position(|(known, _)| *known == block)
        };
        let (Some(from), Some(to)) = (position(&self.layout, from), position(&self.layout, to))
        else {
            return false;
        };
        self.layout = self.layout.moved(from, to);
        self.save_layout();
        true
    }

    /// Replaces the home screen with a ready-made set, saving it.
    pub(super) fn layout_use(&mut self, preset: i32) -> bool {
        let Some(preset) = usize::try_from(preset)
            .ok()
            .and_then(|index| OverviewPreset::ALL.get(index))
        else {
            return false;
        };
        self.layout = OverviewLayout::of(*preset);
        self.save_layout();
        true
    }

    /// Opens a link in the system's browser, as the release window's About panel does.
    pub(super) fn open_uri(uri: &str) {
        if let Err(error) = open::that_detached(uri) {
            tracing::warn!("could not open {uri}: {error}");
        }
    }

    fn save_layout(&mut self) {
        self.config.settings.overview_layout = Some(self.layout.serialize());
        self.config.save();
    }

    /// Rebuilds the notification area from the saved settings.
    fn rebuild_tray(&mut self) {
        self.tray = (self.make_tray)(&self.config.settings);
    }

    /// Publishes the values the notification area's settings decide, without rebuilding the page's rows.
    fn publish_tray(&self, state: &AppState<'_>) {
        state.set_app_tray(self.config.settings.tray);
        state.set_app_tray_available(self.tray.hosted());
        state.set_app_close_to_tray(self.config.settings.close_to_tray);
    }
}

/// A replacement of the same kind and count still owns a fresh three-second interval.
pub(super) fn toast(window: &AppWindow, kind: ToastKind) {
    let state = window.global::<AppState>();
    let revision = state.get_toast_revision().wrapping_add(1);
    state.set_toast_revision(revision);
    state.set_toast(kind);
    let weak = window.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs(3), move || {
        if let Some(window) = weak.upgrade()
            && window.global::<AppState>().get_toast_revision() == revision
        {
            window.global::<AppState>().set_toast(ToastKind::None);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page's indices are the saved values, as the release page publishes them, so the same configuration
    /// chooses the same rows in both windows.
    #[test]
    fn the_page_indices_are_the_saved_values() {
        for scale in [
            ContentScale::Percent100,
            ContentScale::Percent110,
            ContentScale::Percent125,
        ] {
            assert_eq!(scale, ContentScale::from_index(scale.index()));
        }
        assert_eq!(0, ContentScale::Percent100.index());
        assert_eq!(2, ContentScale::Percent125.index());
        assert_eq!(AppTheme::System, AppTheme::default());
        assert_eq!(Accent::Purple, Accent::default());
        assert_eq!(SoundModeView::Scale, SoundModeView::default());
        assert_eq!(
            Settings::default().tray_items,
            crate::config::TrayItems {
                battery: true,
                modes: true,
                airplane_mode: true,
                presets: true,
                ldac: true,
            }
        );
    }

    /// The home-screen editor saves the layout in the stored form `OverviewLayout::parse` reads back.
    #[test]
    fn the_saved_layout_reads_back() {
        use crate::model::overview::{OverviewBlock, OverviewPreset};

        let layout = OverviewLayout::of(OverviewPreset::Full).moved(0, 7);
        let stored = layout.serialize();
        assert_eq!(layout, OverviewLayout::parse(Some(&stored)));

        let saved = OverviewLayout::parse(Some("equalizer,soundMode,!quickPresets"));
        assert_eq!(
            Some(false),
            saved
                .blocks
                .iter()
                .find(|(block, _)| *block == OverviewBlock::QuickPresets)
                .map(|(_, visible)| *visible),
            "a stored !id keeps its card listed and hidden"
        );
        assert_eq!(
            vec![OverviewBlock::Equalizer, OverviewBlock::SoundMode],
            saved
                .visible_blocks()
                .into_iter()
                .take(2)
                .collect::<Vec<_>>(),
            "the saved order puts the equalizer before the sound mode"
        );
    }

    /// The window publishes and saves tray switches through the same indices. On
    /// Windows their menu sections are wired; Linux keeps the pre-W7 desktop behaviour without exposing new
    /// menu sections or composition switches, while saved `ldac` values remain intact.
    #[test]
    fn the_tray_switches_are_saved_live_and_keep_ldac() {
        use crate::config::{TrayItems, TrayPlatform};

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("openscl4-config.toml");
        std::fs::write(
            &path,
            "language = \"en\"\ntray = true\ncloseToTray = true\n[trayItems]\nbattery = true\nmodes = true\npresets = true\nldac = true\n",
        )
        .unwrap();
        let window = crate::bindings::test_fixtures::headless_window();
        let mut preferences = Preferences::new(
            Config::load(path.clone()),
            TitleBar::default(),
            TrayBinding::presence(true, true, true),
            Box::new(|settings| TrayBinding::presence(true, true, settings.close_to_tray)),
        );
        preferences.publish(&window);
        let state = window.global::<AppState>();
        assert_eq!(
            tray_sections(TrayPlatform::current()),
            state.get_app_tray_items_available(),
            "the window offers tray composition switches only for the Windows menu wiring"
        );
        assert_eq!(
            tray_ldac_available(TrayPlatform::current()),
            state.get_app_tray_ldac_available()
        );
        assert!(state.get_tray_battery());
        assert!(state.get_tray_modes());
        assert!(state.get_tray_airplane_mode());
        assert!(state.get_tray_presets());
        assert!(state.get_tray_ldac());

        preferences.set_tray_item(&window, 1, false);
        assert!(!state.get_tray_modes());
        assert!(
            state.get_tray_ldac(),
            "a neighbour switch never clears saved LDAC"
        );
        assert!(state.get_tray_battery() && state.get_tray_presets());
        let saved = Config::load(path.clone()).settings;
        assert!(saved.tray && saved.close_to_tray);
        assert_eq!(
            TrayItems {
                modes: false,
                ..TrayItems::default()
            },
            saved.tray_items
        );

        preferences.set_tray_item(&window, 0, false);
        preferences.set_tray_item(&window, 2, false);
        preferences.set_tray_item(&window, 3, false);
        assert_eq!(
            TrayItems {
                battery: false,
                modes: false,
                presets: false,
                airplane_mode: true,
                ldac: false,
            },
            Config::load(path.clone()).settings.tray_items
        );
        preferences.set_tray_item(&window, 3, true);
        assert!(state.get_tray_ldac());
        assert!(Config::load(path.clone()).settings.tray_items.ldac);

        preferences.set_tray_item(&window, 4, false);
        assert!(
            !state.get_tray_airplane_mode(),
            "the Airplane Mode tray switch is published live"
        );
        assert!(!Config::load(path.clone()).settings.tray_items.airplane_mode);
        assert_eq!(
            TrayItems {
                battery: false,
                modes: false,
                presets: false,
                airplane_mode: false,
                ldac: true,
            },
            Config::load(path.clone()).settings.tray_items
        );

        let before = std::fs::read(&path).unwrap();
        preferences.set_tray_item(&window, 5, true);
        assert_eq!(before, std::fs::read(&path).unwrap());
        assert!(
            state.get_tray_ldac() && !state.get_tray_airplane_mode(),
            "an unknown index changes no switch"
        );
    }

    /// W7 wires the window's new optional menu sections only for Windows. Linux keeps the previous
    /// desktop behaviour: no optional menu section is visible and no composition switch is offered,
    /// even with saved values that Windows uses; the saved settings themselves are not rewritten.
    #[test]
    fn the_tray_sections_and_visibility_are_windows_only() {
        use crate::config::{TrayCapabilities, TrayPlatform};

        let settings = Settings::default();
        let capabilities = TrayCapabilities {
            battery: true,
            modes: true,
            presets: true,
            ldac: true,
        };
        let windows = TrayPlatform::Windows;
        let linux = TrayPlatform::Linux;
        assert!(tray_sections(windows));
        assert!(!tray_sections(linux));
        assert!(!tray_ldac_available(windows));
        assert!(!tray_ldac_available(linux));

        let visible_windows = tray_visibility(windows, &settings, true, capabilities);
        assert!(visible_windows.battery && visible_windows.modes && visible_windows.presets);
        assert!(
            !visible_windows.ldac,
            "Windows never offers LDAC in the tray or its composition switches"
        );
        assert_eq!(
            TrayVisibility::default(),
            tray_visibility(linux, &settings, true, capabilities),
            "the Linux desktop shows none of the newly wired optional menu sections"
        );
        assert!(
            settings.tray_items.battery
                && settings.tray_items.modes
                && settings.tray_items.presets
                && settings.tray_items.ldac,
            "evaluating Linux visibility leaves the saved settings untouched"
        );
    }
}
