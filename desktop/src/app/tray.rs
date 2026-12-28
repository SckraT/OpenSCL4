//! Tray binding for the main window. The platform host determines whether
//! closing can hide the window while its session stays connected.
pub use super::tray_panel::*;
use crate::{
    Tray, TrayPreset,
    config::{Settings, TrayCapabilities, TrayVisibility},
};
use slint::{ModelRc, SharedString, VecModel};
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
/// What the shared tray-panel view can offer the panel and the pilot's native menu.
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{TrayItems, TrayPlatform};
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
