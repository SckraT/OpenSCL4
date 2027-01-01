//! Platform presentation for the notification area and its panel.
//! This binding only receives the window's current view. Device commands
//! return to the same handlers as the main window.

use slint::ComponentHandle;

use super::{
    Backend, LibraryBinding, ModesBinding, Preferences, WindowSession, storage_model, with_backend,
};
use crate::{
    AppWindow, Strings,
    app::{
        tray::{
            TrayPanelConnection, TrayPanelNotice, TrayPanelNoticeOwner, TrayPanelView, TrayStatus,
            tray_menu_capabilities, tray_menu_view,
        },
        tray_panel_host::TrayPanelHost,
    },
    config::TrayPlatform,
    tray_window::TrayToggle,
};

pub(super) struct TrayWindows {
    window: slint::Weak<AppWindow>,
    end_event_loop: Box<dyn Fn()>,
    present: Box<dyn Fn(&AppWindow)>,
    exiting: bool,
    pub(super) hidden_to_tray: bool,
    tray_panel: Option<TrayPanelHost>,
}

impl TrayWindows {
    pub(super) fn new(
        window: &AppWindow,
        end_event_loop: Box<dyn Fn()>,
        present: Box<dyn Fn(&AppWindow)>,
    ) -> Self {
        Self {
            window: window.as_weak(),
            end_event_loop,
            present,
            exiting: false,
            hidden_to_tray: false,
            tray_panel: None,
        }
    }

    pub(super) fn status(&mut self, preferences: &mut Preferences, status: TrayStatus) {
        if preferences.apply_tray_status(status) {
            self.restore_hidden();
        }
        if let Some(window) = self.window.upgrade() {
            preferences.publish(&window);
        }
    }

    /// Host loss must not take focus from a manually minimized window.
    pub(super) fn restore_hidden(&mut self) {
        if self.hidden_to_tray && !self.exiting {
            self.show_window();
        }
    }

    /// The user closed the window. While the notification area hosts the icon the app and its session stay there;
    /// otherwise the app ends and [`super::stop`] closes the session once the event loop returns.
    pub(super) fn close_requested(&mut self, preferences: &mut Preferences) {
        if preferences.tray_mut().can_hide() {
            // Only a window the platform actually hid is in the notification area. A failed hide leaves the app on
            // screen, and a tray report has nothing to restore.
            if self.hide_window() {
                self.hidden_to_tray = true;
            }
        } else {
            self.quit(preferences);
        }
    }

