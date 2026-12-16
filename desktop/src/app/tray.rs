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

use slint::{ComponentHandle, ModelRc, VecModel};

use super::{App, Connection, with_app};
use crate::{
    Strings, Tray, TrayPreset,
    config::Settings,
    controller::Command,
    model::battery::is_only_one_earbud_connected,
    overview,
    rows::{self, Edit},
};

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
    tray.on_open(|| with_app(App::open_window));
    tray.on_quit(|| with_app(App::quit));
    tray.on_connect(|| {
        with_app(|app| {
            if let Some(mac) = app.current {
                app.connect(mac, false);
            }
        });
    });
    tray.on_choose_mode(|index| with_app(|app| app.edit("ambientSoundMode", Edit::Option(index))));
    tray.on_apply_preset(|name| {
        with_app(|app| app.send(Command::ActivatePreset(name.to_string())));
    });
    tray.on_set_ldac(|on| with_app(|app| app.edit("ldac", Edit::Toggle(on))));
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
pub struct TrayHandlers {
    /// Opens the window, for the icon's click and its Open item.
    pub open: Box<dyn Fn()>,
    /// Ends the app, for the icon's Quit item.
    pub quit: Box<dyn Fn()>,
    /// Connects the session again, for the menu's Connect item while the session is not connected.
    pub connect: Option<Box<dyn Fn()>>,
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
                    icon.on_quit(handlers.quit);
                    if let Some(connect) = handlers.connect {
                        icon.on_connect(connect);
                    }
                    icon.set_show_battery(false);
                    icon.set_show_modes(false);
                    icon.set_show_presets(false);
                    icon.set_show_ldac(false);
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
        Self {
            presence: platform_presence(icon.is_some()),
            icon,
            close_to_tray: settings.close_to_tray,
            session: TraySession::default(),
        }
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

impl App {
    /// The common tray-panel view of the release window's current connection.
    ///
    /// It reads only the state the window already has and never opens a connection, a subscription or a poll. A
    /// snapshot of another target is not this target's state: after a target switch the view is `Connecting` with
    /// no data until the new target's own snapshot arrives, even when both devices share the model code. A lost link
    /// keeps the last confirmed snapshot as stale (`Disconnected`, all writes closed).
    // W7 calls this when it renders the tray panel; this ticket only defines and tests the adapter.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn tray_panel_view(&self) -> TrayPanelView {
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
        let progress = &self.tray_presets;
        view.pending_preset = progress.pending().map(str::to_owned);
        view.preset_skipped = progress.skipped();
        // W6 alone owns the notice in this branch. After W5 is merged, both producers must stamp their notices from
        // one shared counter and let the later candidate own `notice`/`notice_owner`/`notice_sequence`; W7 renders
        // `preset_result` only through `preset_notice()`.
        view.notice_sequence = progress.sequence();
        if let Some(result) = progress.result() {
            view.notice = result.notice;
            view.notice_owner = Some(TrayPanelNoticeOwner::Preset);
            view.preset_result = Some(result.clone());
        }
        view
    }

    /// Applies the saved quick preset with the stable `key` from the tray panel through the release window's
    /// existing `Command::ActivatePreset` path. The key is admitted against the current view, so a removed or renamed
    /// preset, another target's stamp or a busy view sends no command. W7 calls this at the moment of the click: it
    /// resolves the key against the current record, so a preset replaced under the same name is read fresh. Returns
    /// whether the command was sent.
    // W7 routes the panel's apply-preset callback here.
    #[cfg_attr(not(test), allow(dead_code))]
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
    // W7 routes the panel's apply-preset callback here.
    #[cfg_attr(not(test), allow(dead_code))]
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
        let Some(tray) = &self.tray else { return };
        let settings = &self.config.settings;
        let current = self
            .current
            .and_then(|mac| self.paired.iter().find(|p| p.mac_address == mac));
        tray.set_has_device(current.is_some());
        tray.set_device_name(
            current
                .map(|p| crate::view::model_name(p.model))
                .unwrap_or_default()
                .into(),
        );
        tray.set_connecting(matches!(
            self.connection,
            Connection::Connecting | Connection::Recovering(_, _)
        ));
        tray.set_show_battery(settings.tray_items.battery);
        tray.set_show_modes(settings.tray_items.modes);
        tray.set_show_presets(settings.tray_items.presets);
        tray.set_show_ldac(settings.tray_items.ldac);

        let Some(snapshot) = self.snapshot() else {
            tray.set_connected(false);
            return;
        };
        tray.set_connected(matches!(self.connection, Connection::Connected(_)));
        tray.set_battery(self.battery_line().into());
        let scale_preferred = settings.sound_mode_view == crate::config::SoundModeView::Scale;
        match rows::mode_view(snapshot, scale_preferred) {
            Some(mode) => {
                tray.set_mode_index(mode.index);
                tray.set_modes(ModelRc::new(VecModel::from(
                    mode.options
                        .into_iter()
                        .map(|option| option.label)
                        .collect::<Vec<_>>(),
                )));
            }
            None => tray.set_modes(ModelRc::default()),
        }
        let (on, off) = self.on_off();
        let last_preset = snapshot.last_applied_preset.as_deref();
        let presets = overview::presets(
            snapshot,
            last_preset,
            crate::presets::OnOff { on: &on, off: &off },
        );
        tray.set_presets(ModelRc::new(VecModel::from(
            presets
                .into_iter()
                .map(|preset| TrayPreset {
                    name: preset.name,
                    applied: preset.status == 2,
                    enabled: preset.enabled_count > 0,
                })
                .collect::<Vec<_>>(),
        )));
        let ldac = snapshot
            .settings
            .get(&openscq30_lib::settings::SettingId::Ldac);
        tray.set_has_ldac(ldac.is_some());
        tray.set_ldac(matches!(
            ldac,
            Some(openscq30_lib::settings::Setting::Toggle { value: true })
        ));
    }
}

/// Opens the window when another start of the app asks for it.
pub fn show_from_elsewhere() {
    with_app(App::open_window);
}

#[cfg(test)]
mod tests {
    use super::{
        TrayBinding, TrayPresence, TrayReport, TraySession, TrayStatus, native_battery_value,
        platform_presence, release_tray_presence, tray_report,
    };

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
            !tray.apply(TrayStatus::default()),
            "an already lost host is not reported twice"
        );

        // The host comes back and registers the icon; losing it again is a new report.
        assert!(!tray.apply(TrayStatus {
            host: true,
            registered: true,
        }));
        assert!(tray.apply(TrayStatus {
            host: true,
            registered: false,
        }));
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
