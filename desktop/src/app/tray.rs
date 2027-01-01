//! Tray binding for the main window. The platform host determines whether
//! closing can hide the window while its session stays connected.
pub use super::tray_panel::*;
use crate::{
    Tray, TrayMenuItem,
    config::{Settings, TrayCapabilities, TrayVisibility},
};
#[cfg(test)]
use slint::Model;
use slint::{ModelRc, VecModel};
use std::{cell::RefCell, rc::Rc};

#[cfg(windows)]
mod windows;

/// Whether the notification area is there and whether it shows this app's icon.
///
/// The platform checks the registration after Slint creates the component.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayStatus {
    /// Whether a notification-area host is there at all.
    pub host: bool,
    /// Whether that host shows this app's icon.
    pub registered: bool,
}

/// What the notification area currently has of the app: its icon, a host for it and whether that host shows it.
///
/// [`TrayBinding`] uses [`Self::keeps_app`] to decide what closing the window means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayPresence {
    /// The app has an icon that could be shown.
    pub icon: bool,
    /// A notification-area host is there.
    pub host: bool,
    /// The host shows this app's icon.
    pub registered: bool,
}

impl TrayPresence {
    /// Whether the shell currently shows the icon, so the app can be left there.
    pub const fn hosted(self) -> bool {
        self.icon && self.host && self.registered
    }

    /// The one close rule: only a hosted icon and the `closeToTray` setting keep the app in the notification area.
    pub const fn keeps_app(self, close_to_tray: bool) -> bool {
        self.hosted() && close_to_tray
    }
}

/// What the tray menu shows of the open session.
///
/// The window publishes only the confirmed session and its connection stage. An empty name means
/// the shell has no session to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TraySession {
    /// The confirmed model, or empty while no session is confirmed.
    pub name: String,
    /// Whether the session is confirmed and connected.
    pub connected: bool,
    /// Whether a session is being opened or recovered.
    pub connecting: bool,
}

impl TraySession {
    /// The session a card shows: only a confirmed model makes the tray a device menu instead of "no devices".
    pub fn from_connection(model: &str, ready: bool, connecting: bool) -> Self {
        Self {
            name: model.to_owned(),
            connected: ready && !model.is_empty(),
            connecting: connecting && !model.is_empty(),
        }
    }
}

/// On Windows and Linux, a new icon waits for the first platform report.
pub fn platform_presence(icon: bool) -> TrayPresence {
    let hosted_immediately = !cfg!(any(windows, target_os = "linux"));
    TrayPresence {
        icon,
        host: hosted_immediately,
        registered: icon && hosted_immediately,
    }
}

/// What the icon's own menu asks the app to do.
pub struct TrayHandlers {
    /// Opens the main window, for the menu's Open item.
    pub open: Box<dyn Fn()>,
    /// A left click on the icon: the Windows panel toggle, or the platform's previous open behaviour.
    pub toggle: Box<dyn Fn()>,
    /// Ends the app, for the icon's Quit item.
    pub quit: Box<dyn Fn()>,
    /// Connects the session again, for the menu's Connect item while the session is not connected.
    pub connect: Option<Box<dyn Fn()>>,
    /// Performs the mode or preset request the menu offered, including its original target.
    pub perform: Option<Box<dyn Fn(TrayPanelRequest)>>,
    /// Switches LDAC from the Linux menu item.
    pub set_ldac: Option<Box<dyn Fn(bool)>>,
}

/// A menu row can outlive a render. Keep its ID across label, checkmark and order changes only
/// while the same request is offered. Retire removed IDs so an old click cannot select a new row.
#[derive(Default)]
struct PublishedMenu {
    last_id: i32,
    requests: Vec<(i32, TrayPanelRequest)>,
    modes: ModelRc<TrayMenuItem>,
    presets: ModelRc<TrayMenuItem>,
}

