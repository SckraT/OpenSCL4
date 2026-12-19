//! The notification area: the release window's tray menu, and the lifecycle binding that decides whether closing a
//! window leaves the app there. The pilot uses the same binding, so its session survives a close, a restore from the
//! tray brings the window back to the last confirmed snapshot, and an explicit quit ends the app. The platform's
//! answer about the icon — whether a shell hosts it at all — lives here rather than in either window.
//!
//! One rule decides a close for both windows ([`TrayPresence::keeps_app`]): a hosted icon and the `closeToTray`
//! setting keep the app in the notification area, anything else ends it. One watcher starts both windows' host
//! reports ([`watch_host`]). The release window keeps its own menu and rendering, tied to its legacy controller, so
//! this ticket does not move it onto [`TrayBinding`]; moving it belongs to the switch to the new shell, and until
//! then its presence conversion ([`release_tray_presence`]) and report reaction ([`tray_report`]) are shared here
//! and tested next to the rule.

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::{App, Connection, TrayPendingMode, with_app};
use crate::{
    Strings, Tray, TrayPreset,
    app::tray_panel_host::TrayPanelHost,
    config::{Settings, TrayCapabilities, TrayPlatform, TrayVisibility},
    controller::Command,
    model::battery::is_only_one_earbud_connected,
    overview,
    rows::{self, Edit},
    tray_window::TrayToggle,
};
use openscq30_lib::settings::{Setting, SettingId};

pub use super::tray_panel::*;

fn native_battery_value(value: &str) -> String {
    value.replace(['\u{2068}', '\u{2069}'], "")
}

fn new_tray() -> Option<Tray> {
    let tray = match Tray::new() {
        Ok(tray) => tray,
        Err(err) => {
            tracing::warn!("could not make the tray icon: {err}");
            return None;
        }
    };
    tray.on_open(|| with_app(App::show_main_window));
    tray.on_toggle(|| with_app(App::toggle_tray_panel));
    tray.on_quit(|| with_app(App::quit));
    tray.on_connect(|| with_app(App::tray_menu_connect));
    tray.on_choose_mode(|index| with_app(|app| app.tray_menu_choose_mode(index)));
    tray.on_apply_preset(|name| {
        with_app(|app| app.tray_menu_apply_preset(name.as_str()));
    });
    tray.on_set_ldac(|on| with_app(|app| app.tray_menu_set_ldac(on)));
    Some(tray)
}

/// Whether the notification area is there and whether it shows this app's icon.
///
/// Windows takes the icon as it is created and has no host to ask; Linux asks its StatusNotifier watcher, so the app
/// must not hide its window on the strength of having created an icon. The pilot passes the report to
/// [`TrayBinding::apply`], which owns what a close then means.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrayStatus {
    /// Whether a notification-area host is there at all.
    pub host: bool,
    /// Whether that host shows this app's icon.
    pub registered: bool,
}

/// What the notification area currently has of the app: its icon, a host for it and whether that host shows it.
///
/// Both windows decide what closing means with the one [`Self::keeps_app`] rule: the release window keeps its state
/// in its own fields, the pilot in [`TrayBinding`], and nothing else may duplicate the rule.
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
/// The pilot publishes only the confirmed session and its connection stage; the menu's device, mode, preset and LDAC
/// sections stay off until their own tickets wire them to the session, so the menu never claims a state it does not
/// have. Empty means the shell has no session to show and the menu says so.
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

/// The presence a platform icon starts with: Windows takes the icon as it is created, while Linux waits for the
/// StatusNotifier watcher to report a host.
pub fn platform_presence(icon: bool) -> TrayPresence {
    TrayPresence {
        icon,
        host: !cfg!(target_os = "linux"),
        registered: icon && !cfg!(target_os = "linux"),
    }
}

/// What the icon's own menu asks the app to do.
pub type TrayPresetHandler = Box<dyn Fn(&str)>;

pub struct TrayHandlers {
    /// Opens the main window, for the menu's Open item.
    pub open: Box<dyn Fn()>,
    /// A left click on the icon: the Windows panel toggle, or the platform's previous open behaviour.
    pub toggle: Box<dyn Fn()>,
    /// Ends the app, for the icon's Quit item.
    pub quit: Box<dyn Fn()>,
    /// Connects the session again, for the menu's Connect item while the session is not connected.
    pub connect: Option<Box<dyn Fn()>>,
    /// Selects the sound mode at a position of the menu's published mode list.
    pub choose_mode: Option<Box<dyn Fn(i32)>>,
    /// Applies the quick preset with the user's saved name from the menu.
    pub apply_preset: Option<TrayPresetHandler>,
    /// Switches LDAC from the Linux menu item.
    pub set_ldac: Option<Box<dyn Fn(bool)>>,
}

/// The notification area as the pilot's window sees it: the icon, what the shell says about it, the settings that
/// decide what closing the window means and the session its menu shows.
///
/// The window only asks [`Self::can_hide`], publishes its [`TraySession`] and passes the platform's reports along;
/// the rules stay here. Windows takes the icon when it is created, while Linux has no guaranteed host: its
/// StatusNotifier watcher says whether one registered the item, and a lost host is reported so a window the app hid
/// there comes back instead of being left unreachable.
pub struct TrayBinding {
    /// The icon, while the settings show it. Dropping it takes the icon away.
    icon: Option<Tray>,
    /// What the shell has of the app's icon.
    presence: TrayPresence,
    /// Whether the user chose to keep the app in the notification area instead of quitting on close.
    close_to_tray: bool,
    /// The session the menu last showed.
    session: TraySession,
}

