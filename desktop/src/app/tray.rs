//! The notification area: the release window's tray menu, and the lifecycle binding that decides whether closing a
//! window leaves the app there. The pilot uses the same binding, so its session survives a close, a restore from the
//! tray brings the window back to the last confirmed snapshot, and an explicit quit ends the app. The platform's
//! answer about the icon — whether a shell hosts it at all — lives here rather than in either window.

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

/// What the platform says about the app's icon in the notification area.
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

/// What the icon's own menu asks the app to do.
pub struct TrayHandlers {
    /// Opens the window, for the icon's click and its Open item.
    pub open: Box<dyn Fn()>,
    /// Ends the app, for the icon's Quit item.
    pub quit: Box<dyn Fn()>,
}

/// The notification area as the windows that live in it see it: the icon, what the shell says about it and the
/// settings that decide what closing the window means.
///
/// The window only asks [`Self::can_hide`] and passes the platform's reports along; the rules stay here. Windows
/// takes the icon when it is created, while Linux has no guaranteed host: its StatusNotifier watcher says whether
/// one registered the item, and a lost host is reported so the window comes back instead of being left unreachable.
pub struct TrayBinding {
    /// The icon, while the settings show it. Dropping it takes the icon away.
    icon: Option<Tray>,
    /// Whether a notification-area host is there at all.
    host: bool,
    /// Whether that host shows this app's icon.
    registered: bool,
    /// Whether the user chose to keep the app in the notification area instead of quitting on close.
    close_to_tray: bool,
}

impl TrayBinding {
    /// The platform's tray. The icon is created when the settings show it; Linux learns from the watcher whether a
    /// host registered it, so a close before that report ends the app instead of hiding an unreachable window.
    pub fn platform(settings: &Settings, handlers: TrayHandlers) -> Self {
        let icon = if settings.tray {
            match Tray::new() {
                Ok(icon) => {
                    icon.on_open(handlers.open);
                    icon.on_quit(handlers.quit);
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
        let host = !cfg!(target_os = "linux");
        Self {
            registered: icon.is_some() && host,
            icon,
            host,
            close_to_tray: settings.close_to_tray,
        }
    }

    /// A binding without a platform icon and with the given presence. Tests drive close, restore and quit with it,
    /// so the lifecycle runs without a notification area or a display.
    #[cfg(test)]
    pub fn presence(host: bool, registered: bool, close_to_tray: bool) -> Self {
        Self {
            icon: None,
            host,
            registered,
            close_to_tray,
        }
    }

    /// Whether the shell currently shows the icon, so the app can be left there.
    pub fn hosted(&self) -> bool {
        self.host && self.registered
    }

    /// Whether closing the window keeps the app and its session in the notification area instead of ending them.
    pub fn can_hide(&self) -> bool {
        self.hosted() && self.close_to_tray
    }

    /// Applies what the platform reports about the icon and says whether the shell stopped hosting it. A hidden
    /// window then has nowhere to come back from, so it is shown again.
    pub fn apply(&mut self, status: TrayStatus) -> bool {
        let was_hosted = self.hosted();
        self.host = status.host;
        self.registered = status.registered;
        was_hosted && !self.hosted()
    }

    /// Takes the icon away when the app ends.
    pub fn remove(&mut self) {
        self.icon = None;
        self.registered = false;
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

impl App {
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

    /// Closing the window leaves the app in the notification area only while its icon is there.
    pub(super) fn closes_to_tray(&self) -> bool {
        self.tray.is_some() && self.tray_registered && self.config.settings.close_to_tray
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
    use super::{TrayBinding, TrayStatus, native_battery_value};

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
}