impl PublishedMenu {
    fn publish(&mut self, view: &TrayPanelView, visibility: TrayVisibility) {
        let previous = std::mem::take(&mut self.requests);
        let mut command = |action| {
            let request = view.admit(action)?;
            let id = match previous.iter().find(|(_, old)| *old == request) {
                Some((id, _)) => *id,
                None => {
                    self.last_id = self.last_id.checked_add(1)?;
                    self.last_id
                }
            };
            self.requests.push((id, request));
            Some(id)
        };
        let modes = view
            .modes
            .iter()
            .enumerate()
            .filter(|(_, mode)| visibility.modes && mode.enabled)
            .map(|(index, mode)| TrayMenuItem {
                label: mode.label.as_str().into(),
                selected: view.mode_index == Some(index),
                command: command(TrayPanelAction::ChooseMode(mode.key.clone())).unwrap_or_default(),
            })
            .collect::<Vec<_>>();
        let presets = view
            .presets
            .iter()
            .filter(|_| visibility.presets)
            .map(|preset| TrayMenuItem {
                label: preset.name.as_str().into(),
                selected: preset.state == TrayPresetState::AppliedLast,
                command: command(TrayPanelAction::ApplyStoredQuickPreset(preset.key.clone()))
                    .unwrap_or_default(),
            })
            .collect::<Vec<_>>();
        self.modes = ModelRc::new(VecModel::from(modes));
        self.presets = ModelRc::new(VecModel::from(presets));
    }

    fn request(&self, command: i32) -> Option<TrayPanelRequest> {
        self.requests
            .iter()
            .find(|(id, _)| *id == command)
            .map(|(_, request)| request.clone())
    }
}

/// The notification area as the main window sees it: the icon, what the shell says about it, the settings that
/// decide what closing the window means and the session its menu shows.
///
/// The window asks [`Self::can_hide`], publishes its [`TraySession`] and passes the platform's reports along.
/// A report that the icon was lost lets the window show itself again if the app hid it in the tray.
pub struct TrayBinding {
    /// The icon, while the settings show it. Dropping it takes the icon away.
    icon: Option<Tray>,
    /// What the shell has of the app's icon.
    presence: TrayPresence,
    /// Whether the user chose to keep the app in the notification area instead of quitting on close.
    close_to_tray: bool,
    /// The session the menu last showed.
    session: TraySession,
    menu: Rc<RefCell<PublishedMenu>>,
    #[cfg(windows)]
    windows_watch: Option<WindowsWatch>,
}

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WindowsTrayCheck {
    AfterAdd,
    Periodic,
}

#[cfg(windows)]
struct WindowsWatch {
    _timer: slint::Timer,
    make_handlers: fn() -> TrayHandlers,
    poll: fn(WindowsTrayCheck),
    retry: windows::Retry,
    last_report: Option<TrayStatus>,
}

#[cfg(windows)]
impl WindowsWatch {
    fn new(make_handlers: fn() -> TrayHandlers, poll: fn(WindowsTrayCheck)) -> Self {
        let timer = slint::Timer::default();
        timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(1),
            move || poll(WindowsTrayCheck::Periodic),
        );
        Self {
            _timer: timer,
            make_handlers,
            poll,
            retry: windows::Retry::default(),
            last_report: None,
        }
    }

    fn confirm_after_add(&self, icon: &Tray) {
        let icon = icon.as_weak();
        let poll = self.poll;
        // Slint runs due timers before its change handlers, which issue NIM_ADD.
        // Post from the timer so confirmation runs after those handlers, even when the tray
        // was built inside a timer itself. The weak handle cancels the check for a dropped tray.
        slint::Timer::single_shot(std::time::Duration::ZERO, move || {
            if let Err(error) =
                icon.upgrade_in_event_loop(move |_| poll(WindowsTrayCheck::AfterAdd))
            {
                tracing::warn!("could not schedule tray registration confirmation: {error}");
            }
        });
    }
}