    /// Takes the window off screen without touching the session. Returns whether the platform hid it.
    fn hide_window(&self) -> bool {
        let Some(window) = self.window.upgrade() else {
            return false;
        };
        match window.hide() {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!("could not hide the window: {error}");
                false
            }
        }
    }

    /// Shows the window on the last confirmed snapshot the bindings published, without opening a connection.
    pub(super) fn show_window(&mut self) {
        self.hide_tray_panel();
        let Some(window) = self.window.upgrade() else {
            return;
        };
        self.hidden_to_tray = false;
        (self.present)(&window);
    }

    /// Hides the tray panel if it exists; an error is logged and does not stop the main-window path.
    fn hide_tray_panel(&mut self) {
        if let Some(host) = &self.tray_panel
            && let Err(err) = host.hide()
        {
            tracing::warn!("could not hide the tray panel: {err}");
        }
    }

    /// Releases the panel window at Quit or shutdown.
    fn release_tray_panel(&mut self) {
        if let Some(host) = self.tray_panel.take()
            && let Err(err) = host.hide()
        {
            tracing::warn!("could not hide the tray panel on release: {err}");
        }
    }

    /// Creates the one panel host on first use. The closures route panel callbacks back into this backend.
    fn ensure_tray_panel(&mut self) -> bool {
        if self.tray_panel.is_some() {
            return true;
        }
        match TrayPanelHost::new(
            Box::new(|action| with_backend(|backend| backend.on_tray_panel_action(action))),
            Box::new(|| with_backend(Backend::show_window)),
        ) {
            Ok(host) => {
                self.tray_panel = Some(host);
                true
            }
            Err(err) => {
                tracing::warn!("could not create the tray panel: {err}");
                false
            }
        }
    }

    pub(super) fn toggle(&mut self, hosted: bool) {
        if TrayPlatform::current() != TrayPlatform::Windows || !hosted {
            self.show_window();
            return;
        }
        let outcome = self.tray_panel.as_ref().map(|host| {
            let outcome = host.toggle_at_cursor();
            (outcome, host.take_fallback_needed())
        });
        match outcome {
            // A synchronous confirmed width clamp already hid the panel and recorded the fallback for this caller:
            // the backend is still borrowed here, so it presents the main window directly instead of re-entering
            // with_backend.
            Some((_, true)) => self.show_window(),
            Some((
                Ok(TrayToggle::Shown(_) | TrayToggle::Hidden(_) | TrayToggle::IgnoredFocusRace),
                false,
            )) => {}
            Some((Err(err), false)) => {
                tracing::warn!("could not toggle the tray panel: {err}");
                self.show_window();
            }
            None => self.show_window(),
        }
    }

    pub(super) fn render(
        &mut self,
        preferences: &mut Preferences,
        view: &TrayPanelView,
        ldac: Option<bool>,
    ) {
        // The Windows panel is created once from the first hosted icon, before the first click needs its settled
        // layout; a recreated icon reuses the same host.
        if TrayPlatform::current() == TrayPlatform::Windows
            && preferences.tray().hosted()
            && self.tray_panel.is_none()
        {
            let _ = self.ensure_tray_panel();
        }
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let capabilities = tray_menu_capabilities(view, ldac.is_some());
        let visibility = preferences.tray_visibility(capabilities);
        let menu_view = tray_menu_view(view, preferences.settings().tray_items.airplane_mode);
        let battery_line = battery_line(view, &window);
        let mut menu_visibility = visibility;
        if view.busy() {
            menu_visibility.ldac = false;
        }
        preferences
            .tray_mut()
            .show_menu(&menu_view, menu_visibility, &battery_line, ldac);
        let Some(host) = &self.tray_panel else {
            return;
        };
        if !preferences.tray().hosted()
            && let Err(err) = host.hide()
        {
            tracing::warn!("could not hide the tray panel without a hosted tray icon: {err}");
        }
        host.render(
            view,
            visibility,
            preferences.presentation(),
            preferences.settings(),
        );
    }

    /// Ends the app from the notification area's Quit item: the icon goes, then the event loop, after which [`super::stop`]
    /// closes the session and waits for the transport to be released. An explicit quit is not a hide into the
    /// notification area, so a late tray report cannot bring the window back.
    pub(super) fn quit(&mut self, preferences: &mut Preferences) {
        if self.exiting {
            return;
        }
        self.exiting = true;
        self.hidden_to_tray = false;
        self.shutdown(preferences);
        self.hide_window();
        (self.end_event_loop)();
    }

    pub(super) fn shutdown(&mut self, preferences: &mut Preferences) {
        self.release_tray_panel();
        preferences.tray_mut().remove();
    }

    /// Installs a headless panel host whose callbacks route through this backend, for the routing tests.
    #[cfg(test)]
    pub(super) fn install_test_tray_panel(
        &mut self,
    ) -> std::rc::Rc<crate::app::tray_panel_host::test_support::FakeTrayPanelSurface> {
        let (host, surface) = crate::app::tray_panel_host::test_support::headless_host_with(
            Box::new(|action| with_backend(|backend| backend.on_tray_panel_action(action))),
            Box::new(|| with_backend(Backend::show_window)),
        );
        self.tray_panel = Some(host);
        surface
    }

    /// A strong handle to the headless panel's wrapper so a test can invoke its user callbacks.
    #[cfg(test)]
    pub(super) fn tray_panel_window_for_test(
        &self,
    ) -> Option<crate::tray_panel_window_ui::TrayPanelWindow> {
        self.tray_panel.as_ref().map(|host| host.panel())
    }

    /// A clone of the injected host so a test can invoke the asynchronous W2 callbacks outside the backend borrow.
    #[cfg(test)]
    pub(super) fn tray_panel_host_for_test(&self) -> Option<TrayPanelHost> {
        self.tray_panel.clone()
    }
}