impl TrayBinding {
    /// The pilot's tray. The icon is created when the settings show a notification area; the menu's device, mode,
    /// preset and LDAC sections stay off until their own tickets publish them, and Linux learns from the watcher
    /// whether a host registered the icon, so a close before that report ends the app instead of hiding an
    /// unreachable window.
    pub fn platform(settings: &Settings, handlers: TrayHandlers) -> Self {
        let icon = if settings.tray {
            match Tray::new() {
                Ok(icon) => {
                    icon.on_open(handlers.open);
                    icon.on_toggle(handlers.toggle);
                    icon.on_quit(handlers.quit);
                    if let Some(connect) = handlers.connect {
                        icon.on_connect(connect);
                    }
                    if let Some(choose_mode) = handlers.choose_mode {
                        icon.on_choose_mode(choose_mode);
                    }
                    if let Some(apply_preset) = handlers.apply_preset {
                        icon.on_apply_preset(move |name| apply_preset(name.as_str()));
                    }
                    if let Some(set_ldac) = handlers.set_ldac {
                        icon.on_set_ldac(set_ldac);
                    }
                    Some(icon)
                }
                Err(err) => {
                    tracing::warn!("could not make the tray icon: {err}");
                    None
                }
            }
        } else {
            None
        };
        // Windows hands the icon to the shell as it is created; Linux waits for the watcher to report a host.
        let binding = Self {
            presence: platform_presence(icon.is_some()),
            icon,
            close_to_tray: settings.close_to_tray,
            session: TraySession::default(),
        };
        // The optional sections start off until the window publishes its view; every render_tray computes them with
        // the shared visibility rule and calls apply_visibility again, including after an icon is recreated.
        binding.apply_visibility(TrayVisibility::default());
        binding
    }