impl TrayBinding {
    /// Builds the tray from the saved settings. Windows checks it on the Slint thread after the deferred add.
    pub fn platform(
        settings: &Settings,
        make_handlers: fn() -> TrayHandlers,
        #[cfg(windows)] poll: fn(WindowsTrayCheck),
    ) -> Self {
        let menu = Rc::default();
        let icon = if settings.tray {
            Self::make_icon(make_handlers(), &menu)
        } else {
            None
        };
        let binding = Self {
            presence: platform_presence(icon.is_some()),
            icon,
            menu,
            close_to_tray: settings.close_to_tray,
            session: TraySession::default(),
            #[cfg(windows)]
            windows_watch: settings
                .tray
                .then(|| WindowsWatch::new(make_handlers, poll)),
        };
        // The optional sections start off until the window publishes its view; every render_tray computes them with
        // the shared visibility rule and calls apply_visibility again, including after an icon is recreated.
        binding.apply_visibility(TrayVisibility::default());
        #[cfg(windows)]
        if let (Some(icon), Some(watch)) = (&binding.icon, &binding.windows_watch) {
            watch.confirm_after_add(icon);
        }
        binding
    }

    fn make_icon(handlers: TrayHandlers, menu: &Rc<RefCell<PublishedMenu>>) -> Option<Tray> {
        let icon = match Tray::new() {
            Ok(icon) => icon,
            Err(err) => {
                tracing::warn!("could not make the tray icon: {err}");
                return None;
            }
        };
        #[cfg(windows)]
        if let Some(bitmap) = windows::rasterize_icon(&icon.get_app_icon(), windows::icon_size()) {
            icon.set_app_icon(bitmap);
        }
        icon.set_keep_connect_slot(cfg!(target_os = "linux"));
        icon.on_open(handlers.open);
        icon.on_toggle(handlers.toggle);
        icon.on_quit(handlers.quit);
        if let Some(connect) = handlers.connect {
            icon.on_connect(connect);
        }
        if let Some(perform) = handlers.perform {
            let menu = Rc::downgrade(menu);
            icon.on_perform(move |command| {
                // Release the borrow before the handler republishes the busy menu.
                let request = menu
                    .upgrade()
                    .and_then(|menu| menu.borrow().request(command));
                if let Some(request) = request {
                    perform(request);
                }
            });
        }
        if let Some(set_ldac) = handlers.set_ldac {
            icon.on_set_ldac(set_ldac);
        }
        Some(icon)
    }

    /// A binding without a platform icon and with the given presence. Tests drive close, restore and quit with it,
    /// so the lifecycle runs without a notification area or a display.
    #[cfg(test)]
    pub fn presence(host: bool, registered: bool, close_to_tray: bool) -> Self {
        Self {
            icon: None,
            menu: Rc::default(),
            presence: TrayPresence {
                icon: true,
                host,
                registered,
            },
            close_to_tray,
            session: TraySession::default(),
            #[cfg(windows)]
            windows_watch: None,
        }
    }

    /// Whether the shell currently shows the icon, so the app can be left there.
    pub fn hosted(&self) -> bool {
        self.presence.hosted()
    }

    /// Applies the one visibility rule to the native icon's menu. The caller computes the flags with
    /// [`crate::config::TrayItems::visibility`] from the saved settings, [`Self::hosted`] and the confirmed model's
    /// capabilities; the tray panel consumes the same flags without `ldac`. Reapply this after an icon is recreated.
    pub fn apply_visibility(&self, visibility: TrayVisibility) {
        let Some(icon) = &self.icon else {
            return;
        };
        icon.set_show_battery(visibility.battery);
        icon.set_show_modes(visibility.modes);
        icon.set_show_presets(visibility.presets);
        icon.set_show_ldac(visibility.ldac);
    }

    /// Whether closing the window keeps the app and its session in the notification area instead of ending them.
    pub fn can_hide(&mut self) -> bool {
        #[cfg(windows)]
        if self.close_to_tray
            && let Some(status) = self.observe_windows()
        {
            return self.can_hide_after_report(status);
        }
        self.presence.keeps_app(self.close_to_tray)
    }