/// The shared tray-panel view of the active target, built from the session's confirmed snapshot, the library and
/// the current attempt stage. It reads only the state the window already has: no subscription, poll or
/// connection is started. The stamp carries the attempt epoch and session generation, so an action admitted
/// before a target switch or a new connection generation is rejected even for two devices of one model.
pub(super) fn panel_view(
    target: &WindowSession,
    modes: &ModesBinding,
    library: &LibraryBinding,
    preferences: &Preferences,
) -> TrayPanelView {
    let stamp = target.stamp();
    let Some(entry) = target.devices.active_entry() else {
        return TrayPanelView {
            stamp,
            ..TrayPanelView::default()
        };
    };
    let model = storage_model(entry.model);
    let mut view = TrayPanelView {
        device_name: model.map_or_else(|| entry.model.code().to_owned(), crate::view::model_name),
        art: model.and_then(crate::view::model_art),
        connection: target.connection,
        can_connect: target.connection == TrayPanelConnection::Disconnected,
        can_retry: target.connection == TrayPanelConnection::Failed,
        stamp,
        ..TrayPanelView::default()
    };
    let live = target.connection == TrayPanelConnection::Ready;
    if !matches!(
        target.connection,
        TrayPanelConnection::Connecting | TrayPanelConnection::NoDevice
    ) && let Some(confirmed) = target
        .devices
        .confirmed
        .filter(|state| state.model == entry.model)
    {
        let (name, art) = crate::app::tray_panel::state_name_art(&confirmed);
        view.device_name = name;
        view.art = art;
        view.batteries = crate::app::tray_panel::batteries_from_state(&confirmed);
        let (modes, mode_index) = crate::app::tray_panel::modes_from_state(&confirmed, live);
        view.modes = modes;
        view.mode_index = mode_index;
        view.presets = library.tray_presets(entry.model);
    }
    let (pending_mode, notice, mode_sequence) = modes.tray_feedback();
    let progress = library.tray_preset_progress();
    let preset_sequence = progress.sequence();
    view.pending_mode = pending_mode;
    view.pending_preset = progress.pending().map(str::to_owned);
    view.preset_skipped = progress.skipped();
    view.preset_result = progress.result().cloned();
    // Both notice producers stamp their changes from the one shared clock. The later sequence owns the
    // view's single notice slot; a success or a new selection that clears a notice is an event too, so an
    // older result of the other family cannot come back after it was replaced.
    let mut mode_owns_notice = false;
    if preset_sequence > mode_sequence {
        view.notice_sequence = preset_sequence;
        if let Some(result) = progress.result() {
            view.notice = result.notice;
            view.notice_owner = Some(TrayPanelNoticeOwner::Preset);
            view.preset_result = Some(result.clone());
        }
    } else if mode_sequence > preset_sequence {
        view.notice_sequence = mode_sequence;
        if notice != TrayPanelNotice::None {
            view.notice = notice;
            view.notice_owner = Some(TrayPanelNoticeOwner::Mode);
            mode_owns_notice = true;
        }
    }
    crate::app::tray_panel::apply_airplane_mode_visibility(
        &mut view,
        preferences.settings().tray_items.airplane_mode,
    );
    // Ready offers Retry only for the panel's own failed sound-mode selection whose notice is shown and
    // whose tile is still offered (a hidden Airplane Mode tile has no retryable panel action). A preset
    // result never offers it. A failed connection keeps its reconnect retry (`can_retry` above).
    view.can_retry |= live
        && preferences.settings().tray_items.modes
        && mode_owns_notice
        && modes.tray_retry_key().is_some_and(|key| {
            view.modes
                .iter()
                .any(|mode| mode.enabled && mode.key == key)
        });
    view
}

/// The native menu's one battery line, in the window's language and the same slot words the release window uses.
/// Unknown readings keep the shared dash, so a real 0 % is still shown as `0%`.
fn battery_line(view: &TrayPanelView, window: &AppWindow) -> String {
    let strings = window.global::<Strings>();
    view.batteries
        .iter()
        .map(|battery| {
            let label = match battery.slot {
                crate::app::tray_panel::TrayBatterySlot::Left => strings.get_left_battery(),
                crate::app::tray_panel::TrayBatterySlot::Right => strings.get_right_battery(),
                crate::app::tray_panel::TrayBatterySlot::Case => strings.get_case_battery(),
                crate::app::tray_panel::TrayBatterySlot::Device => strings.get_device_battery(),
            };
            let value = battery
                .percent
                .map_or_else(|| "—".to_owned(), |percent| format!("{percent}%"));
            format!("{label} {value}")
        })
        .collect::<Vec<_>>()
        .join(" · ")
}