    /// A binding without a platform icon and with the given presence. Tests drive close, restore and quit with it,
    /// so the lifecycle runs without a notification area or a display.
    #[cfg(test)]
    pub fn presence(host: bool, registered: bool, close_to_tray: bool) -> Self {
        Self {
            icon: None,
            presence: TrayPresence {
                icon: true,
                host,
                registered,
            },
            close_to_tray,
            session: TraySession::default(),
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
    pub fn can_hide(&self) -> bool {
        self.presence.keeps_app(self.close_to_tray)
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

    /// Publishes what the menu shows of the open session. The binding keeps it for the next icon, so the menu never
    /// shows "no devices" while a session is confirmed.
    pub fn show_session(&mut self, session: TraySession) {
        self.session = session;
        self.render_session();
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
        let Some(icon) = &self.icon else {
            return;
        };
        icon.set_battery(battery_line.into());
        let mut modes: Vec<SharedString> = Vec::new();
        let mut mode_index = -1;
        for (position, mode) in view.modes.iter().enumerate() {
            if !mode.enabled {
                continue;
            }
            if view.mode_index == Some(position) {
                mode_index = i32::try_from(modes.len()).unwrap_or(-1);
            }
            modes.push(SharedString::from(mode.label.as_str()));
        }
        icon.set_modes(ModelRc::new(VecModel::from(modes)));
        icon.set_mode_index(mode_index);
        let presets: Vec<TrayPreset> = view
            .presets
            .iter()
            .map(|preset| TrayPreset {
                name: preset.name.as_str().into(),
                applied: preset.state == TrayPresetState::AppliedLast,
                enabled: preset.enabled,
            })
            .collect();
        icon.set_presets(ModelRc::new(VecModel::from(presets)));
        icon.set_has_ldac(ldac.is_some());
        icon.set_ldac(ldac == Some(true));
        icon.set_show_battery(visibility.battery);
        icon.set_show_modes(visibility.modes);
        icon.set_show_presets(visibility.presets);
        icon.set_show_ldac(visibility.ldac);
    }

    /// The session the menu currently shows.
    #[cfg(test)]
    pub fn session(&self) -> &TraySession {
        &self.session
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
        self.icon = None;
        self.presence.icon = false;
        self.presence.registered = false;
    }
}

/// Starts the platform's report about the icon. Only Linux has a notification-area host to ask; elsewhere an icon
/// that was created is hosted and no report follows.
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

/// The release window's notification-area state from its icon and the platform's report. The release window keeps
/// the state in its own fields; only the close rule and the report are shared with the pilot's [`TrayBinding`].
pub(super) fn release_tray_presence(icon: bool, status: TrayStatus) -> TrayPresence {
    TrayPresence {
        icon,
        host: status.host,
        registered: status.registered && icon,
    }
}

/// What a platform report does to the release window.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum TrayReport {
    /// The host or the registration did not change.
    Unchanged,
    /// The icon state changed; `reopen` says the shell stopped showing the icon while the window may be hidden.
    Changed { reopen: bool },
}

/// The release window's reaction to a tray report: a lost registration brings a hidden window back, any other change
/// only updates the icon state.
pub(super) fn tray_report(previous: TrayPresence, current: TrayPresence) -> TrayReport {
    if previous.host == current.host && previous.registered == current.registered {
        TrayReport::Unchanged
    } else {
        TrayReport::Changed {
            reopen: previous.registered && !current.registered,
        }
    }
}

/// What the release window's confirmed state offers the tray menu. A non-connected session has no optional
/// section (the menu hides them then). Quick presets are a client feature every connected model gets, so an empty
/// preset list still shows its "No presets yet" item, as it did before.
fn release_tray_capabilities(
    connected: bool,
    battery_line: &str,
    mode_count: usize,
    ldac_reported: bool,
) -> TrayCapabilities {
    if !connected {
        return TrayCapabilities::default();
    }
    TrayCapabilities {
        battery: !battery_line.is_empty(),
        modes: mode_count > 0,
        presets: true,
        ldac: ldac_reported,
    }
}

/// What the shared tray-panel view can offer the panel and the pilot's native menu.
///
/// Capabilities follow the confirmed model and its data, not only the current link stage: a stale view after link
/// loss keeps the sections the model offered, and the stage itself gates every write. The legacy menu's template
/// still shows its optional sections only while connected, so this changes nothing it drew before.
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
/// a tray command is pending no menu mode or preset offers an action. The menu callbacks still admit their resolved
/// key from the fresh view, so a stale menu click is refused rather than sent while busy.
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

impl App {
    /// Records the sound-mode notice and stamps it from the shared [`TrayNoticeClock`], so the later of the mode
    /// and preset notice changes owns the panel's one notice slot.
    fn set_tray_mode_notice(&mut self, notice: TrayPanelNotice) {
        self.tray_mode_notice = notice;
        self.tray_mode_notice_sequence = self.tray_notice_clock.tick();
    }

    /// The common tray-panel view of the release window's current connection.
    ///
    /// It reads only the state the window already has and never opens a connection, a subscription or a poll. A
    /// snapshot of another target is not this target's state: after a target switch the view is `Connecting` with
    /// no data until the new target's own snapshot arrives, even when both devices share the model code. A lost link
    /// keeps the last confirmed snapshot as stale (`Disconnected`, all writes closed).
    pub(crate) fn tray_panel_view(&self) -> TrayPanelView {
        self.tray_panel_view_with_airplane_mode(self.config.settings.tray_items.airplane_mode)
    }

    /// Builds the view without applying the optional Airplane Mode tray policy, so an already admitted pending
    /// request can still be settled by its stamp and original key after the option hides its tile.
    fn tray_panel_view_with_airplane_mode(&self, airplane_mode_visible: bool) -> TrayPanelView {
        let stamp = TrayPanelStamp::new(self.tray_epoch, 0);
        let Some(target) = self
            .current
            .and_then(|mac| self.paired.iter().find(|paired| paired.mac_address == mac))
        else {
            return TrayPanelView {
                stamp,
                ..TrayPanelView::default()
            };
        };
        let (connection, snapshot) = match &self.connection {
            Connection::Connected(snapshot) if snapshot.mac_address == target.mac_address => {
                (TrayPanelConnection::Ready, Some(snapshot.as_ref()))
            }
            Connection::Recovering(snapshot, _) if snapshot.mac_address == target.mac_address => {
                (TrayPanelConnection::Recovering, Some(snapshot.as_ref()))
            }
            Connection::Lost(_) => (
                TrayPanelConnection::Disconnected,
                self.tray_last_confirmed
                    .as_ref()
                    .filter(|snapshot| snapshot.mac_address == target.mac_address),
            ),
            Connection::Off => (TrayPanelConnection::Disconnected, None),
            Connection::Failed(_) => (TrayPanelConnection::Failed, None),
            Connection::Connecting | Connection::Connected(_) | Connection::Recovering(_, _) => {
                (TrayPanelConnection::Connecting, None)
            }
        };
        let model = snapshot.map_or(target.model, |snapshot| snapshot.model);
        let mut view = TrayPanelView {
            device_name: crate::view::model_name(model),
            art: crate::view::model_art(model),
            connection,
            can_connect: connection == TrayPanelConnection::Disconnected,
            can_retry: connection == TrayPanelConnection::Failed,
            stamp,
            ..TrayPanelView::default()
        };
        if let Some(snapshot) = snapshot {
            let live = connection == TrayPanelConnection::Ready;
            view.batteries = super::tray_panel::batteries_from_snapshot(snapshot);
            let scale_preferred =
                self.config.settings.sound_mode_view == crate::config::SoundModeView::Scale;
            let (modes, mode_index) =
                super::tray_panel::modes_from_snapshot(snapshot, scale_preferred, live);
            view.modes = modes;
            view.mode_index = mode_index;
            view.presets = super::tray_panel::presets_from_snapshot(snapshot, live);
        }
        // Both producers stamp their notice changes from the one shared clock (`self.tray_notice_clock`): the
        // sound-mode notice and the preset progress. The later sequence owns the view's single notice slot. A
        // success or a new selection that clears a notice is an event too, so an older result of the other
        // family cannot come back after it was replaced.
        let progress = &self.tray_presets;
        view.pending_mode = self
            .tray_mode_pending
            .as_ref()
            .map(|pending| pending.key.clone());
        view.pending_preset = progress.pending().map(str::to_owned);
        view.preset_skipped = progress.skipped();
        view.preset_result = progress.result().cloned();
        let mode_sequence = self.tray_mode_notice_sequence;
        let preset_sequence = progress.sequence();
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
            if self.tray_mode_notice != TrayPanelNotice::None {
                view.notice = self.tray_mode_notice;
                view.notice_owner = Some(TrayPanelNoticeOwner::Mode);
                mode_owns_notice = true;
            }
        }
        super::tray_panel::apply_airplane_mode_visibility(&mut view, airplane_mode_visible);
        let retry_offered = self.tray_mode_retry.as_deref().is_some_and(|key| {
            view.modes
                .iter()
                .any(|mode| mode.enabled && mode.key == key)
        });
        // Ready offers Retry only for its own failed sound-mode selection whose notice is the one shown; a
        // preset result never offers it. A failed connection keeps its reconnect retry (`can_retry` above).
        view.can_retry |=
            view.connection == TrayPanelConnection::Ready && mode_owns_notice && retry_offered;
        view
    }

    /// Handles a mode choice admitted from the tray panel view.
    ///
    /// The request's stamp and action are checked against the current view again, so an action admitted for
    /// another target, attempt or connection generation is never sent. The stable key is resolved against the
    /// confirmed snapshot of the moment through the shared mode rules (`rows::mode_view`), never against an older
    /// list index, and the write goes through the same `ambientSoundMode` row edit the Sound modes page uses
    /// (`rows::values` → `Command::SetSettings`). The pending key stays apart from the confirmed mode until a
    /// fresh snapshot reports it; selecting the already confirmed mode sends nothing. Returns whether the request
    /// was accepted.
    pub(crate) fn tray_choose_mode(&mut self, request: TrayPanelRequest) -> bool {
        let TrayPanelAction::ChooseMode(key) = &request.action else {
            return false;
        };
        let view = self.tray_panel_view();
        if view.stamp != request.stamp {
            // An action of a previous target or connection generation: reject it without touching the current view.
            return false;
        }
        if self.tray_mode_pending.is_some() || view.busy() {
            // A selection is already waiting for its confirmation; a second click changes nothing. The pending
            // guard also covers a pending AirplaneMode tile hidden by the tray policy: its pending_mode keeps the
            // view busy, and no new request may overwrite the one whose confirmation is still due.
            return false;
        }
        // A new admitted selection supersedes the failed one; Retry repeats only the last failed tray selection.
        self.tray_mode_retry = None;
        if !view.accepts(&request.action) {
            // The same view no longer offers the action (the link closed or the mode became unavailable): refuse
            // before any frame and show that the device kept its previous value.
            self.set_tray_mode_notice(TrayPanelNotice::ModeRejected);
            return false;
        }
        let scale_preferred =
            self.config.settings.sound_mode_view == crate::config::SoundModeView::Scale;
        let (current, index) = {
            let Some(snapshot) = self.snapshot() else {
                return false;
            };
            (
                super::tray_panel::confirmed_mode_key(snapshot, scale_preferred),
                super::tray_panel::mode_option_index(snapshot, scale_preferred, key),
            )
        };
        if current.as_deref() == Some(key.as_str()) {
            // Selecting the mode the device already reports is a no-op: no frame, and the old error is resolved.
            self.set_tray_mode_notice(TrayPanelNotice::None);
            return true;
        }
        let Some(index) = index else {
            // The current confirmed list no longer offers this key: refuse before any frame.
            self.set_tray_mode_notice(TrayPanelNotice::ModeRejected);
            return false;
        };
        let Ok(index) = i32::try_from(index) else {
            return false;
        };
        let command = {
            let Some(snapshot) = self.snapshot() else {
                return false;
            };
            let Some(values) = rows::values(snapshot, "ambientSoundMode", Edit::Option(index))
            else {
                self.set_tray_mode_notice(TrayPanelNotice::ModeRejected);
                return false;
            };
            // The same row edit the Sound modes page performs: rows::values → Command::SetSettings(ambientSoundMode).
            Command::SetSettings(values)
        };
        self.set_tray_mode_notice(TrayPanelNotice::None);
        self.tray_mode_pending = Some(TrayPendingMode {
            key: key.clone(),
            request: request.clone(),
            command: command.clone(),
            command_id: 0,
        });
        let command_id = self.send(command);
        if command_id == 0 {
            // `send` refused the write before any frame (the link closed between admission and dispatch).
            self.tray_mode_pending = None;
            self.set_tray_mode_notice(TrayPanelNotice::ModeRejected);
            return false;
        }
        if let Some(pending) = self.tray_mode_pending.as_mut() {
            pending.command_id = command_id;
        }
        true
    }

    /// Confirms, keeps or overturns the pending tray mode selection against the snapshot just received.
    pub(super) fn tray_mode_settle(&mut self) {
        let scale_preferred =
            self.config.settings.sound_mode_view == crate::config::SoundModeView::Scale;
        let (current, options) = match self.snapshot() {
            Some(snapshot) => match rows::mode_view(snapshot, scale_preferred) {
                Some(view) => (
                    usize::try_from(view.index)
                        .ok()
                        .and_then(|index| view.options.get(index))
                        .map(|option| option.value.to_string()),
                    view.options
                        .iter()
                        .map(|option| option.value.to_string())
                        .collect::<Vec<_>>(),
                ),
                None => (None, Vec::new()),
            },
            None => (None, Vec::new()),
        };
        let changed = self.tray_mode_seen != current;
        self.tray_mode_seen = current.clone();
        if let Some(pending) = self.tray_mode_pending.take() {
            // The pending request is still the one the shown view admitted: a stamp change means it belonged to
            // another target or connection generation and its result cannot touch this view.
            // The pending request was admitted before this snapshot under the current target/attempt stamp and
            // original key. Do not apply the optional Airplane Mode tray policy to this confirmation check: a fresh
            // confirmed snapshot for a pending AirplaneMode stays a success even when its tile is now hidden.
            let view = self.tray_panel_view_with_airplane_mode(true);
            let same_generation = view.stamp == pending.request.stamp;
            // `still_admits` also checks that the action is offered, so it is true here only for the same
            // target/generation that still offers the requested enabled mode.
            let still_admitted = view.still_admits(&pending.request);
            let offered = options.iter().any(|key| key == &pending.key);
            if same_generation && still_admitted && current.as_deref() == Some(pending.key.as_str())
            {
                // A fresh confirmed snapshot reports the requested mode: the pending selection is now confirmed.
                self.set_tray_mode_notice(TrayPanelNotice::None);
                self.tray_mode_retry = None;
            } else if !same_generation {
                // The view that admitted the selection is no longer the current target or connection generation.
                // Its late snapshot cannot describe the new view: drop the old pending without touching the new
                // target's notice or retry.
            } else if !still_admitted || !offered {
                // The confirmed list no longer offers the requested key, so the selection cannot be confirmed. The
                // device may or may not have received the write: its current value is unknown.
                self.set_tray_mode_notice(TrayPanelNotice::ModeUnconfirmed);
                self.tray_mode_retry = Some(pending.key);
            } else {
                // A snapshot reporting another offered mode is not proof about this request: the controller runs
                // commands in order, so an earlier main-window write (Normal) can publish its confirmed snapshot
                // while the tray's Transparency write is still waiting. Its own snapshot or its own failure event
                // settles this pending selection.
                self.tray_mode_pending = Some(pending);
            }
        } else if self.tray_mode_notice != TrayPanelNotice::None && changed {
            // The confirmed mode changed elsewhere (for example the main window); an old failure notice no
            // longer describes the device state and is resolved.
            self.set_tray_mode_notice(TrayPanelNotice::None);
            self.tray_mode_retry = None;
        }
    }

    /// A link loss ends the pending selection: its confirmation was lost.
    pub(super) fn tray_mode_lost(&mut self) {
        if let Some(pending) = self.tray_mode_pending.take() {
            self.set_tray_mode_notice(TrayPanelNotice::ModeUnconfirmed);
            self.tray_mode_retry = Some(pending.key);
        }
    }

    /// The outcome event of the mode write the panel is waiting for reports that it was not applied. `notice` is
    /// [`TrayPanelNotice::ModeRejected`] when the device refused it before a frame and
    /// [`TrayPanelNotice::ModeUnconfirmed`] when it may have reached the device.
    pub(super) fn tray_mode_failed(&mut self, notice: TrayPanelNotice) {
        if let Some(pending) = self.tray_mode_pending.take() {
            debug_assert!(matches!(
                notice,
                TrayPanelNotice::ModeRejected | TrayPanelNotice::ModeUnconfirmed
            ));
            self.set_tray_mode_notice(notice);
            self.tray_mode_retry = Some(pending.key);
        }
    }

    /// Drops the tray mode state when the target or connection attempt changes.
    pub(super) fn tray_mode_reset(&mut self) {
        self.tray_mode_pending = None;
        self.set_tray_mode_notice(TrayPanelNotice::None);
        self.tray_mode_retry = None;
        self.tray_mode_seen = None;
    }

    /// Repeats the failed tray mode selection from the panel's notice as a fresh request of the current view.
    ///
    /// The key comes from the tray's own failed selection, not from the window's `failed_command`: another
    /// command's failure cannot make the panel retry a different command. The request is admitted again from the
    /// current view (a new stamp for the current target and connection generation), so Retry while a retry is
    /// pending, a stale view or an unavailable mode sends nothing. Returns whether a retry was started.
    pub(crate) fn tray_retry(&mut self) -> bool {
        let view = self.tray_panel_view();
        if view.connection != TrayPanelConnection::Ready || view.busy() || !view.can_retry {
            return false;
        }
        let Some(key) = self.tray_mode_retry.clone() else {
            return false;
        };
        let Some(request) = view.admit(TrayPanelAction::ChooseMode(key)) else {
            return false;
        };
        self.tray_choose_mode(request)
    }

    /// Applies the saved quick preset with the stable `key` from the tray panel through the release window's
    /// existing `Command::ActivatePreset` path. The key is admitted against the current view, so a removed or renamed
    /// preset, another target's stamp or a busy view sends no command. It is called at the moment of the click and
    /// resolves the key against the current record, so a preset replaced under the same name is read fresh. Returns
    /// whether the command was sent.
    pub(crate) fn tray_apply_preset(&mut self, key: &str) -> bool {
        let Some(request) = self
            .tray_panel_view()
            .admit(TrayPanelAction::ApplyPreset(key.to_owned()))
        else {
            return false;
        };
        self.tray_apply_preset_request(&request)
    }

    /// Applies the preset of a request admitted from an earlier view; a view that no longer offers that key on the
    /// same target/attempt stamp (or a view that is already busy) is refused before any command is sent.
    ///
    /// The request carries the target/attempt stamp and the stable key, not the preset's content: prefer
    /// [`Self::tray_apply_preset`] with the key at click time and do not cache a request across edits. A request
    /// obtained right before this call is admitted against the current record, including a replaced preset of the
    /// same name.
    pub(crate) fn tray_apply_preset_request(&mut self, request: &TrayPanelRequest) -> bool {
        let view = self.tray_panel_view();
        if !view.still_admits(request) || !view.accepts(&request.action) {
            return false;
        }
        let TrayPanelAction::ApplyPreset(key) = &request.action else {
            return false;
        };
        let Some(preset) = view
            .presets
            .iter()
            .find(|preset| preset.key == *key && preset.enabled)
        else {
            return false;
        };
        let name = preset.name.clone();
        self.send(Command::ActivatePreset(name));
        self.tray_presets.pending().is_some()
    }

    /// Shows or takes away the tray icon, as the settings say.
    pub(super) fn sync_tray(&mut self) {
        match (
            self.config.settings.tray && self.tray_host,
            self.tray.is_some(),
        ) {
            (true, false) => {
                self.tray = new_tray();
                self.tray_registered = !cfg!(target_os = "linux") && self.tray.is_some();
            }
            (false, true) => {
                self.tray = None;
                self.tray_registered = false;
            }
            _ => {}
        }
        // The icon may just have been created, removed, or reached a host that now registers it. Apply the current
        // settings and capabilities again, so a Linux icon registered after the last render gets the same menu as
        // one created on Windows instead of keeping stale flags.
        //
        // The Windows panel host is created before the event loop from the first hosted icon. Its layout has then
        // settled before the first click reads the panel's adaptive height; the same host is reused when the icon
        // is recreated and is only hidden when the tray is removed.
        if TrayPlatform::current() == TrayPlatform::Windows
            && self.tray.is_some()
            && self.tray_panel.is_none()
        {
            let _ = self.ensure_tray_panel();
        }
        self.render_tray();
    }

    /// The release window's notification-area state: its icon and the platform's last report.
    pub(super) fn tray_presence(&self) -> TrayPresence {
        TrayPresence {
            icon: self.tray.is_some(),
            host: self.tray_host,
            registered: self.tray_registered,
        }
    }

    /// Closing the window leaves the app in the notification area only while its icon is hosted and `closeToTray` is
    /// on; the rule itself lives in [`TrayPresence::keeps_app`].
    pub(super) fn closes_to_tray(&self) -> bool {
        self.tray_presence()
            .keeps_app(self.config.settings.close_to_tray)
    }

    /// Whether the panel may be shown: a hosted tray icon, or the headless test override.
    fn tray_panel_hosted(&self) -> bool {
        #[cfg(test)]
        if let Some(hosted) = self.tray_hosted_override {
            return hosted;
        }
        self.tray_presence().hosted()
    }

    /// Hides the tray panel if it is open. Used before an explicit Open or Quit.
    fn hide_tray_panel(&mut self) {
        if let Some(host) = &self.tray_panel
            && let Err(err) = host.hide()
        {
            tracing::warn!("could not hide the tray panel: {err}");
        }
    }

    /// Releases the panel window at Quit or when the app stops. Dropping the host also hides an open window (W2).
    fn release_tray_panel(&mut self) {
        if let Some(host) = self.tray_panel.take()
            && let Err(err) = host.hide()
        {
            tracing::warn!("could not hide the tray panel on release: {err}");
        }
    }

    /// The explicit Open item, the panel's Open button and a repeated launch: close the panel first, then show,
    /// restore and focus the main window. The close rule of #268 stays in [`Self::closes_to_tray`].
    pub(super) fn show_main_window(&mut self) {
        self.hide_tray_panel();
        self.open_window();
    }

    /// Creates the one tray panel host on first use. A second click reuses it; a failed creation falls back to the
    /// main window in the caller.
    fn ensure_tray_panel(&mut self) -> bool {
        if self.tray_panel.is_some() {
            return true;
        }
        match TrayPanelHost::new(
            Box::new(|action| with_app(|app| app.on_tray_panel_action(action))),
            Box::new(|| with_app(Self::show_main_window)),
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

    /// The native menu's Connect item: only a view that offers the connection action (or the failed-link retry the
    /// item has always reopened) reaches the existing reconnect path through the same admission as the panel.
    pub(super) fn tray_menu_connect(&mut self) {
        let view = self.tray_panel_view();
        let failed_retry =
            view.connection == TrayPanelConnection::Failed && view.can_retry && !view.busy();
        if (view.accepts(&TrayPanelAction::Connect) || failed_retry)
            && let Some(mac) = self.current
        {
            self.connect(mac, false);
        }
        self.render_tray();
    }

    /// The native menu's sound-mode item. The position is resolved through the keys the menu published last, then
    /// the stable key is admitted from a fresh view; a reordered or shortened list never redirects a stale click.
    pub(super) fn tray_menu_choose_mode(&mut self, index: i32) {
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let Some(key) = self.tray_menu_modes.borrow().get(index).cloned() else {
            return;
        };
        let view = self.tray_panel_view();
        if let Some(request) = view.admit(TrayPanelAction::ChooseMode(key)) {
            let _ = self.tray_choose_mode(request);
        }
        self.render_tray();
    }

    /// The native menu's quick-preset item: its saved name is resolved against the fresh view, then the preset is
    /// applied through W6's key-addressed admission at click time.
    pub(super) fn tray_menu_apply_preset(&mut self, name: &str) {
        let view = self.tray_panel_view();
        let Some(key) = view
            .presets
            .iter()
            .find(|preset| preset.enabled && preset.name == name)
            .map(|preset| preset.key.clone())
        else {
            return;
        };
        let _ = self.tray_apply_preset(&key);
        self.render_tray();
    }

    /// The native Linux menu's LDAC item. It stays hidden on Windows by the shared visibility rule; a stale click
    /// while disconnected or busy is refused before any setting write.
    pub(super) fn tray_menu_set_ldac(&mut self, on: bool) {
        let view = self.tray_panel_view();
        let has_ldac = self
            .snapshot()
            .is_some_and(|snapshot| snapshot.settings.contains_key(&SettingId::Ldac));
        if TrayPlatform::current().offers_ldac() && view.is_current() && !view.busy() && has_ldac {
            self.edit("ldac", Edit::Toggle(on));
        }
        self.render_tray();
    }

    /// A left click on the tray icon. On Windows it toggles the single panel at the cursor with its size read at
    /// click time; every other platform keeps the previous behaviour of opening the main window. A missing hosted
    /// tray or any panel error falls back to the main window, so the application is never unreachable.
    pub(super) fn toggle_tray_panel(&mut self) {
        if TrayPlatform::current() != TrayPlatform::Windows || !self.tray_panel_hosted() {
            self.open_window();
            return;
        }
        if !self.ensure_tray_panel() {
            self.open_window();
            return;
        }
        self.render_tray();
        let outcome = self.tray_panel.as_ref().map(|host| {
            let outcome = host.toggle_at_cursor();
            (outcome, host.take_fallback_needed())
        });
        match outcome {
            // A synchronous confirmed width clamp already hid the panel and recorded the fallback for this caller:
            // the app is still borrowed here, so it opens the main window directly instead of re-entering with_app.
            Some((_, true)) => self.show_main_window(),
            Some((
                Ok(TrayToggle::Shown(_) | TrayToggle::Hidden(_) | TrayToggle::IgnoredFocusRace),
                false,
            )) => {}
            Some((Err(err), false)) => {
                tracing::warn!("could not toggle the tray panel: {err}");
                self.open_window();
            }
            None => self.open_window(),
        }
    }

    /// Routes one action from the panel's own Slint unit through the existing W5/W6 paths.
    ///
    /// Mode keys and preset keys are admitted from a fresh view at the moment of the click; Retry repeats only the
    /// failed mode selection of a ready link or reconnects a failed one; Connect, Open and Quit stay in this app.
    pub(super) fn on_tray_panel_action(&mut self, action: TrayPanelAction) {
        match action {
            TrayPanelAction::Open => {
                self.show_main_window();
                return;
            }
            TrayPanelAction::Quit => {
                self.quit();
                return;
            }
            TrayPanelAction::Connect => {
                let view = self.tray_panel_view();
                if view.accepts(&TrayPanelAction::Connect)
                    && let Some(mac) = self.current
                {
                    self.connect(mac, false);
                }
            }
            TrayPanelAction::Retry => {
                let view = self.tray_panel_view();
                if view.can_retry {
                    match view.connection {
                        TrayPanelConnection::Ready => {
                            let _ = self.tray_retry();
                        }
                        TrayPanelConnection::Failed => {
                            if let Some(mac) = self.current {
                                self.connect(mac, false);
                            }
                        }
                        _ => {}
                    }
                }
            }
            TrayPanelAction::ChooseMode(key) => {
                let view = self.tray_panel_view();
                if let Some(request) = view.admit(TrayPanelAction::ChooseMode(key)) {
                    let _ = self.tray_choose_mode(request);
                }
            }
            TrayPanelAction::ApplyPreset(key) => {
                let _ = self.tray_apply_preset(&key);
            }
        }
        self.render_tray();
    }

    /// Publishes the current view, the visibility flags and the resolved appearance to the panel window.
    fn render_tray_panel(&self) {
        let Some(host) = &self.tray_panel else {
            return;
        };
        let hosted = self.tray_panel_hosted();
        let view = self.tray_panel_view();
        let ldac_reported = self
            .snapshot()
            .is_some_and(|snapshot| snapshot.settings.contains_key(&SettingId::Ldac));
        let capabilities = tray_menu_capabilities(&view, ldac_reported);
        let visibility = self.config.settings.tray_items.visibility(
            TrayPlatform::current(),
            hosted,
            capabilities,
        );
        if !hosted && let Err(err) = host.hide() {
            tracing::warn!("could not hide the tray panel without a hosted tray icon: {err}");
        }
        let presentation = self.presentation();
        host.render(&view, visibility, &presentation, &self.config.settings);
    }

    pub(super) fn open_window(&mut self) {
        let Some(window) = self.window() else { return };
        if let Err(err) = window.show() {
            tracing::warn!("could not show the window: {err}");
        }
        use slint::winit_030::WinitWindowAccessor;
        window.window().with_winit_window(|window| {
            window.set_minimized(false);
            window.focus_window();
        });
        self.render();
    }

    /// Ends the app: the tray icon and the window go, then the event loop, after which `stop` lets go of the device.
    pub(super) fn quit(&mut self) {
        self.tray = None;
        self.release_tray_panel();
        if let Some(window) = self.window() {
            let _ = window.hide();
        }
        if let Err(err) = slint::quit_event_loop() {
            tracing::warn!("could not end the event loop: {err}");
        }
    }

    /// The device's battery levels named in the window's language, such as "Left 97% · Right 76% · Case 60%".
    fn battery_line(&self) -> String {
        let (Some(window), Some(snapshot)) = (self.window(), self.snapshot()) else {
            return String::new();
        };
        let strings = window.global::<Strings>();
        let one_earbud = is_only_one_earbud_connected(&snapshot.settings);
        overview::batteries(snapshot, one_earbud)
            .iter()
            .map(|battery| {
                let name = match battery.label {
                    0 => strings.get_left_battery(),
                    1 => strings.get_right_battery(),
                    2 => strings.get_case_battery(),
                    _ => strings.get_device_battery(),
                };
                format!("{name} {}", native_battery_value(&battery.value))
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    pub(super) fn render_tray(&self) {
        self.render_tray_panel();
        let view = self.tray_panel_view();
        let menu_view = tray_menu_view(&view, self.config.settings.tray_items.airplane_mode);
        let settings = &self.config.settings;
        let connected = view.connection == TrayPanelConnection::Ready;
        let battery_line = self.battery_line();
        let ldac = self
            .snapshot()
            .and_then(|snapshot| snapshot.settings.get(&SettingId::Ldac));
        let ldac_on = matches!(ldac, Some(Setting::Toggle { value: true }));
        let mode_count = menu_view.modes.iter().filter(|mode| mode.enabled).count();
        let capabilities =
            release_tray_capabilities(connected, &battery_line, mode_count, ldac.is_some());
        let visibility = settings.tray_items.visibility(
            TrayPlatform::current(),
            self.tray_panel_hosted(),
            capabilities,
        );
        let mut labels: Vec<SharedString> = Vec::new();
        let mut keys: Vec<String> = Vec::new();
        let mut menu_index = -1;
        if visibility.modes {
            for (position, mode) in menu_view.modes.iter().enumerate() {
                if !mode.enabled {
                    continue;
                }
                if menu_view.mode_index == Some(position) {
                    menu_index = i32::try_from(labels.len()).unwrap_or(-1);
                }
                labels.push(mode.label.as_str().into());
                keys.push(mode.key.clone());
            }
        }
        *self.tray_menu_modes.borrow_mut() = keys;
        let Some(tray) = &self.tray else {
            return;
        };
        tray.set_has_device(!view.device_name.is_empty());
        tray.set_device_name(view.device_name.as_str().into());
        tray.set_connecting(matches!(
            view.connection,
            TrayPanelConnection::Connecting | TrayPanelConnection::Recovering
        ));
        tray.set_connected(connected);
        tray.set_battery(battery_line.as_str().into());
        tray.set_has_ldac(ldac.is_some());
        tray.set_ldac(ldac_on);
        tray.set_modes(ModelRc::new(VecModel::from(labels)));
        tray.set_mode_index(menu_index);
        tray.set_presets(ModelRc::new(VecModel::from(
            menu_view
                .presets
                .iter()
                .map(|preset| TrayPreset {
                    name: preset.name.as_str().into(),
                    applied: preset.state == TrayPresetState::AppliedLast,
                    enabled: preset.enabled,
                })
                .collect::<Vec<_>>(),
        )));
        tray.set_show_battery(visibility.battery);
        tray.set_show_modes(visibility.modes);
        tray.set_show_presets(visibility.presets);
        tray.set_show_ldac(visibility.ldac && !view.busy());
    }
}

/// Opens the window when another start of the app asks for it.
pub fn show_from_elsewhere() {
    with_app(App::show_main_window);
}

#[cfg(test)]
mod tests {
    use super::{
        TrayBinding, TrayPresence, TrayReport, TraySession, TrayStatus, native_battery_value,
        platform_presence, release_tray_capabilities, release_tray_presence, tray_report,
    };
    use crate::config::{TrayCapabilities, TrayItems, TrayPlatform, TrayVisibility};

    #[test]
    fn native_battery_values_omit_fluent_direction_markers() {
        assert_eq!("100%", native_battery_value("\u{2068}100\u{2069}%"));
        assert_eq!(
            "64%",
            native_battery_value("\u{2068}\u{2068}64\u{2069}\u{2069}%")
        );
        assert_eq!("٦٠٪", native_battery_value("\u{2068}٦٠\u{2069}٪"));
        assert_eq!("—", native_battery_value("—"));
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

    #[test]
    fn a_platform_icon_is_hosted_at_once_on_windows_and_waits_for_the_watcher_on_linux() {
        let with_icon = platform_presence(true);
        assert!(with_icon.icon);
        assert_eq!(
            with_icon.host,
            !cfg!(target_os = "linux"),
            "Windows always has a host; Linux asks the watcher"
        );
        assert_eq!(
            with_icon.registered,
            !cfg!(target_os = "linux"),
            "Linux registers the icon only when the watcher reports it"
        );
        assert_eq!(with_icon.keeps_app(true), !cfg!(target_os = "linux"));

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
    fn the_release_window_uses_the_same_close_rule() {
        let report = TrayStatus {
            host: true,
            registered: true,
        };
        let shown = release_tray_presence(true, report);
        assert_eq!(
            shown,
            TrayPresence {
                icon: true,
                host: true,
                registered: true,
            }
        );
        assert!(shown.keeps_app(true));
        assert!(!shown.keeps_app(false));

        // The release window reports a registration only when it has an icon.
        assert!(!release_tray_presence(false, report).registered);
        assert!(!release_tray_presence(false, report).keeps_app(true));
    }

    #[test]
    fn only_a_lost_registration_brings_the_release_window_back() {
        let previous = TrayPresence {
            icon: true,
            host: true,
            registered: true,
        };
        assert_eq!(tray_report(previous, previous), TrayReport::Unchanged);
        assert_eq!(
            tray_report(
                previous,
                TrayPresence {
                    registered: false,
                    ..previous
                }
            ),
            TrayReport::Changed { reopen: true },
            "a hidden window must come back when the shell drops the icon"
        );
        assert_eq!(
            tray_report(
                TrayPresence {
                    registered: false,
                    ..previous
                },
                previous
            ),
            TrayReport::Changed { reopen: false },
            "a newly registered icon does not move a window"
        );
        assert_eq!(
            tray_report(
                previous,
                TrayPresence {
                    host: false,
                    ..previous
                }
            ),
            TrayReport::Changed { reopen: false }
        );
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
        let all = release_tray_capabilities(true, "Left 97%", 3, true);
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

        assert_eq!(
            TrayCapabilities {
                battery: false,
                ..all
            },
            release_tray_capabilities(true, "", 3, true),
            "an empty battery line hides the battery section"
        );
        assert_eq!(
            TrayCapabilities {
                modes: false,
                ..all
            },
            release_tray_capabilities(true, "Left 97%", 0, true),
            "no selectable modes hide the sound-mode section"
        );
        assert_eq!(
            TrayCapabilities { ldac: false, ..all },
            release_tray_capabilities(true, "Left 97%", 3, false),
            "a model that does not report LDAC hides the LDAC item"
        );
        assert_eq!(
            TrayCapabilities::default(),
            release_tray_capabilities(false, "Left 97%", 3, true),
            "a non-connected session has no optional section"
        );
        assert_eq!(
            TrayVisibility::default(),
            items.visibility(
                TrayPlatform::Linux,
                true,
                release_tray_capabilities(false, "Left 97%", 3, true)
            )
        );
    }

    #[test]
    fn the_menu_keeps_the_published_session() {
        let mut tray = TrayBinding::presence(false, false, true);
        let session = TraySession::from_connection("A3954", true, false);
        tray.show_session(session.clone());
        assert_eq!(tray.session(), &session);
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
            "a created icon is hosted and no report follows"
        );
    }
}