    #[cfg(windows)]
    fn can_hide_after_report(&mut self, status: TrayStatus) -> bool {
        // The user can close before the first tick or immediately after the notification area disappears.
        // Remember this observation so the next tick can report a loss even if no earlier tick saw the icon.
        self.apply(status);
        self.presence.keeps_app(self.close_to_tray)
    }

    pub fn set_close_to_tray(&mut self, close_to_tray: bool) {
        self.close_to_tray = close_to_tray;
    }

    /// Checks the current component without attempting a retry from an icon callback.
    #[cfg(windows)]
    pub fn observe_windows(&mut self) -> Option<TrayStatus> {
        let watch = self.windows_watch.as_mut()?;
        let status = windows::observe().status();
        if status.registered {
            watch.retry = windows::Retry::default();
        }
        Some(status)
    }

    /// Gets the current notification-area status and whether Slint should try another NIM_ADD.
    #[cfg(windows)]
    pub fn poll_windows(&mut self, check: WindowsTrayCheck) -> Option<(TrayStatus, bool)> {
        let watch = self.windows_watch.as_mut()?;
        let observed = windows::observe();
        let status = observed.status();
        if check == WindowsTrayCheck::AfterAdd && !status.registered {
            return None;
        }
        let changed = watch.last_report.replace(status) != Some(status);
        let retry = watch.retry.should_retry(&observed);
        (changed
            || retry
            || self.presence.host != status.host
            || self.presence.registered != status.registered)
            .then_some((status, retry))
    }

    /// The caller restores a hidden window before doing this. Dropping Slint's last keepalive
    /// object would otherwise enqueue a quit request.
    #[cfg(windows)]
    pub fn retry_windows_registration(&mut self) {
        let Some(watch) = &self.windows_watch else {
            return;
        };
        tracing::warn!("Windows is not hosting the tray icon; retrying registration");
        // Slint only tries NIM_ADD once per component. Drop the old tray before making another.
        drop(self.icon.take());
        self.menu = Rc::default();
        self.icon = Self::make_icon((watch.make_handlers)(), &self.menu);
        if let Some(icon) = &self.icon {
            watch.confirm_after_add(icon);
        }
        self.presence.icon = self.icon.is_some();
        self.apply_visibility(TrayVisibility::default());
        self.render_session();
    }

    /// Applies what the platform reports about the icon and says whether the shell stopped hosting it. A hidden
    /// window then has nowhere to come back from; the window decides whether it was hidden there, and only such a
    /// window is shown again ([`TrayPresence::keeps_app`] stays the close rule).
    pub fn apply(&mut self, status: TrayStatus) -> bool {
        let was_hosted = self.hosted();
        self.presence.host = status.host;
        self.presence.registered = status.registered && self.presence.icon;
        was_hosted && !self.hosted()
    }

    /// Publishes the shared tray-panel view to the native menu with the W4 visibility flags and the optional LDAC
    /// state. The menu is rebuilt from the same view the panel shows: device and connection stage, batteries, the
    /// enabled sound modes, the saved quick presets and their applied mark. `ldac` is `None` when the confirmed state
    /// does not report LDAC.
    pub fn show_menu(
        &mut self,
        view: &TrayPanelView,
        visibility: TrayVisibility,
        battery_line: &str,
        ldac: Option<bool>,
    ) {
        self.session = TraySession::from_connection(
            view.device_name.as_str(),
            view.connection == TrayPanelConnection::Ready,
            matches!(
                view.connection,
                TrayPanelConnection::Connecting | TrayPanelConnection::Recovering
            ),
        );
        self.render_session();
        self.menu.borrow_mut().publish(view, visibility);
        let Some(icon) = &self.icon else {
            return;
        };
        icon.set_battery(battery_line.into());
        let menu = self.menu.borrow();
        icon.set_modes(menu.modes.clone());
        icon.set_presets(menu.presets.clone());
        icon.set_has_ldac(ldac.is_some());
        icon.set_ldac(ldac == Some(true));
        self.apply_visibility(visibility);
    }

    /// The session the menu currently shows.
    #[cfg(test)]
    pub fn session(&self) -> &TraySession {
        &self.session
    }

    #[cfg(test)]
    pub fn mode_request(&self, index: i32) -> Option<TrayPanelRequest> {
        let menu = self.menu.borrow();
        menu.request(menu.modes.row_data(usize::try_from(index).ok()?)?.command)
    }

    #[cfg(test)]
    pub fn preset_request(&self, name: &str) -> Option<TrayPanelRequest> {
        let menu = self.menu.borrow();
        menu.request(menu.presets.iter().find(|item| item.label == name)?.command)
    }

    #[cfg(test)]
    pub fn published_modes(&self) -> Vec<String> {
        let menu = self.menu.borrow();
        menu.modes
            .iter()
            .filter_map(|item| match menu.request(item.command)?.action {
                TrayPanelAction::ChooseMode(key) => Some(key),
                _ => None,
            })
            .collect()
    }

    #[cfg(test)]
    pub fn published_presets(&self) -> Vec<(String, bool, bool)> {
        self.menu
            .borrow()
            .presets
            .iter()
            .map(|item| (item.label.to_string(), item.command != 0, item.selected))
            .collect()
    }

    /// Puts the last published session on the icon, once it exists.
    fn render_session(&self) {
        let Some(icon) = &self.icon else {
            return;
        };
        icon.set_has_device(!self.session.name.is_empty());
        icon.set_device_name(self.session.name.as_str().into());
        icon.set_connected(self.session.connected);
        icon.set_connecting(self.session.connecting);
    }

    /// Takes the icon away when the app ends.
    pub fn remove(&mut self) {
        #[cfg(windows)]
        {
            self.windows_watch = None;
        }
        self.icon = None;
        self.menu = Rc::default();
        self.presence.icon = false;
        self.presence.registered = false;
    }
}

/// Starts the Linux StatusNotifier watcher. Windows checks the icon from the binding's Slint timer.
pub fn watch_host(
    runtime: &tokio::runtime::Handle,
    report: impl Fn(TrayStatus) + Send + 'static,
) -> Option<tokio::task::JoinHandle<()>> {
    #[cfg(target_os = "linux")]
    {
        Some(runtime.spawn(crate::linux_tray::watch(report)))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (runtime, report);
        None
    }
}
/// What the shared tray-panel view can offer the panel and the window's native menu.
///
/// Capabilities follow the confirmed model and its data, not only the current link stage: a stale view after link
/// loss keeps its known capabilities. The connection stage gates writes.
pub fn tray_menu_capabilities(view: &TrayPanelView, ldac_reported: bool) -> TrayCapabilities {
    let known_model = !view.device_name.is_empty();
    TrayCapabilities {
        battery: !view.batteries.is_empty(),
        modes: !view.modes.is_empty(),
        presets: known_model,
        ldac: known_model && ldac_reported,
    }
}

/// The view published to the native menu: the optional Airplane Mode tile follows the saved tray setting, and while
/// a tray command is pending no menu mode or preset offers an action. Republishing a busy menu
/// also retires the previous commands.
pub fn tray_menu_view(view: &TrayPanelView, airplane_mode_visible: bool) -> TrayPanelView {
    let mut menu = view.clone();
    super::tray_panel::apply_airplane_mode_visibility(&mut menu, airplane_mode_visible);
    if view.busy() {
        menu.modes.clear();
        menu.mode_index = None;
        for preset in &mut menu.presets {
            preset.enabled = false;
        }
    }
    menu
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{TrayItems, TrayPlatform};

    fn ready_menu() -> TrayPanelView {
        TrayPanelView {
            device_name: "A3954".into(),
            connection: TrayPanelConnection::Ready,
            stamp: TrayPanelStamp::new(1, 2),
            modes: ["Normal", "Transparency"]
                .map(|key| TrayPanelMode {
                    key: key.into(),
                    label: key.into(),
                    enabled: true,
                })
                .into(),
            presets: vec![TrayPanelPreset {
                name: "Work".into(),
                key: "Work".into(),
                enabled: true,
                revision: 15,
                state: TrayPresetState::NotApplied,
            }],
            ..TrayPanelView::default()
        }
    }

    const MENU_ACTIONS: TrayVisibility = TrayVisibility {
        modes: true,
        presets: true,
        battery: false,
        ldac: false,
    };

    fn headless_tray(received: &Rc<RefCell<Vec<TrayPanelRequest>>>) -> (TrayBinding, Tray) {
        crate::test_window::hold_window();
        i_slint_backend_testing::init_no_event_loop();
        let received = Rc::clone(received);
        let mut tray = TrayBinding::presence(true, true, true);
        let icon = TrayBinding::make_icon(
            TrayHandlers {
                open: Box::new(|| {}),
                toggle: Box::new(|| {}),
                quit: Box::new(|| {}),
                connect: None,
                set_ldac: None,
                perform: Some(Box::new(move |request| received.borrow_mut().push(request))),
            },
            &tray.menu,
        )
        .expect("the tray component compiles and loads");
        tray.icon = Some(icon.clone_strong());
        (tray, icon)
    }

    #[test]
    fn delayed_native_click_keeps_the_published_mode_after_reorder() {
        let received = Rc::default();
        let (mut tray, icon) = headless_tray(&received);
        let mut view = ready_menu();
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        let selected = icon.get_modes().row_data(1).unwrap();
        assert_eq!("Transparency", selected.label.as_str());
        view.modes.reverse();
        view.modes[0].label = "Прозрачность".into();
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        assert_eq!(
            "Normal",
            icon.get_modes().row_data(1).unwrap().label.as_str()
        );
        icon.invoke_perform(selected.command);
        assert_eq!(
            &[TrayPanelRequest {
                action: TrayPanelAction::ChooseMode("Transparency".into()),
                stamp: TrayPanelStamp::new(1, 2),
                preset_revision: 0,
            }],
            received.borrow().as_slice()
        );
    }

    #[test]
    fn delayed_native_click_cannot_retarget_a_same_named_preset() {
        let received = Rc::default();
        let (mut tray, icon) = headless_tray(&received);
        let mut view = ready_menu();
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        let before = icon.get_presets().row_data(0).unwrap();
        view.presets[0].revision += 1;
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        icon.invoke_perform(before.command);
        assert!(received.borrow().is_empty());
        let updated = icon.get_presets().row_data(0).unwrap();
        icon.invoke_perform(updated.command);
        assert_eq!(
            &[TrayPanelRequest {
                action: TrayPanelAction::ApplyStoredQuickPreset("Work".into()),
                stamp: TrayPanelStamp::new(1, 2),
                preset_revision: 16,
            }],
            received.borrow().as_slice()
        );
    }

    #[test]
    fn delayed_native_clicks_do_not_cross_a_reconnect_or_another_device_of_the_same_model() {
        let received = Rc::default();
        let (mut tray, icon) = headless_tray(&received);
        let mut view = ready_menu();
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        for stamp in [TrayPanelStamp::new(1, 3), TrayPanelStamp::new(2, 3)] {
            let mode = icon.get_modes().row_data(0).unwrap();
            let preset = icon.get_presets().row_data(0).unwrap();
            view.stamp = stamp;
            tray.show_menu(&view, MENU_ACTIONS, "", None);
            icon.invoke_perform(mode.command);
            icon.invoke_perform(preset.command);
            assert!(received.borrow().is_empty());
        }
    }

    #[test]
    fn a_busy_menu_retires_both_commands_even_when_the_same_entries_return() {
        let received = Rc::default();
        let (mut tray, icon) = headless_tray(&received);
        let mut view = ready_menu();
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        let mode = icon.get_modes().row_data(0).unwrap();
        let preset = icon.get_presets().row_data(0).unwrap();
        view.pending_preset = Some("Work".into());
        tray.show_menu(&tray_menu_view(&view, true), MENU_ACTIONS, "", None);
        assert_eq!(0, icon.get_modes().row_count());
        assert_eq!(0, icon.get_presets().row_data(0).unwrap().command);
        icon.invoke_perform(mode.command);
        icon.invoke_perform(preset.command);
        view.pending_preset = None;
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        icon.invoke_perform(mode.command);
        icon.invoke_perform(preset.command);
        assert!(received.borrow().is_empty());
    }

    #[test]
    fn a_removed_mode_and_a_deleted_preset_cannot_redirect_to_their_neighbours() {
        let received = Rc::default();
        let (mut tray, icon) = headless_tray(&received);
        let mut view = ready_menu();
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        let mode = icon.get_modes().row_data(0).unwrap();
        let preset = icon.get_presets().row_data(0).unwrap();
        view.modes.remove(0);
        view.presets.clear();
        tray.show_menu(&view, MENU_ACTIONS, "", None);
        icon.invoke_perform(mode.command);
        icon.invoke_perform(preset.command);
        assert!(received.borrow().is_empty());
        assert_eq!(
            "Transparency",
            icon.get_modes().row_data(0).unwrap().label.as_str()
        );
    }

    #[test]
    fn removing_an_icon_invalidates_its_queued_actions() {
        let received = Rc::default();
        let (mut tray, old_icon) = headless_tray(&received);
        tray.show_menu(&ready_menu(), MENU_ACTIONS, "", None);
        let mode = old_icon.get_modes().row_data(0).unwrap();
        tray.remove();
        old_icon.invoke_perform(mode.command);
        assert!(received.borrow().is_empty());
    }

    #[test]
    fn the_window_hides_only_while_the_shell_hosts_the_icon_and_the_settings_ask_for_it() {
        assert!(TrayBinding::presence(true, true, true).can_hide());
        assert!(
            !TrayBinding::presence(true, true, false).can_hide(),
            "the settings ask for a quit even though the tray is there"
        );
        assert!(
            !TrayBinding::presence(true, false, true).can_hide(),
            "a host without this app's icon cannot bring the window back"
        );
        assert!(
            !TrayBinding::presence(false, false, true).can_hide(),
            "no notification area, no hiding"
        );
    }

    #[cfg(windows)]
    #[test]
    fn closing_before_the_first_tick_records_registration_for_the_loss_watcher() {
        let mut tray = TrayBinding::presence(false, false, true);
        assert!(tray.can_hide_after_report(TrayStatus {
            host: true,
            registered: true,
        }));
        assert!(tray.apply(TrayStatus::default()));
        assert!(!tray.can_hide());
    }

    #[test]
    fn a_new_icon_waits_for_registration_on_windows_and_linux() {
        let with_icon = platform_presence(true);
        assert!(with_icon.icon);
        let hosted_immediately = !cfg!(any(windows, target_os = "linux"));
        assert_eq!(with_icon.host, hosted_immediately);
        assert_eq!(with_icon.registered, hosted_immediately);
        assert_eq!(with_icon.keeps_app(true), hosted_immediately);

        let without_icon = platform_presence(false);
        assert!(!without_icon.icon);
        assert!(!without_icon.keeps_app(true));
    }

    #[test]
    fn the_shared_close_rule_needs_the_icon_a_host_and_the_setting() {
        let hosted = TrayPresence {
            icon: true,
            host: true,
            registered: true,
        };
        assert!(hosted.hosted());
        assert!(hosted.keeps_app(true));
        assert!(
            !hosted.keeps_app(false),
            "the closeToTray setting wins over a hosted icon"
        );
        for missing in [
            TrayPresence {
                icon: false,
                ..hosted
            },
            TrayPresence {
                host: false,
                ..hosted
            },
            TrayPresence {
                registered: false,
                ..hosted
            },
        ] {
            assert!(!missing.hosted(), "{missing:?}");
            assert!(!missing.keeps_app(true), "{missing:?}");
        }
    }

    #[test]
    fn the_menu_shows_only_a_confirmed_session() {
        assert_eq!(
            TraySession::from_connection("A3954", true, false),
            TraySession {
                name: "A3954".to_owned(),
                connected: true,
                connecting: false,
            }
        );
        assert_eq!(
            TraySession::from_connection("A3954", false, true),
            TraySession {
                name: "A3954".to_owned(),
                connected: false,
                connecting: true,
            }
        );
        let none = TraySession::from_connection("", false, true);
        assert!(none.name.is_empty());
        assert!(!none.connected);
        assert!(!none.connecting, "no confirmed model, no device line");
    }

    #[test]
    fn a_lost_host_is_reported_once() {
        let mut tray = TrayBinding::presence(true, true, true);
        assert!(
            tray.apply(TrayStatus {
                host: true,
                registered: false,
            }),
            "the host dropped the icon"
        );
        assert!(!tray.hosted());
        assert!(
            !tray.can_hide(),
            "without a hosted icon the window must not stay hidden with no way back"
        );
        assert!(
            !tray.apply(TrayStatus::default()),
            "an already lost host is not reported twice"
        );

        // The host comes back and registers the icon; losing it again is a new report.
        assert!(!tray.apply(TrayStatus {
            host: true,
            registered: true,
        }));
        assert!(tray.can_hide(), "the hosted icon again allows hiding");
        assert!(tray.apply(TrayStatus {
            host: true,
            registered: false,
        }));
        assert!(!tray.can_hide());
    }

    /// The legacy tray's optional sections come from the confirmed snapshot: a missing battery value, no sound
    /// modes, an unreported LDAC or a non-connected state all remove their section. The platform rule then hides
    /// LDAC on Windows even when the saved choice is true and the model reports it, while Linux keeps the switch.
    #[test]
    fn tray_capabilities_follow_the_session_and_windows_never_shows_ldac() {
        let mut view = TrayPanelView::default();
        assert_eq!(
            tray_menu_capabilities(&view, true),
            TrayCapabilities::default()
        );
        view.device_name = "A3954".into();
        view.batteries.push(TrayPanelBattery {
            slot: TrayBatterySlot::Left,
            percent: Some(97),
        });
        view.modes.push(TrayPanelMode {
            key: "Normal".into(),
            label: "Normal".into(),
            enabled: true,
        });
        let all = tray_menu_capabilities(&view, true);
        assert_eq!(
            TrayCapabilities {
                battery: true,
                modes: true,
                presets: true,
                ldac: true,
            },
            all
        );

        let items = TrayItems::default();
        assert_eq!(
            TrayVisibility {
                battery: true,
                modes: true,
                presets: true,
                ldac: false,
            },
            items.visibility(TrayPlatform::Windows, true, all),
            "Windows hides LDAC from the menu even with ldac = true saved"
        );
        let linux = items.visibility(TrayPlatform::Linux, true, all);
        assert!(linux.ldac, "Linux keeps the user's tray LDAC choice");
        assert!(linux.battery && linux.modes && linux.presets);
        assert!(
            items.ldac,
            "computing the visibility does not reset the saved LDAC choice"
        );
        assert!(!tray_menu_capabilities(&view, false).ldac);
        view.modes.clear();
        assert!(!tray_menu_capabilities(&view, true).modes);
        view.batteries.clear();
        assert!(!tray_menu_capabilities(&view, true).battery);
    }
    #[test]
    fn the_menu_keeps_the_published_session() {
        let mut tray = TrayBinding::presence(false, false, true);
        let view = TrayPanelView {
            device_name: "A3954".into(),
            connection: super::TrayPanelConnection::Ready,
            ..TrayPanelView::default()
        };
        tray.show_menu(&view, TrayVisibility::default(), "", None);
        assert_eq!(
            tray.session(),
            &TraySession::from_connection("A3954", true, false)
        );
    }

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn the_host_watcher_has_nothing_to_report_without_a_linux_host() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("the test runtime starts");
        assert!(
            super::watch_host(runtime.handle(), |_| {}).is_none(),
            "only Linux has a background watcher"
        );
    }
}
