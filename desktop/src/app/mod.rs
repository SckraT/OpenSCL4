//! The window's state and what happens when the user or the device does something. Runs on the UI thread; the
//! controller's events are brought here with `slint::invoke_from_event_loop`.

use std::{
    cell::RefCell,
    path::Path,
    str::FromStr,
    time::{Duration, Instant},
};

use macaddr::MacAddr6;
use openscq30_lib::{
    DeviceModel,
    client::{
        availability::{SettingAvailability, setting_availability},
        controls::ControlSide as LibControlSide,
    },
    connection::{ConnectionDescriptor, RECOVERY_WINDOW, SessionFailureReason},
    device::{SettingWriteOutcome, WriteOutcome},
    settings::SettingId,
    storage::PairedDevice,
};
use slint::{ComponentHandle, ModelRc, VecModel};

mod equalizer;
mod presets;
mod settings;
pub mod tray;
pub mod tray_panel;
pub mod tray_panel_host;

pub use tray::show_from_elsewhere;

use crate::{
    Actions, AppState, AppWindow, Connection as ConnectionView, ControlSide, FailureKind, Page,
    PairedOption, ToastKind,
    config::{AppTheme, Config, SoundModeView},
    controller::{Command, Controller, DeviceSnapshot, Event, Failure},
    model::overview::{OverviewLayout, OverviewPreset},
    model::{
        battery::is_only_one_earbud_connected,
        device_art::{EarbudsColor, art_color},
        devices::featured_device,
        languages,
        legacy::LegacyEqualizerProfile,
        sound_mode::sound_mode_scale_settings,
    },
    overview,
    presentation::Presentation,
    rows::{self, Edit},
    system_settings, view, window_chrome,
};

enum Connection {
    Off,
    Connecting,
    Connected(Box<DeviceSnapshot>),
    Recovering(Box<DeviceSnapshot>, SessionFailureReason),
    Lost(SessionFailureReason),
    Failed(Failure),
}

/// How long a write cut off by a reconnect waits before its error is shown.
///
/// This is the shared session's recovery budget (`openscq30_lib::connection::RECOVERY_WINDOW`), which
/// is also the window Android waits out before it reports the device lost: 30 s. An LDAC switch alone
/// takes about 10 s, so reporting the write sooner would call a change failed while the session is
/// still reconnecting.
const RECONNECT_WAIT: Duration = RECOVERY_WINDOW;

/// A write the device cut off by reconnecting. It is not final: the session retries for
/// [`RECONNECT_WAIT`], and the refreshed snapshot shows what the device actually has.
#[derive(Debug)]
struct PendingWrite {
    command: Command,
    deadline: Instant,
}

impl PendingWrite {
    fn is_due(&self, now: Instant) -> bool {
        now >= self.deadline
    }
}

/// What a write the device did not apply means for the error banner.
#[derive(Debug)]
enum WriteFailure {
    /// The device answered, so the error is final.
    Now(Command),
    /// The link dropped mid-write; the error waits for the reconnect window.
    AfterReconnect(PendingWrite),
    /// Nothing to report.
    Nothing,
}

fn write_failure(command: Command, outcomes: &[SettingWriteOutcome], now: Instant) -> WriteFailure {
    let mut disconnected = false;
    let mut final_failure = false;
    for outcome in outcomes {
        match outcome.outcome {
            WriteOutcome::Applied { .. } => {}
            WriteOutcome::Disconnected => disconnected = true,
            _ => final_failure = true,
        }
    }
    if final_failure {
        WriteFailure::Now(command)
    } else if disconnected {
        WriteFailure::AfterReconnect(PendingWrite {
            command,
            deadline: now + RECONNECT_WAIT,
        })
    } else {
        WriteFailure::Nothing
    }
}

/// Whether the window's failed command is the ambient-mode write of the tray's failed `key` selection.
fn failed_command_is_tray_mode(command: Option<&Command>, key: &str) -> bool {
    match command {
        Some(Command::SetSettings(values)) => values.iter().any(|(setting, value)| {
            *setting == SettingId::AmbientSoundMode
                && matches!(
                    value,
                    openscq30_lib::settings::Value::String(selected) if selected.as_ref() == key
                )
        }),
        _ => false,
    }
}

/// The safe log form of a setting write's outcomes: the stable setting id and the outcome kind only.
///
/// The derived `Debug` of `SettingWriteOutcome` prints `observed`/requested `Value`s, which can contain device
/// multi-select strings such as Bluetooth addresses or source names. Logs must not carry those (nor any other
/// setting value), so only the setting and a fixed kind word are named here; `observed`, `reason` and values are
/// never formatted.
fn outcome_summary(outcomes: &[SettingWriteOutcome]) -> String {
    outcomes
        .iter()
        .map(|outcome| {
            let kind = match &outcome.outcome {
                WriteOutcome::Applied { .. } => "applied",
                WriteOutcome::UnsupportedInState { .. } => "unsupported",
                WriteOutcome::Rejected { .. } => "rejected",
                WriteOutcome::TimedOut => "timed_out",
                WriteOutcome::Disconnected => "disconnected",
            };
            format!("{}={kind}", outcome.setting_id)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The log line of a setting write the device did not confirm.
///
/// The command is represented only by its stable subject key (`Command::SetSettings` must not be printed with
/// `Debug`, because it carries the requested setting values), and the outcomes only through [`outcome_summary`].
fn settings_not_applied_log(command: &Command, outcomes: &[SettingWriteOutcome]) -> String {
    format!(
        "{} was not confirmed by the device: {} outcome(s): {}",
        command_subject(command),
        outcomes.len(),
        outcome_summary(outcomes)
    )
}

/// The log line of a preset the device did not confirm in full: the saved name, the outcome count and each stable
/// setting id with its outcome kind. Observed setting values are deliberately left out (see [`outcome_summary`]).
fn preset_incomplete_log(name: &str, outcomes: &[SettingWriteOutcome]) -> String {
    format!(
        "{name:?} was not confirmed by the device: {} outcome(s): {}",
        outcomes.len(),
        outcome_summary(outcomes)
    )
}

#[derive(Default)]
struct AddFlow {
    model: Option<DeviceModel>,
    demo: bool,
    loading: bool,
    found: Vec<ConnectionDescriptor>,
    bluetooth_off: bool,
    error: Option<Failure>,
    /// Pair the first device found, for OPENSCQ30_DEMO.
    auto_pair: bool,
}

pub struct App {
    window: slint::Weak<AppWindow>,
    controller: Controller,
    config: Config,
    paired: Vec<PairedDevice>,
    /// The device the window is about: connected, connecting, or the one to connect.
    current: Option<MacAddr6>,
    connection: Connection,
    /// Open the device's overview once it connects.
    open_on_connect: bool,
    failed_command: Option<Command>,
    /// Whether the shown failed command may have reached the device without being confirmed, so the banner must not
    /// claim the device kept its previous value.
    failed_unconfirmed: bool,
    /// A write cut off by a reconnect; its error is shown only once its window has passed.
    pending_write: Option<PendingWrite>,
    add: AddFlow,
    dark: bool,
    /// Whether Linux prefers dark, once the desktop portal has said; Windows is asked each time.
    system_dark: Option<bool>,
    title_bar: window_chrome::TitleBar,
    legacy: Vec<(String, LegacyEqualizerProfile)>,
    started: bool,
    /// "ru" or "en", for numbers the window shows.
    language: &'static str,
    equalizer: equalizer::EqualizerState,
    /// The preset whose settings are being chosen.
    editing_preset: Option<String>,
    /// The icon in the notification area, while the settings have it.
    tray: Option<crate::Tray>,
    /// The separate tray panel window, created once from the first hosted Windows tray icon (before the first click,
    /// so its layout is settled). It stays alive across icon recreation and is only hidden when the tray goes away;
    /// tests inject a headless host.
    tray_panel: Option<tray_panel_host::TrayPanelHost>,
    /// The stable mode keys the native menu last offered, in menu order. A menu click resolves its index through
    /// this snapshot, then admits the resolved key from a fresh view; a reordered list never redirects a stale click.
    tray_menu_modes: RefCell<Vec<String>>,
    /// Lets a headless test exercise the panel's visibility gate without a platform tray icon.
    #[cfg(test)]
    tray_hosted_override: Option<bool>,
    tray_host: bool,
    tray_registered: bool,
    /// The last confirmed snapshot of the current target, kept only for a stale tray view after link loss.
    tray_last_confirmed: Option<DeviceSnapshot>,
    /// Changes whenever the target or connection phase changes; stamps the tray panel view for action admission.
    tray_epoch: u64,
    /// The sound mode the tray panel selected, while the device has not confirmed it yet. The request keeps the
    /// view stamp that admitted the click, and the key is the stable panel key, not a list index.
    tray_mode_pending: Option<TrayPendingMode>,
    /// The result the tray panel shows for the last mode selection; waiting is not a failure.
    tray_mode_notice: tray::TrayPanelNotice,
    /// The sequence of the last sound-mode notice change from the shared [`tray::TrayNoticeClock`].
    tray_mode_notice_sequence: u64,
    /// The stable key of the last failed tray mode selection the panel's Retry may repeat.
    tray_mode_retry: Option<String>,
    /// The confirmed mode key the last settled snapshot showed, so a mode changed from the main window clears an
    /// older failure notice.
    tray_mode_seen: Option<String>,
    /// The tray panel's quick-preset progress: the preset waiting to confirm and its last typed failure or partial
    /// stop. It follows the release window's existing `Command::ActivatePreset` path.
    tray_presets: tray::TrayPresetProgress,
    /// The one monotonic clock that stamps both producers' notice changes: the sound-mode notice and the preset
    /// progress. The later sequence owns [`tray::TrayPanelView::notice`].
    tray_notice_clock: tray::TrayNoticeClock,
    /// The commands the window sent, for the headless tests that assert a selection produced no command.
    #[cfg(test)]
    sent_commands: Vec<Command>,
    /// The controller's submission IDs for the commands the window sent, parallel to `sent_commands`.
    #[cfg(test)]
    sent_command_ids: Vec<u64>,
}

/// One mode selection made from the tray panel that waits for its confirmed snapshot.
#[derive(Clone, Debug)]
struct TrayPendingMode {
    /// The stable key the panel offered.
    key: String,
    /// The admitted action and its view stamp; a result of another target or connection generation is stale.
    request: tray::TrayPanelRequest,
    /// The exact legacy command the selection sent. Only this command's failure may end the pending selection; the
    /// controller runs commands in order, so an earlier command's snapshot or failure is not its result.
    command: Command,
    /// The controller's submission ID for that command. Two surfaces can queue value-identical `SetSettings`
    /// commands; only the result carrying this submission's ID settles this pending selection.
    command_id: u64,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` with the app, unless the app is already busy (a callback while it updates the window) or gone.
fn with_app(f: impl FnOnce(&mut App)) {
    APP.with(|app| match app.try_borrow_mut() {
        Ok(mut app) => {
            if let Some(app) = app.as_mut() {
                f(app);
            }
        }
        Err(_) => tracing::warn!("ignored a nested call into the app"),
    });
}

pub fn start(window: &AppWindow, config_dir: &Path) -> anyhow::Result<()> {
    start_with_dispatch(window, config_dir, |event| {
        if slint::invoke_from_event_loop(move || with_app(|app| app.on_event(event))).is_err() {
            tracing::debug!("the window is gone");
        }
    })
}

fn start_with_dispatch(
    window: &AppWindow,
    config_dir: &Path,
    dispatch: impl Fn(Event) + Send + Sync + 'static,
) -> anyhow::Result<()> {
    let config = Config::load(config_dir.join("openscl4-config.toml"));
    let weak = window.as_weak();
    let controller = Controller::start(
        config_dir.join("database.sqlite"),
        config_dir.to_path_buf(),
        dispatch,
    )?;
    let tray_notice_clock = tray::TrayNoticeClock::default();
    let app = App {
        window: weak,
        controller,
        config,
        paired: Vec::new(),
        current: None,
        connection: Connection::Off,
        open_on_connect: false,
        failed_command: None,
        failed_unconfirmed: false,
        pending_write: None,
        add: AddFlow::default(),
        dark: false,
        system_dark: None,
        title_bar: window_chrome::TitleBar::default(),
        legacy: Vec::new(),
        started: false,
        language: "en",
        equalizer: equalizer::EqualizerState::default(),
        editing_preset: None,
        tray: None,
        tray_panel: None,
        tray_menu_modes: RefCell::new(Vec::new()),
        #[cfg(test)]
        tray_hosted_override: None,
        tray_host: !cfg!(target_os = "linux"),
        tray_registered: false,
        tray_last_confirmed: None,
        tray_epoch: 0,
        tray_mode_pending: None,
        tray_mode_notice: tray::TrayPanelNotice::None,
        tray_mode_notice_sequence: 0,
        tray_mode_retry: None,
        tray_mode_seen: None,
        tray_presets: tray::TrayPresetProgress::with_clock(tray_notice_clock.clone()),
        tray_notice_clock,
        #[cfg(test)]
        sent_commands: Vec::new(),
        #[cfg(test)]
        sent_command_ids: Vec::new(),
    };
    APP.with(|cell| *cell.borrow_mut() = Some(app));
    install_actions(window);
    with_app(|app| {
        app.apply_language();
        app.apply_theme();
        app.sync_tray();
        app.render();
    });
    // closing the window leaves the app in the notification area, unless the settings say to quit
    window.window().on_close_requested(|| {
        with_app(|app| {
            if !app.closes_to_tray() {
                app.quit();
            }
        });
        slint::CloseRequestResponse::HideWindow
    });
    Ok(())
}

/// Keeps the app's theme on the title bar; on Linux `window_chrome` calls it after each round of events. Skipped
/// quietly while the app is busy.
pub fn keep_title_bar() {
    APP.with(|cell| {
        if let Ok(mut slot) = cell.try_borrow_mut()
            && let Some(app) = slot.as_mut()
            && let Some(window) = app.window()
        {
            app.title_bar.keep(window.window());
        }
    });
}

/// Lets go of the device and stops the controller, once the event loop has ended.
pub fn stop() {
    let app = APP.with(|cell| cell.borrow_mut().take());
    if let Some(app) = app {
        app.controller.shutdown();
    }
}

/// Called once the window is shown, when Windows can be told about the title bar.
pub fn shown() {
    // winit makes its window once the event loop runs; only then can it be told the title bar's theme and be
    // listened to
    let _ = slint::invoke_from_event_loop(|| {
        with_app(|app| {
            app.apply_theme();
            // "As in Windows" follows Windows when it changes; winit doesn't report Linux changes, the portal does
            if let Some(window) = app.window() {
                use slint::winit_030::{
                    EventResult, WinitWindowAccessor, winit::event::WindowEvent,
                };
                window.window().on_winit_window_event(|_, event| {
                    if matches!(event, WindowEvent::ThemeChanged(_)) {
                        with_app(|app| {
                            if app.config.settings.theme == AppTheme::System {
                                app.apply_theme();
                                app.render();
                            }
                        });
                    }
                    EventResult::Propagate
                });
            }
        });
    });
}

fn install_actions(window: &AppWindow) {
    equalizer::install_actions(window);
    presets::install_actions(window);
    settings::install_actions(window);
    let actions = window.global::<Actions>();
    actions.on_navigate(|page| with_app(|app| app.navigate(page)));
    actions.on_connect(|mac| {
        with_app(|app| {
            if let Ok(mac) = MacAddr6::from_str(&mac) {
                app.connect(mac, true);
            }
        });
    });
    actions.on_cancel_connect(|| {
        with_app(|app| {
            let _ = app.controller.send(Command::CancelConnect);
        });
    });
    actions.on_disconnect(|| {
        with_app(|app| {
            let _ = app.controller.send(Command::Disconnect);
        });
    });
    actions.on_forget(|mac| {
        with_app(|app| {
            if let Ok(mac) = MacAddr6::from_str(&mac) {
                app.controller.send(Command::Unpair(mac));
            }
        });
    });
    actions.on_open_add_device(|| with_app(App::open_add_device));
    actions.on_filter_models(|query, kind| with_app(|app| app.filter_models(&query, kind)));
    actions.on_choose_model(|code| with_app(|app| app.choose_model(&code)));
    actions.on_set_demo(|demo| with_app(|app| app.set_demo(demo)));
    actions.on_refresh_paired(|| with_app(App::list_devices));
    actions.on_pair(|mac, _name| with_app(|app| app.pair(&mac)));
    actions.on_retry(|| with_app(App::retry));
    actions.on_dismiss_error(|| {
        with_app(|app| {
            app.failed_command = None;
            app.failed_unconfirmed = false;
            app.pending_write = None;
            app.render();
        });
    });
    actions.on_set_toggle(|id, on| with_app(|app| app.edit(&id, Edit::Toggle(on))));
    actions.on_set_option(|id, index| with_app(|app| app.edit(&id, Edit::Option(index))));
    actions.on_set_number(|id, value| {
        with_app(|app| {
            let edit = if id == "hue" {
                Edit::Hue(value)
            } else {
                Edit::Number(value)
            };
            app.edit(&id, edit);
        });
    });
    actions.on_press(|id| with_app(|app| app.edit(&id, Edit::Press)));
    actions.on_remove_item(|id, index| with_app(|app| app.edit(&id, Edit::Remove(index))));
    actions.on_set_scale(|position| {
        with_app(|app| {
            let _ = app.send(Command::SetSettings(sound_mode_scale_settings(position)));
        });
    });
    actions.on_set_side(|side| {
        with_app(|app| {
            if let Some(window) = app.window() {
                window.global::<AppState>().set_controls_side(side);
            }
            app.render();
        });
    });
    actions.on_copy(|text| with_app(|app| app.copy(&text)));
    actions.on_choose_toggle(|id, on| with_app(|app| app.choose_toggle(&id, on)));
    actions.on_edit_layout(|| {
        with_app(|app| {
            if let Some(window) = app.window() {
                window.global::<AppState>().set_editing_layout(true);
                app.render();
            }
        });
    });
    actions.on_layout_visible(|index, visible| {
        with_app(|app| {
            app.change_layout(|layout, blocks| {
                let block = blocks.get(usize::try_from(index).ok()?)?;
                Some(layout.with_visibility(*block, visible))
            });
        });
    });
    actions.on_layout_move(|index, delta| {
        with_app(|app| {
            app.change_layout(|layout, blocks| {
                // the dialog lists only the blocks the device has; move past the hidden ones too
                let from = usize::try_from(index).ok()?;
                let to = from.checked_add_signed(isize::try_from(delta).ok()?)?;
                layout.moved_listed(blocks, from, to)
            });
        });
    });
    actions.on_layout_use(|preset| {
        with_app(|app| {
            app.change_layout(|_, _| {
                Some(OverviewLayout::of(
                    *OverviewPreset::ALL.get(usize::try_from(preset).ok()?)?,
                ))
            });
        });
    });
    actions.on_apply_preset(|name| {
        with_app(|app| {
            let _ = app.send(Command::ActivatePreset(name.to_string()));
        });
    });
    actions.on_open_uri(|uri| {
        if let Err(err) = open::that_detached(uri.as_str()) {
            tracing::warn!("could not open {uri}: {err}");
        }
    });
    actions.on_open_system_settings(|page| {
        if let Err(err) = system_settings::open(page) {
            tracing::warn!("could not open the system's {page:?} settings: {err}");
        }
    });
}

impl App {
    fn window(&self) -> Option<AppWindow> {
        self.window.upgrade()
    }

    fn art_color(&self) -> EarbudsColor {
        art_color(self.dark, self.config.settings.earbuds_color)
    }

    fn on_event(&mut self, event: Event) {
        match event {
            Event::TrayStatus(status) => {
                let current = tray::release_tray_presence(self.tray.is_some(), status);
                match tray::tray_report(self.tray_presence(), current) {
                    tray::TrayReport::Unchanged => {}
                    tray::TrayReport::Changed { reopen } => {
                        if reopen {
                            self.show_main_window();
                        }
                        self.tray_host = current.host;
                        self.tray_registered = current.registered;
                        self.sync_tray();
                    }
                }
            }
            #[cfg(target_os = "linux")]
            Event::SystemDark(dark) => {
                self.system_dark = Some(dark);
                // Slint gives the title bar the desktop's theme on every report, the same one too, sooner or later than
                // this. Wayland gets the app's back from keep_title_bar; X11 can't say the window's theme, so it is set
                // now and again once Slint is done.
                self.apply_theme();
                slint::Timer::single_shot(Duration::from_millis(500), || {
                    with_app(Self::apply_theme);
                });
            }
            Event::PairedDevices(paired) => {
                let previous = self.current;
                self.paired = paired;
                if !self
                    .current
                    .is_some_and(|mac| self.paired.iter().any(|p| p.mac_address == mac))
                {
                    let last = self
                        .config
                        .settings
                        .last_device
                        .as_deref()
                        .and_then(|mac| MacAddr6::from_str(mac).ok());
                    self.current = featured_device(&self.paired, None, last).map(|p| p.mac_address);
                    self.connection = Connection::Off;
                    self.pending_write = None;
                }
                if self.current != previous {
                    self.tray_last_confirmed = None;
                    self.tray_epoch = self.tray_epoch.wrapping_add(1);
                    self.tray_mode_reset();
                    self.tray_presets.reset();
                }
                // open the device used last when the app starts
                if !self.started {
                    self.started = true;
                    if let Some(model) = dev::demo_model() {
                        match self.paired.iter().find(|p| p.model == model && p.is_demo) {
                            Some(paired) => self.connect(paired.mac_address, true),
                            None => {
                                self.add = AddFlow {
                                    model: Some(model),
                                    demo: true,
                                    auto_pair: true,
                                    ..AddFlow::default()
                                };
                                self.controller
                                    .send(Command::ListDevices { model, demo: true });
                            }
                        }
                    } else if let Some(mac) = self.current {
                        self.connect(mac, true);
                    }
                }
            }
            Event::Devices {
                model,
                demo,
                result,
            } => {
                if self.add.model == Some(model) && self.add.demo == demo {
                    self.add.loading = false;
                    self.add.bluetooth_off = false;
                    match result {
                        Ok(found) if self.add.auto_pair && !found.is_empty() => {
                            self.add.auto_pair = false;
                            let mac = found[0].mac_address.to_string();
                            self.add.found = found;
                            self.pair(&mac);
                        }
                        Ok(found) => self.add.found = found,
                        Err(Failure::BluetoothOff) => {
                            self.add.found.clear();
                            self.add.bluetooth_off = true;
                        }
                        Err(failure) => {
                            self.add.found.clear();
                            self.add.error = Some(failure);
                        }
                    }
                }
            }
            Event::Connecting(mac) => {
                if self.current == Some(mac) {
                    self.connection = Connection::Connecting;
                    self.pending_write = None;
                    self.tray_last_confirmed = None;
                    self.tray_epoch = self.tray_epoch.wrapping_add(1);
                    self.tray_presets.reset();
                    self.tray_mode_lost();
                }
            }
            Event::Connected(snapshot) | Event::Changed(snapshot) => {
                if self.current == Some(snapshot.mac_address) {
                    self.equalizer_changed(&snapshot);
                    if !matches!(
                        self.connection,
                        Connection::Connected(_) | Connection::Recovering(_, _)
                    ) || snapshot_of(&self.connection)
                        .is_some_and(|previous| previous.mac_address != snapshot.mac_address)
                    {
                        self.tray_epoch = self.tray_epoch.wrapping_add(1);
                        self.tray_presets.reset();
                    }
                    self.connection = Connection::Connected(snapshot);
                    // the snapshot is newer than any write cut off by the reconnect it followed
                    self.pending_write = None;
                    // A pending tray mode selection is confirmed only by the fresh snapshot that reports it.
                    self.tray_mode_settle();
                    if std::mem::take(&mut self.open_on_connect) {
                        self.set_page(dev::start_page().unwrap_or(Page::Overview));
                    }
                }
            }
            Event::Disconnected(mac) => {
                if self.current == Some(mac) {
                    self.equalizer_disconnected();
                    self.editing_preset = None;
                    self.connection = Connection::Off;
                    self.pending_write = None;
                    self.tray_last_confirmed = None;
                    self.tray_epoch = self.tray_epoch.wrapping_add(1);
                    self.tray_presets.reset();
                    self.tray_mode_lost();
                }
            }
            Event::Recovering {
                mac_address,
                reason,
            } => {
                if self.current == Some(mac_address) {
                    let snapshot = match std::mem::replace(&mut self.connection, Connection::Off) {
                        Connection::Connected(snapshot) | Connection::Recovering(snapshot, _) => {
                            snapshot
                        }
                        other => {
                            self.connection = other;
                            return;
                        }
                    };
                    self.connection = Connection::Recovering(snapshot, reason);
                    self.tray_epoch = self.tray_epoch.wrapping_add(1);
                    self.tray_presets.connection_left_ready();
                    self.tray_mode_lost();
                }
            }
            Event::ConnectionLost {
                mac_address,
                reason,
            } => {
                if self.current == Some(mac_address) {
                    if let Some(snapshot) = snapshot_of(&self.connection)
                        .filter(|snapshot| snapshot.mac_address == mac_address)
                    {
                        self.tray_last_confirmed = Some(snapshot.clone());
                    }
                    self.tray_epoch = self.tray_epoch.wrapping_add(1);
                    self.tray_presets.connection_left_ready();
                    self.equalizer_disconnected();
                    self.editing_preset = None;
                    self.connection = Connection::Lost(reason);
                    self.tray_mode_lost();
                    // the session has used its whole recovery budget, so the cut-off write is final
                    if let Some(pending) = self.pending_write.take() {
                        self.failed_command = Some(pending.command);
                        self.failed_unconfirmed = true;
                    }
                }
            }
            Event::ConnectFailed {
                mac_address,
                failure,
            } => {
                if self.current == Some(mac_address) {
                    self.open_on_connect = false;
                    self.connection = Connection::Failed(failure);
                    self.pending_write = None;
                    self.tray_last_confirmed = None;
                    self.tray_epoch = self.tray_epoch.wrapping_add(1);
                    self.tray_presets.reset();
                    self.tray_mode_lost();
                }
            }
            Event::CommandFailed {
                command_id,
                command,
                failure,
            } => {
                // Only this tray request's own command may end its pending selection. Another ambient-mode command
                // from the main window (or an earlier connection generation's command), even with identical
                // values, carries its own submission ID and its own result.
                let tray_mode_failed = self.tray_mode_pending.as_ref().is_some_and(|pending| {
                    pending.command_id == command_id && pending.command == command
                });
                match &command {
                    Command::Pair(_) => self.add.error = Some(failure),
                    Command::ActivatePreset(name) => {
                        tracing::warn!("{command:?} failed: {failure:?}");
                        self.equalizer_failed();
                        self.failed_command = Some(Command::ActivatePreset(name.clone()));
                        self.failed_unconfirmed = false;
                        self.tray_presets.finish(
                            name,
                            tray::TrayPanelNotice::CommandFailed,
                            Vec::new(),
                            None,
                            tray::TrayPresetStopReason::Failed,
                        );
                    }
                    command => {
                        tracing::warn!("{command:?} failed: {failure:?}");
                        self.equalizer_failed();
                        self.failed_command = Some(command.clone());
                        self.failed_unconfirmed = false;
                    }
                }
                if tray_mode_failed {
                    // A command that produced an error without a setting outcome was refused before a confirmed
                    // write: the device kept its previous value.
                    self.tray_mode_failed(tray::TrayPanelNotice::ModeRejected);
                }
            }
            Event::SettingsNotApplied {
                command_id,
                command,
                outcomes,
            } => {
                let tray_mode_failed = self.tray_mode_pending.as_ref().is_some_and(|pending| {
                    pending.command_id == command_id && pending.command == command
                });
                // A timeout or a dropped link may have reached the device without confirmation. A rejection or an
                // unsupported value was refused before any frame, so the device kept its previous value.
                let tray_mode_notice = if outcomes.iter().any(|outcome| {
                    matches!(
                        outcome.outcome,
                        WriteOutcome::TimedOut | WriteOutcome::Disconnected
                    )
                }) {
                    tray::TrayPanelNotice::ModeUnconfirmed
                } else {
                    tray::TrayPanelNotice::ModeRejected
                };
                tracing::warn!("{}", settings_not_applied_log(&command, &outcomes));
                // A timeout is a write that may have reached the device without being confirmed; a rejection or an
                // unsupported value was refused before any frame, so the device kept its previous value.
                let unconfirmed = outcomes
                    .iter()
                    .any(|outcome| matches!(outcome.outcome, WriteOutcome::TimedOut));
                match write_failure(command, &outcomes, Instant::now()) {
                    WriteFailure::Now(command) => {
                        self.equalizer_failed();
                        self.failed_command = Some(command);
                        self.failed_unconfirmed = unconfirmed;
                    }
                    WriteFailure::AfterReconnect(pending) => {
                        // The device dropped the link while applying the change (dual connections and
                        // LDAC both reset it). The session reconnects on its own, so the error waits
                        // instead of appearing while the user still sees a working connection.
                        self.equalizer_failed();
                        if matches!(self.connection, Connection::Lost(_)) {
                            // the session used its budget before the write answered
                            self.failed_command = Some(pending.command);
                            self.failed_unconfirmed = true;
                        } else {
                            self.pending_write = Some(pending);
                            slint::Timer::single_shot(RECONNECT_WAIT, || {
                                with_app(Self::show_pending_write_error);
                            });
                        }
                    }
                    WriteFailure::Nothing => {}
                }
                if tray_mode_failed {
                    self.tray_mode_failed(tray_mode_notice);
                }
            }
            Event::PresetApplied { mac_address, name } => {
                if self.current == Some(mac_address) {
                    self.preset_applied(&name);
                    self.tray_presets.succeed(&name);
                }
            }
            Event::PresetIncomplete {
                mac_address,
                name,
                outcomes,
                may_have_written,
            } => {
                if self.current == Some(mac_address) {
                    tracing::warn!("{}", preset_incomplete_log(&name, &outcomes));
                    self.equalizer_failed();
                    let may_have_written = may_have_written
                        || outcomes.iter().any(|outcome| {
                            matches!(
                                outcome.outcome,
                                WriteOutcome::TimedOut | WriteOutcome::Disconnected
                            )
                        });
                    let confirmed: Vec<_> = outcomes
                        .iter()
                        .filter(|outcome| matches!(outcome.outcome, WriteOutcome::Applied { .. }))
                        .map(|outcome| tray::TrayPresetField::new(outcome.setting_id))
                        .collect();
                    let first_unconfirmed = outcomes
                        .iter()
                        .find(|outcome| !matches!(outcome.outcome, WriteOutcome::Applied { .. }));
                    let unconfirmed_field = first_unconfirmed
                        .map(|outcome| tray::TrayPresetField::new(outcome.setting_id));
                    let reason = match first_unconfirmed.map(|outcome| &outcome.outcome) {
                        Some(WriteOutcome::UnsupportedInState { reason }) => {
                            tray::TrayPresetStopReason::Unavailable { reason: *reason }
                        }
                        _ if may_have_written => tray::TrayPresetStopReason::Interrupted {
                            may_have_written: true,
                        },
                        Some(_) => tray::TrayPresetStopReason::NotConfirmed,
                        None => tray::TrayPresetStopReason::Failed,
                    };
                    self.failed_command = Some(Command::ActivatePreset(name.clone()));
                    // A rejected or unavailable field alone kept its previous value: the banner says so. An applied
                    // field, an interrupted write or a lost link makes the final state no longer "the previous one".
                    self.failed_unconfirmed = may_have_written || !confirmed.is_empty();
                    self.tray_presets.finish(
                        &name,
                        tray::TrayPanelNotice::PartialPreset,
                        confirmed,
                        unconfirmed_field,
                        reason,
                    );
                }
            }
            Event::LegacyProfiles(profiles) => self.legacy = profiles,
        }
        self.render();
    }

    /// A change to a row of a section page.
    fn edit(&mut self, id: &str, edit: Edit) {
        if !matches!(self.connection, Connection::Connected(_)) {
            tracing::debug!("ignored a change to {id} while the device is not connected");
            return;
        }
        let Some(snapshot) = self.snapshot() else {
            return;
        };
        if !matches!(
            setting_availability(&snapshot.settings, id),
            SettingAvailability::Available
        ) {
            tracing::debug!("ignored a change to {id}, which cannot be changed in this state");
            return;
        }
        // hue and time rows take numbers too; tell them apart by the setting
        let edit = match (
            edit,
            snapshot
                .settings
                .get(&SettingId::from_str(id).unwrap_or(SettingId::Volume)),
        ) {
            (
                Edit::Number(value),
                Some(openscq30_lib::settings::Setting::HueColorPicker { .. }),
            ) => Edit::Hue(value),
            (Edit::Number(value), Some(openscq30_lib::settings::Setting::TimeOfDay { .. })) => {
                Edit::Time(value)
            }
            (edit, _) => edit,
        };
        match rows::values(snapshot, id, edit) {
            Some(values) => {
                self.send(Command::SetSettings(values));
            }
            None => tracing::warn!("no change for {id}"),
        }
    }

    fn send(&mut self, command: Command) -> u64 {
        if !matches!(self.connection, Connection::Connected(_))
            && matches!(
                command,
                Command::SetSettings(_)
                    | Command::ActivatePreset(_)
                    | Command::SavePreset(_)
                    | Command::TogglePresetField { .. }
                    | Command::MigrateLegacyProfiles(_)
            )
        {
            tracing::debug!("ignored {command:?} while the device is not connected");
            return 0;
        }
        if matches!(command, Command::ActivatePreset(_)) && self.tray_presets.pending().is_some() {
            // The existing session already applies one preset at a time; a second click while the first waits
            // for confirmation must not enqueue another write.
            tracing::debug!("ignored {command:?} while another preset application is pending");
            return 0;
        }
        #[cfg(test)]
        self.sent_commands.push(command.clone());
        self.failed_command = None;
        self.failed_unconfirmed = false;
        self.pending_write = None;
        if let Command::ActivatePreset(name) = &command {
            self.tray_presets.begin(name);
        }
        let command_id = self.controller.send(command);
        #[cfg(test)]
        self.sent_command_ids.push(command_id);
        self.render();
        command_id
    }

    fn layout(&self) -> OverviewLayout {
        self.presentation().layout().clone()
    }

    /// Changes the overview's blocks; `change` gets the blocks in the order the dialog lists them.
    fn change_layout(
        &mut self,
        change: impl FnOnce(
            &OverviewLayout,
            &[crate::model::overview::OverviewBlock],
        ) -> Option<OverviewLayout>,
    ) {
        let Some(snapshot) = self.snapshot() else {
            return;
        };
        let one_earbud = is_only_one_earbud_connected(&snapshot.settings);
        let (sound, device) = view::pages(snapshot, one_earbud);
        let layout = self.layout();
        let listed: Vec<_> = layout
            .blocks
            .iter()
            .map(|(block, _)| *block)
            .filter(|block| overview::supported(*block, snapshot, &sound, &device))
            .collect();
        if let Some(changed) = change(&layout, &listed) {
            self.config.settings.overview_layout = Some(changed.serialize());
            self.config.save();
        }
        self.render();
    }

    fn choose_toggle(&mut self, id: &str, on: bool) {
        let Some(snapshot) = self.snapshot() else {
            return;
        };
        let model: &'static str = snapshot.model.into();
        let chosen = self.config.settings.quick_toggles.get(model).cloned();
        let available = overview::toggle_ids(snapshot);
        let mut ids = crate::model::quick_toggles::quick_toggle_ids(chosen.as_deref(), &available);
        ids.retain(|other| other != id);
        if on && available.contains(&id) {
            ids.push(id.to_string());
        }
        self.config
            .settings
            .quick_toggles
            .insert(model.to_string(), ids);
        self.config.save();
        self.render();
    }

    fn copy(&self, text: &str) {
        match arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_text(text.to_string()))
        {
            Ok(()) => self.toast(ToastKind::Copied),
            Err(err) => tracing::warn!("could not copy: {err}"),
        }
    }

    fn connect(&mut self, mac: MacAddr6, open: bool) {
        self.tray_last_confirmed = None;
        self.tray_epoch = self.tray_epoch.wrapping_add(1);
        self.tray_mode_reset();
        self.tray_presets.reset();
        self.connection = Connection::Connecting;
        self.current = Some(mac);
        self.open_on_connect = open;
        self.failed_command = None;
        self.failed_unconfirmed = false;
        self.pending_write = None;
        self.config.settings.last_device = Some(mac.to_string());
        self.config.save();
        self.controller.send(Command::Connect(mac));
        self.render();
    }

    fn navigate(&mut self, page: Page) {
        self.set_page(page);
        self.render();
    }

    fn set_page(&self, page: Page) {
        if let Some(window) = self.window() {
            window.global::<AppState>().set_page(page);
        }
    }

    fn retry(&mut self) {
        if matches!(self.connection, Connection::Connected(_))
            && self
                .tray_mode_retry
                .as_deref()
                .is_some_and(|key| failed_command_is_tray_mode(self.failed_command.as_ref(), key))
        {
            // The banner's failed command is the tray panel's mode selection: repeat it through the tray
            // handler so the retry is pending/busy exactly like the original click.
            let _ = self.tray_retry();
            return;
        }
        self.failed_unconfirmed = false;
        if let Some(command) = self.failed_command.take() {
            if let Command::ActivatePreset(name) = &command {
                self.tray_presets.begin(name);
            }
            self.controller.send(command);
        } else if let Some(mac) = self.current {
            self.connect(mac, false);
        }
        self.render();
    }

    /// Shows the error of a write that a reconnect cut off, once its window has passed. A snapshot
    /// that arrived first means the device is back and the write is no longer in doubt.
    fn show_pending_write_error(&mut self) {
        let Some(pending) = self.pending_write.take() else {
            return;
        };
        if !pending.is_due(Instant::now()) {
            // a newer write replaced this one and its own window is still running
            self.pending_write = Some(pending);
            return;
        }
        if !matches!(self.connection, Connection::Recovering(_, _)) {
            // the device is back, or the session has already said it was lost
            return;
        }
        self.equalizer_failed();
        self.failed_command = Some(pending.command);
        self.failed_unconfirmed = true;
        self.render();
    }

    fn open_add_device(&mut self) {
        self.add = AddFlow::default();
        if let Some(window) = self.window() {
            let state = window.global::<AppState>();
            state.set_add_step(0);
            state.set_model_query("".into());
            state.set_model_kind(0);
            state.set_add_demo(false);
            state.set_adding(true);
        }
        self.filter_models("", 0);
        self.render();
    }

    fn filter_models(&self, query: &str, kind: i32) {
        if let Some(window) = self.window() {
            let models = view::model_options(query, kind, self.art_color());
            window
                .global::<AppState>()
                .set_models(ModelRc::new(VecModel::from(models)));
        }
    }

    fn choose_model(&mut self, code: &str) {
        let Some(model) = view::find_model(code) else {
            return;
        };
        self.add.model = Some(model);
        self.add.error = None;
        if let Some(window) = self.window() {
            window.global::<AppState>().set_add_step(1);
        }
        self.list_devices();
    }

    fn set_demo(&mut self, demo: bool) {
        self.add.demo = demo;
        self.list_devices();
    }

    fn list_devices(&mut self) {
        let Some(model) = self.add.model else { return };
        self.add.loading = true;
        self.add.found.clear();
        self.add.error = None;
        self.controller.send(Command::ListDevices {
            model,
            demo: self.add.demo,
        });
        self.render();
    }

    fn pair(&mut self, mac: &str) {
        let (Some(model), Ok(mac)) = (self.add.model, MacAddr6::from_str(mac)) else {
            return;
        };
        self.controller.send(Command::Pair(PairedDevice {
            mac_address: mac,
            model,
            is_demo: self.add.demo,
        }));
        if let Some(window) = self.window() {
            window.global::<AppState>().set_adding(false);
        }
        self.connect(mac, true);
    }

    fn apply_language(&mut self) {
        self.language = languages::apply(self.config.settings.language.as_deref());
        // The tray panel is a second Slint compilation unit with its own copy of every @tr binding.
        slint::update_all_translations();
    }

    /// The presentation the saved settings ask for: theme, accent, content scale and card order.
    ///
    /// The combined AppWindow entry of the closed pilot applies the same resolved presentation, so an update
    /// from OpenSCL4 1.x keeps the window the user saved (#139, #273).
    ///
    /// The theme is resolved against the system preference here, for a path that (re)applies it. Paths that
    /// only need the card order use [`Self::presentation`], whose already resolved dark flag avoids asking the
    /// system again.
    fn resolve_presentation(&self) -> Presentation {
        Presentation::resolve(&self.config.settings, || {
            self.system_dark
                .unwrap_or_else(window_chrome::system_prefers_dark)
        })
    }

    /// The saved presentation with the already resolved theme, for paths that do not change it.
    fn presentation(&self) -> Presentation {
        Presentation::resolve(&self.config.settings, || self.dark)
    }

    fn apply_theme(&mut self) {
        let presentation = self.resolve_presentation();
        self.dark = presentation.dark();
        if let Some(window) = self.window() {
            presentation.apply(&window);
            presentation.apply_title_bar(&window, &mut self.title_bar);
        }
    }

    fn snapshot(&self) -> Option<&DeviceSnapshot> {
        snapshot_of(&self.connection)
    }

    fn render(&self) {
        let Some(window) = self.window() else { return };
        let state = window.global::<AppState>();
        self.render_settings(&state);
        let color = self.art_color();
        let current = self
            .current
            .and_then(|mac| self.paired.iter().find(|p| p.mac_address == mac));
        let model = self
            .snapshot()
            .map(|s| s.model)
            .or(current.map(|p| p.model));

        state.set_device_name(model.map(view::model_name).unwrap_or_default().into());
        state.set_device_code(model.map(view::model_code).unwrap_or_default().into());
        state.set_device_art(model.map_or_else(
            || crate::art::image(crate::model::device_art::DeviceArt::LibertyStem, color),
            |m| view::art_image(m, color),
        ));
        state.set_device_is_speaker(model.is_some_and(view::is_speaker));

        let one_earbud = self
            .snapshot()
            .is_some_and(|s| is_only_one_earbud_connected(&s.settings));
        state.set_one_earbud(one_earbud);
        state.set_connection(connection_view(&self.connection, self.paired.is_empty()));
        // The reason and the failure travel as catalog keys: the window resolves them through `Messages.text`, so a
        // phrase belongs to the model as keys and is translated like static text (#319).
        state.set_connection_message(match &self.connection {
            Connection::Recovering(_, reason) => {
                crate::messages::connect_recovering(reason_key(*reason))
            }
            Connection::Lost(reason) => crate::messages::connect_lost(reason_key(*reason)),
            _ => crate::messages::empty(),
        });
        let speaker = model.is_some_and(view::is_speaker);
        state.set_failure_message(match &self.connection {
            Connection::Failed(failure) => failure_message(failure, speaker),
            _ => crate::messages::empty(),
        });

        let (sound, device) = self
            .snapshot()
            .map(|s| view::pages(s, one_earbud))
            .unwrap_or_default();
        // a page the device does not have opens its overview instead
        let page = state.get_page();
        let device_page = !matches!(page, Page::Devices | Page::Settings);
        if self.snapshot().is_some()
            && device_page
            && page != Page::Overview
            && !sound.contains(&page)
            && !device.contains(&page)
        {
            state.set_page(Page::Overview);
        }
        if self.paired.is_empty() && device_page {
            state.set_page(Page::Devices);
        }
        let page = state.get_page();
        if page == Page::Devices {
            state.set_devices(ModelRc::new(VecModel::from(view::device_cards(
                &self.paired,
                self.current,
                color,
            ))));
        }
        if let Some(snapshot) = self.snapshot() {
            state.set_has_spatial(snapshot.settings.contains_key(&SettingId::SpatialAudio));
            if !matches!(
                page,
                Page::Devices | Page::Settings | Page::Overview | Page::Equalizer | Page::Presets
            ) {
                self.render_section(&state, snapshot);
            }
            if page == Page::Overview || state.get_editing_layout() || state.get_choosing_toggles()
            {
                self.render_overview(&state, snapshot, one_earbud, &sound, &device);
            }
            if matches!(page, Page::Overview | Page::SoundModes) {
                self.render_sound_modes(&state, snapshot);
            }
            if matches!(page, Page::Overview | Page::Equalizer) {
                self.render_equalizer_summary(&state, snapshot);
            }
            // The import dialog also reads the band's count from the detailed equalizer model.
            if page == Page::Equalizer || state.get_importing() {
                self.render_equalizer(&state, snapshot);
            }
            if page == Page::Presets {
                self.render_presets(&state, snapshot);
            }
            if self.editing_preset.is_some() || !state.get_editing_preset().is_empty() {
                self.render_preset_editor(&state, snapshot);
            }
        } else {
            state.set_editing_preset("".into());
        }
        if let Some(pages) = crate::models::updated(&state.get_sound_pages(), sound) {
            state.set_sound_pages(pages);
        }
        if let Some(pages) = crate::models::updated(&state.get_device_pages(), device) {
            state.set_device_pages(pages);
        }
        state.set_show_one_earbud_badge(self.config.settings.one_earbud_badge);

        state.set_error_message(
            self.failed_command
                .as_ref()
                .map_or_else(crate::messages::empty, |command| {
                    error_message(command, self.failed_unconfirmed)
                }),
        );

        // adding a device
        if let Some(model) = self.add.model {
            state.set_add_model_name(view::model_name(model).into());
            state.set_add_model_code(view::model_code(model).into());
            state.set_add_model_art(view::art_image(model, color));
            state.set_add_model_is_speaker(view::is_speaker(model));
        }
        state.set_add_demo(self.add.demo);
        state.set_add_loading(self.add.loading);
        state.set_add_bluetooth_off(self.add.bluetooth_off);
        state.set_add_failure_kind(
            self.add
                .error
                .as_ref()
                .map_or(FailureKind::None, failure_kind),
        );
        state.set_add_error_message(add_failure_message(self.add.error.as_ref()));
        let model_name = self
            .add
            .model
            .map(view::model_name)
            .unwrap_or_default()
            .to_lowercase();
        let mut options: Vec<PairedOption> = self
            .add
            .found
            .iter()
            .map(|d| PairedOption {
                mac: d.mac_address.to_string().into(),
                name: d.name.clone().into(),
                suggested: !model_name.is_empty() && d.name.to_lowercase().contains(&model_name),
            })
            .collect();
        options.sort_by_key(|o| !o.suggested);
        state.set_paired_options(ModelRc::new(VecModel::from(options)));
        self.render_tray();
    }

    /// The settings of the page that is open, and what its side column needs.
    fn render_section(&self, state: &AppState<'_>, snapshot: &DeviceSnapshot) {
        let page = state.get_page();
        let mut side = LibControlSide::Left;
        if page == Page::Controls {
            let has_controls = |side: LibControlSide| {
                side.settings()
                    .any(|id| snapshot.settings.contains_key(&id))
            };
            let left = has_controls(LibControlSide::Left);
            let right = has_controls(LibControlSide::Right);
            state.set_has_sides(left && right);
            let show_right = right && (!left || state.get_controls_side() == ControlSide::Right);
            if show_right {
                side = LibControlSide::Right;
            }
            state.set_controls_side(if show_right {
                ControlSide::Right
            } else {
                ControlSide::Left
            });
        }
        let scale_preferred = self.config.settings.sound_mode_view == SoundModeView::Scale;
        let panels = rows::panels(page, snapshot, side, scale_preferred);
        let panels = if matches!(self.connection, Connection::Recovering(_, _)) {
            rows::read_only(panels)
        } else {
            panels
        };
        if let Some(panels) = crate::models::updated_panels(&state.get_panels(), panels) {
            state.set_panels(panels);
        }
        state.set_has_ldac(snapshot.settings.contains_key(&SettingId::Ldac));
        let information = |id: SettingId| match snapshot.settings.get(&id) {
            Some(openscq30_lib::settings::Setting::Information {
                translated_value, ..
            }) => translated_value.clone(),
            _ => String::new(),
        };
        state.set_case_battery(information(SettingId::CaseBatteryLevel).into());
    }

    fn render_overview(
        &self,
        state: &AppState<'_>,
        snapshot: &DeviceSnapshot,
        one_earbud: bool,
        sound: &[Page],
        device: &[Page],
    ) {
        let layout = self.layout();
        state.set_batteries(ModelRc::new(VecModel::from(overview::batteries(
            snapshot, one_earbud,
        ))));
        let model: &'static str = snapshot.model.into();
        let (mut shown, mut all) = overview::quick_toggles(
            snapshot,
            self.config
                .settings
                .quick_toggles
                .get(model)
                .map(Vec::as_slice),
        );
        if matches!(self.connection, Connection::Recovering(_, _)) {
            for toggle in shown.iter_mut().chain(all.iter_mut()) {
                toggle.enabled = false;
            }
        }
        state.set_quick_toggle_note(overview::quick_toggle_note(&shown).into());
        state.set_quick_toggles(ModelRc::new(VecModel::from(shown)));
        state.set_all_toggles(ModelRc::new(VecModel::from(all)));
        // the card order and visibility the user saved, rendered by the same mapping the combined AppWindow
        // entry uses
        crate::presentation::apply_overview(state, &layout, snapshot, sound, device);
        let last_preset = snapshot.last_applied_preset.as_deref();
        let (on, off) = self.on_off();
        state.set_presets(ModelRc::new(VecModel::from(overview::presets(
            snapshot,
            last_preset,
            crate::presets::OnOff { on: &on, off: &off },
        ))));
    }

    fn render_sound_modes(&self, state: &AppState<'_>, snapshot: &DeviceSnapshot) {
        let scale_preferred = self.config.settings.sound_mode_view == SoundModeView::Scale;
        if let Some(mode) = rows::mode_view(snapshot, scale_preferred) {
            let label = |value: &str| {
                mode.options
                    .iter()
                    .find(|o| o.value == value)
                    .map(|o| o.label.clone())
                    .unwrap_or_default()
            };
            state.set_normal_label(label("Normal"));
            state.set_transparency_label(label("Transparency"));
            state.set_noise_canceling_label(label("NoiseCanceling"));
            state.set_airplane_label(label("AirplaneMode"));
            state.set_airplane_index(
                mode.options
                    .iter()
                    .position(|o| o.value == "AirplaneMode")
                    .map_or(-1, |i| i as i32),
            );
            state.set_mode_index(mode.index);
            state.set_mode_scale(mode.scale);
            state.set_scale_position(mode.position);
            if let Some(rows) = crate::models::updated(&state.get_mode_rows(), mode.rows) {
                state.set_mode_rows(rows);
            }
            if let Some(modes) = crate::models::updated(&state.get_modes(), mode.options) {
                state.set_modes(modes);
            }
        } else {
            state.set_modes(ModelRc::default());
        }
    }

    /// The profile and limits used by both the overview and the equalizer page.
    fn render_equalizer_summary(&self, state: &AppState<'_>, snapshot: &DeviceSnapshot) {
        use openscq30_lib::settings::Setting;
        let name = match (
            snapshot.settings.get(&SettingId::PresetEqualizerProfile),
            snapshot.settings.get(&SettingId::CustomEqualizerProfile),
        ) {
            (
                Some(Setting::PresetEqualizerProfileSelect {
                    select,
                    value: Some(value),
                    ..
                }),
                _,
            ) => select
                .options
                .iter()
                .position(|o| o == value)
                .and_then(|i| select.localized_options.get(i).cloned())
                .unwrap_or_default(),
            (
                _,
                Some(Setting::ModifiableSelect {
                    value: Some(value), ..
                }),
            ) => value.to_string(),
            _ => String::new(),
        };
        state.set_eq_name(name.into());
        if let Some(Setting::Equalizer { setting, value, .. }) =
            snapshot.settings.get(&SettingId::VolumeAdjustments)
        {
            if state.get_page() == Page::Overview {
                state.set_eq_curve(
                    overview::curve(value, setting.min, setting.max, 600.0, 100.0).into(),
                );
                state.set_eq_band_count(value.len() as i32);
            }
            let numbers = self.numbers();
            state.set_eq_min_text(numbers.signed(setting.min, setting.fraction_digits).into());
            state.set_eq_max_text(numbers.signed(setting.max, setting.fraction_digits).into());
            state.set_eq_min(i32::from(setting.min));
            state.set_eq_max(i32::from(setting.max));
        }
    }

    fn toast_count(&self, kind: ToastKind, count: i32) {
        if let Some(window) = self.window() {
            window.global::<AppState>().set_toast_count(count);
        }
        self.toast(kind);
    }

    /// Shows a short message at the bottom of the window for a few seconds.
    fn toast(&self, kind: ToastKind) {
        let Some(window) = self.window() else { return };
        window.global::<AppState>().set_toast(kind);
        let weak = self.window.clone();
        slint::Timer::single_shot(Duration::from_secs(3), move || {
            if let Some(window) = weak.upgrade() {
                let state = window.global::<AppState>();
                if state.get_toast() == kind {
                    state.set_toast(ToastKind::None);
                }
            }
        });
    }
}

/// What a failed command was about, as the key the banner's sentence quotes: the shared setting id for a setting
/// write (the localization global translates it), or a noun key for a command that is not about one setting. The
/// model sends keys, never the sentence or a translated label (#319).
fn command_subject(command: &Command) -> &'static str {
    match command {
        Command::SetSettings(values) => values.first().map_or("", |(id, _)| (*id).into()),
        Command::ActivatePreset(_) | Command::SavePreset(_) | Command::DeletePreset(_) => {
            crate::messages::SUBJECT_QUICK_PRESET
        }
        Command::TogglePresetField { setting_id, .. } => (*setting_id).into(),
        Command::MigrateLegacyProfiles(_) => SettingId::CustomEqualizerProfile.into(),
        _ => "",
    }
}

/// The error banner's message for a failed command; the key says whether the device kept its previous value or the
/// outcome is unknown. A command that names no setting or noun has no subject to quote: it publishes the empty
/// message, so the banner stays hidden exactly as the retired empty label hid it (#319).
fn error_message(command: &Command, unconfirmed: bool) -> crate::UiMessage {
    let subject = command_subject(command);
    if subject.is_empty() {
        return crate::messages::empty();
    }
    if unconfirmed {
        crate::messages::setting_write_unconfirmed(subject)
    } else {
        crate::messages::setting_write_failure(subject)
    }
}

/// The catalog key of the typed cause a link started recovering from or ended with, so the sentence quotes the
/// reason as a word. The library's causes are finer grained than the window's words, so related causes share a
/// clause.
fn reason_key(reason: SessionFailureReason) -> &'static str {
    match reason {
        SessionFailureReason::ConnectTimedOut | SessionFailureReason::WriteTimedOut => {
            crate::messages::REASON_NO_ANSWER
        }
        SessionFailureReason::TransportLost
        | SessionFailureReason::ConnectionStatusDisconnected
        | SessionFailureReason::ReadChannelClosed => crate::messages::REASON_CONNECTION_LOST,
        SessionFailureReason::SilenceWatchdogFailed | SessionFailureReason::StateRefreshFailed => {
            crate::messages::REASON_UNREADABLE_ANSWER
        }
        SessionFailureReason::DeviceNotFound | SessionFailureReason::Unpaired => {
            crate::messages::REASON_DEVICE_NOT_FOUND
        }
        SessionFailureReason::BluetoothAdapterUnavailable => {
            crate::messages::REASON_BLUETOOTH_UNAVAILABLE
        }
        SessionFailureReason::WriteFailed
        | SessionFailureReason::PermissionDenied
        | SessionFailureReason::SecurityFailure
        | SessionFailureReason::ConnectionFailed => crate::messages::REASON_CONNECTION_FAILED,
    }
}

fn snapshot_of(connection: &Connection) -> Option<&DeviceSnapshot> {
    match connection {
        Connection::Connected(snapshot) | Connection::Recovering(snapshot, _) => Some(snapshot),
        _ => None,
    }
}

fn connection_view(connection: &Connection, no_paired_devices: bool) -> ConnectionView {
    match connection {
        _ if no_paired_devices => ConnectionView::NoDevice,
        Connection::Connected(_) => ConnectionView::Connected,
        Connection::Recovering(_, _) => ConnectionView::Recovering,
        Connection::Connecting => ConnectionView::Connecting,
        Connection::Lost(_) => ConnectionView::Lost,
        Connection::Failed(Failure::BluetoothOff) => ConnectionView::BluetoothOff,
        Connection::Failed(_) => ConnectionView::Failed,
        Connection::Off => ConnectionView::Off,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SettingMap;
    use openscq30_lib::{
        settings::{CategoryId, Equalizer, Setting, Value},
        storage::{QuickPreset, QuickPresetField},
    };
    use slint::{
        Model,
        platform::{
            Platform, PlatformError, WindowAdapter,
            software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
        },
    };

    fn snapshot() -> Box<DeviceSnapshot> {
        Box::new(DeviceSnapshot {
            mac_address: MacAddr6::nil(),
            model: DeviceModel::SoundcoreA3954,
            is_demo: true,
            categories: Vec::new(),
            settings: SettingMap::new(),
            presets: Vec::new(),
            last_applied_preset: None,
        })
    }

    fn with_headless_window(test: impl FnOnce(&AppWindow, &std::sync::mpsc::Receiver<Event>)) {
        with_headless_window_at(|window, events, _config_dir| test(window, events));
    }

    fn with_headless_window_at(
        test: impl FnOnce(&AppWindow, &std::sync::mpsc::Receiver<Event>, &Path),
    ) {
        struct Headless;
        impl Platform for Headless {
            fn create_window_adapter(
                &self,
            ) -> Result<std::rc::Rc<dyn WindowAdapter>, PlatformError> {
                Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
            }
        }
        crate::test_window::hold_window();
        slint::platform::set_platform(Box::new(Headless)).unwrap();
        let window = AppWindow::new().unwrap();
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("openscl4-config.toml"),
            "tray = false\nlanguage = \"en\"",
        )
        .unwrap();
        let (dispatch, events) = std::sync::mpsc::channel();
        start_with_dispatch(&window, dir.path(), move |event| {
            let _ = dispatch.send(event);
        })
        .unwrap();
        test(&window, &events, dir.path());
        stop();
    }

    /// The legacy Settings page publishes the saved tray switches and keeps the icon and close-to-tray choices.
    /// Changing a switch applies without a restart and writes the same document; on Windows the hidden LDAC
    /// switch is still kept, never reset by rendering or by toggling a neighbour.
    #[test]
    fn legacy_tray_item_changes_are_saved_live_and_keep_ldac() {
        use crate::config::{TrayItems, TrayPlatform};

        with_headless_window_at(|window, _events, config_dir| {
            let path = config_dir.join("openscl4-config.toml");
            let state = window.global::<AppState>();
            with_app(|app| {
                // The headless test does not create a platform tray icon.
                app.tray_host = false;
                app.config.settings.tray = true;
                app.config.settings.close_to_tray = true;
                app.config.settings.tray_items = TrayItems {
                    battery: true,
                    modes: false,
                    airplane_mode: true,
                    presets: true,
                    ldac: true,
                };
                app.config.save();
                app.render();
            });

            assert!(state.get_app_tray());
            assert!(state.get_app_tray_items_available());
            assert!(state.get_app_close_to_tray());
            assert_eq!(
                TrayPlatform::current().offers_ldac(),
                state.get_app_tray_ldac_available(),
                "the settings composition hides LDAC only on Windows"
            );
            assert!(state.get_tray_battery());
            assert!(!state.get_tray_modes());
            assert!(state.get_tray_airplane_mode());
            assert!(state.get_tray_presets());
            assert!(
                state.get_tray_ldac(),
                "LDAC's saved value stays published although its row is hidden on Windows"
            );

            window.global::<Actions>().invoke_set_tray_item(1, true);
            assert!(
                state.get_tray_modes(),
                "the change applies without a restart"
            );
            assert!(state.get_tray_ldac(), "toggling modes leaves LDAC saved");
            let saved = Config::load(path.clone()).settings;
            assert!(saved.tray && saved.close_to_tray);
            assert_eq!(
                TrayItems {
                    modes: true,
                    ..TrayItems::default()
                },
                saved.tray_items
            );

            window.global::<Actions>().invoke_set_tray_item(0, false);
            assert!(!state.get_tray_battery());
            assert!(state.get_tray_ldac());
            let saved = Config::load(path.clone()).settings;
            assert_eq!(
                TrayItems {
                    battery: false,
                    ..TrayItems::default()
                },
                saved.tray_items
            );

            window.global::<Actions>().invoke_set_tray_item(4, false);
            assert!(
                !state.get_tray_airplane_mode(),
                "the Airplane Mode tray switch applies without a restart"
            );
            assert!(
                state.get_tray_ldac(),
                "toggling airplane mode leaves LDAC saved"
            );
            let saved = Config::load(path).settings;
            assert_eq!(
                TrayItems {
                    battery: false,
                    airplane_mode: false,
                    ..TrayItems::default()
                },
                saved.tray_items
            );
        });
    }

    /// The legacy backend's window state carries catalog messages, so the release window resolves the same
    /// translated sentences as the modular one and no library sentence reaches the UI (#319).
    #[test]
    fn the_legacy_window_state_carries_messages() {
        with_headless_window(|window, _events| {
            let state = window.global::<AppState>();
            with_app(|app| {
                app.current = Some(MacAddr6::nil());
                app.paired = vec![PairedDevice {
                    mac_address: MacAddr6::nil(),
                    model: DeviceModel::SoundcoreA3954,
                    is_demo: true,
                }];
                app.connection =
                    Connection::Failed(Failure::Other("other: the library's own words".to_owned()));
                app.render();
            });
            assert_eq!(
                ConnectionView::Failed,
                state.get_connection(),
                "the connection is a typed state, not a sentence"
            );
            assert_eq!(
                crate::messages::CONNECT_FAILED_HEADPHONES,
                state.get_failure_message().key.as_str(),
                "a generic failure quotes the translated advice for the device kind"
            );

            with_app(|app| {
                app.connection =
                    Connection::Recovering(snapshot(), SessionFailureReason::TransportLost);
                app.render();
            });
            assert_eq!(
                crate::messages::CONNECT_RECOVERING,
                state.get_connection_message().key.as_str()
            );
            assert_eq!(
                crate::messages::REASON_CONNECTION_LOST,
                state.get_connection_message().arg0.as_str(),
                "the recovering sentence quotes the typed cause as a reason key"
            );

            with_app(|app| {
                app.connection =
                    Connection::Lost(SessionFailureReason::BluetoothAdapterUnavailable);
                app.failed_command = Some(Command::SetSettings(vec![(
                    SettingId::Ldac,
                    Value::Bool(true),
                )]));
                app.failed_unconfirmed = true;
                app.add.error = Some(Failure::NotFound);
                app.render();
            });
            assert_eq!(
                crate::messages::CONNECT_LOST,
                state.get_connection_message().key.as_str()
            );
            assert_eq!(
                crate::messages::REASON_BLUETOOTH_UNAVAILABLE,
                state.get_connection_message().arg0.as_str()
            );
            assert_eq!(
                crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
                state.get_error_message().key.as_str(),
                "a write whose outcome is unknown does not claim the device kept its value"
            );
            assert_eq!(
                crate::messages::CONNECT_NOT_FOUND,
                state.get_add_error_message().key.as_str(),
                "the Add dialog carries the model's typed failure as a catalog key"
            );
            let subject: &'static str = SettingId::Ldac.into();
            assert_eq!(
                subject,
                state.get_error_message().arg0.as_str(),
                "the banner's subject is the shared setting id"
            );
        });
    }

    #[test]
    fn a_preset_card_follows_the_device_values_and_current_connection() {
        use std::time::Instant;

        const PRESET: &str = "Commute";
        const WEARING: &str = "wearingDetection";
        const NOT_APPLIED: i32 = 0;
        const MATCHES_CURRENT: i32 = 1;
        const APPLIED: i32 = 2;

        with_headless_window(|window, events| {
            let actions = window.global::<Actions>();
            let state = window.global::<AppState>();
            let wait = |description: &str, ready: &dyn Fn() -> bool| {
                let deadline = Instant::now() + Duration::from_secs(10);
                while !ready() {
                    let event = events
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .unwrap_or_else(|err| panic!("waiting for {description}: {err}"));
                    with_app(|app| app.on_event(event));
                }
            };
            let card = || {
                state
                    .get_preset_cards()
                    .iter()
                    .find(|card| card.name == PRESET)
            };
            let wearing = || {
                state.get_panels().iter().find_map(|panel| {
                    panel
                        .rows
                        .iter()
                        .find(|row| row.id == WEARING)
                        .map(|row| row.checked)
                })
            };

            actions.invoke_open_add_device();
            actions.invoke_set_demo(true);
            actions.invoke_choose_model("A3954".into());
            wait("the demo device", &|| {
                state.get_paired_options().row_count() > 0
            });
            let mac = state.get_paired_options().row_data(0).unwrap().mac;
            actions.invoke_pair(mac.clone(), "".into());
            wait("connection to the demo device", &|| {
                state.get_connection() == ConnectionView::Connected
            });
            actions.invoke_navigate(Page::Comfort);
            let saved_value = wearing().expect("the demo device has wearing detection");

            actions.invoke_navigate(Page::Presets);
            actions.invoke_preset_create(PRESET.into(), false);
            wait("the saved preset", &|| card().is_some());
            actions.invoke_preset_toggle(PRESET.into(), WEARING.into(), true);
            wait("the matching preset", &|| {
                card().is_some_and(|card| card.status == MATCHES_CURRENT)
            });
            actions.invoke_preset_edit("".into());
            actions.invoke_apply_preset(PRESET.into());
            wait("the applied preset", &|| {
                card().is_some_and(|card| card.status == APPLIED)
            });

            actions.invoke_navigate(Page::Comfort);
            actions.invoke_set_toggle(WEARING.into(), !saved_value);
            wait("the confirmed setting change", &|| {
                wearing() == Some(!saved_value)
            });
            actions.invoke_navigate(Page::Presets);
            assert_eq!(card().unwrap().status, NOT_APPLIED);

            actions.invoke_apply_preset(PRESET.into());
            wait("the applied preset again", &|| {
                card().is_some_and(|card| card.status == APPLIED)
            });
            actions.invoke_disconnect();
            wait("disconnect", &|| {
                state.get_connection() == ConnectionView::Off
            });
            actions.invoke_connect(mac);
            wait("reconnect", &|| {
                state.get_connection() == ConnectionView::Connected
            });
            actions.invoke_navigate(Page::Presets);
            assert_ne!(
                card().expect("the saved preset survives reconnect").status,
                APPLIED
            );
        });
    }

    #[test]
    fn the_release_tray_applies_a_saved_preset_and_follows_the_page_and_connection() {
        use crate::app::tray::{
            TrayPanelAction, TrayPanelConnection, TrayPanelNotice, TrayPresetState,
        };
        use std::time::Instant;

        // The demo device is the release client's virtual device; its legacy write branch applies values without a
        // read-back. This test proves the tray -> controller -> snapshot path and the page/view agreement, not an
        // independent read-back; the modular transport tests and the lib activation tests cover independent
        // confirmation.
        const PRESET: &str = "Tray commute";
        const WEARING: &str = "wearingDetection";

        with_headless_window(|window, events| {
            let actions = window.global::<Actions>();
            let state = window.global::<AppState>();
            let wait = |description: &str, ready: &dyn Fn() -> bool| {
                let deadline = Instant::now() + Duration::from_secs(10);
                while !ready() {
                    let event = events
                        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                        .unwrap_or_else(|err| panic!("waiting for {description}: {err}"));
                    with_app(|app| app.on_event(event));
                }
            };
            let tray_view = || {
                let mut view = None;
                with_app(|app| view = Some(app.tray_panel_view()));
                view.expect("the app runs")
            };
            let tray_apply = |key: &str| {
                let mut applied = false;
                with_app(|app| applied = app.tray_apply_preset(key));
                applied
            };
            let tray_apply_request = |request: &crate::app::tray::TrayPanelRequest| {
                let mut applied = false;
                with_app(|app| applied = app.tray_apply_preset_request(request));
                applied
            };
            let card_status = || {
                state
                    .get_preset_cards()
                    .iter()
                    .find(|card| card.name == PRESET)
                    .map(|card| card.status)
            };

            actions.invoke_open_add_device();
            actions.invoke_set_demo(true);
            actions.invoke_choose_model("A3954".into());
            wait("the demo device", &|| {
                state.get_paired_options().row_count() > 0
            });
            let mac = state.get_paired_options().row_data(0).unwrap().mac;
            actions.invoke_pair(mac.clone(), "".into());
            wait("connection to the demo device", &|| {
                state.get_connection() == ConnectionView::Connected
            });
            let empty = tray_view();
            assert_eq!(TrayPanelConnection::Ready, empty.connection);
            assert!(empty.presets.is_empty());
            assert!(
                !tray_apply("Missing"),
                "an empty preset list admits no saved preset"
            );

            actions.invoke_navigate(Page::Presets);
            actions.invoke_preset_create(PRESET.into(), false);
            wait("the saved preset", &|| card_status().is_some());
            actions.invoke_preset_toggle(PRESET.into(), WEARING.into(), true);
            wait("the matching preset", &|| card_status() == Some(1));
            actions.invoke_preset_edit("".into());

            let before = tray_view();
            let preset = before
                .presets
                .iter()
                .find(|preset| preset.name == PRESET)
                .expect("the saved preset is offered by the tray");
            assert!(preset.enabled);
            assert_eq!(
                TrayPresetState::MatchesCurrent,
                preset.state,
                "the saved preset matches without being applied"
            );
            let admitted = before
                .admit(TrayPanelAction::ApplyPreset(PRESET.into()))
                .expect("the ready view admits the preset");

            window.hide().expect("the headless window hides");
            assert!(tray_apply(PRESET));
            let pending = tray_view();
            assert_eq!(Some(PRESET), pending.pending_preset.as_deref());
            assert!(pending.busy());
            assert_eq!(TrayPanelNotice::None, pending.notice);
            assert!(pending.preset_result.is_none());
            // The same admitted request is not accepted again while the application is pending, and neither is a
            // new click: the existing command is sent once.
            assert!(!tray_apply(PRESET));
            assert!(!tray_apply_request(&admitted));

            wait("the tray preset applied", &|| {
                let view = tray_view();
                view.pending_preset.is_none()
                    && view.presets.iter().any(|preset| {
                        preset.name == PRESET && preset.state == TrayPresetState::AppliedLast
                    })
            });
            let applied = tray_view();
            assert_eq!(TrayPanelNotice::None, applied.notice);
            assert!(applied.preset_result.is_none());
            assert!(applied.accepts(&TrayPanelAction::ApplyPreset(PRESET.into())));
            assert_eq!(
                Some(2),
                card_status(),
                "the presets page shows the same applied preset"
            );

            // Changing the setting from the main window moves the same view: the applied mark clears and the
            // preset no longer matches.
            actions.invoke_navigate(Page::Comfort);
            let wearing_value = || {
                state.get_panels().iter().find_map(|panel| {
                    panel
                        .rows
                        .iter()
                        .find(|row| row.id == WEARING)
                        .map(|row| row.checked)
                })
            };
            let saved_value = wearing_value().expect("the demo device has wearing detection");
            actions.invoke_set_toggle(WEARING.into(), !saved_value);
            wait("the confirmed setting change", &|| {
                wearing_value() == Some(!saved_value)
            });
            wait("the changed value clears the tray applied mark", &|| {
                let view = tray_view();
                view.pending_preset.is_none()
                    && !view.busy()
                    && view
                        .presets
                        .iter()
                        .all(|preset| preset.state != TrayPresetState::AppliedLast)
            });
            assert!(tray_view().presets.iter().any(|preset| {
                preset.name == PRESET && preset.state == TrayPresetState::NotApplied
            }));
            actions.invoke_navigate(Page::Presets);
            assert_eq!(Some(0), card_status());

            // A reconnect clears the applied mark, keeps the saved preset, refuses the request admitted before
            // the disconnect and applies nothing by itself.
            let stale = tray_view()
                .admit(TrayPanelAction::ApplyPreset(PRESET.into()))
                .expect("the ready view admits the saved preset");
            actions.invoke_disconnect();
            wait("disconnect", &|| {
                state.get_connection() == ConnectionView::Off
            });
            let disconnected = tray_view();
            assert_eq!(TrayPanelConnection::Disconnected, disconnected.connection);
            assert_eq!(None, disconnected.pending_preset);
            assert_eq!(TrayPanelNotice::None, disconnected.notice);
            assert!(!disconnected.still_admits(&stale));

            actions.invoke_connect(mac);
            wait("reconnect", &|| {
                state.get_connection() == ConnectionView::Connected
            });
            let reopened = tray_view();
            assert_eq!(TrayPanelConnection::Ready, reopened.connection);
            assert_eq!(None, reopened.pending_preset);
            assert_eq!(TrayPanelNotice::None, reopened.notice);
            assert!(!reopened.still_admits(&stale));
            assert!(!tray_apply_request(&stale));
            assert!(reopened.presets.iter().any(|preset| preset.name == PRESET));
            assert!(
                reopened
                    .presets
                    .iter()
                    .all(|preset| preset.state != TrayPresetState::AppliedLast),
                "the reconnected connection carries no applied mark"
            );
            assert_eq!(Some(0), card_status());
            std::thread::sleep(Duration::from_millis(150));
            while let Ok(event) = events.try_recv() {
                with_app(|app| app.on_event(event));
            }
            let stable = tray_view();
            assert_eq!(None, stable.pending_preset);
            assert!(
                stable
                    .presets
                    .iter()
                    .all(|preset| preset.state != TrayPresetState::AppliedLast),
                "the reconnect did not replay the lost preset"
            );
        });
    }

    #[test]
    fn the_release_tray_reports_the_confirmed_fields_and_reason_of_a_partial_preset() {
        use openscq30_lib::client::availability::AvailabilityReason;

        use crate::app::tray::{
            TrayPanelAction, TrayPanelConnection, TrayPanelNotice, TrayPanelNoticeOwner,
            TrayPresetField, TrayPresetState, TrayPresetStopReason,
        };

        with_headless_window(|window, _| {
            let state = window.global::<AppState>();
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                let mut snapshot = tray_snapshot(mac, model, tray_settings(Some("Normal")));
                snapshot.presets.push(QuickPreset {
                    name: "Work".into(),
                    fields: vec![
                        QuickPresetField {
                            setting_id: SettingId::AmbientSoundMode,
                            value: Value::String("Normal".into()),
                            is_enabled: true,
                        },
                        QuickPresetField {
                            setting_id: SettingId::WearingDetection,
                            value: Value::Bool(true),
                            is_enabled: true,
                        },
                    ],
                });
                app.on_event(Event::Connected(snapshot));
                let before = app.tray_panel_view();
                let request = before
                    .admit(TrayPanelAction::ApplyPreset("Work".into()))
                    .expect("the ready view admits the saved preset");
                assert!(app.tray_apply_preset_request(&request));
                assert_eq!(
                    Some("Work"),
                    app.tray_panel_view().pending_preset.as_deref()
                );
                assert!(app.tray_panel_view().busy());
                assert!(!app.tray_apply_preset("Work"));

                // The device confirmed the mode and rejected the wearing-detection field.
                let sound_mode = TrayPresetField::new(SettingId::AmbientSoundMode);
                let wearing = TrayPresetField::new(SettingId::WearingDetection);
                let applied_outcome = |setting_id, observed: Value| SettingWriteOutcome {
                    setting_id,
                    outcome: WriteOutcome::Applied { observed },
                };
                app.on_event(Event::PresetIncomplete {
                    mac_address: mac,
                    name: "Work".into(),
                    outcomes: vec![
                        applied_outcome(
                            SettingId::AmbientSoundMode,
                            Value::String("Normal".into()),
                        ),
                        SettingWriteOutcome {
                            setting_id: SettingId::WearingDetection,
                            outcome: WriteOutcome::Rejected {
                                observed: Some(Value::Bool(false)),
                            },
                        },
                    ],
                    may_have_written: false,
                });
                let view = app.tray_panel_view();
                assert_eq!(None, view.pending_preset);
                assert_eq!(TrayPanelNotice::PartialPreset, view.notice);
                assert_eq!(Some(TrayPanelNoticeOwner::Preset), view.notice_owner);
                assert!(view.preset_notice().is_some());
                assert!(view.notice_sequence > 0);
                let result = view
                    .preset_result
                    .as_ref()
                    .expect("the partial result carries its typed detail");
                assert_eq!("Work", result.preset);
                assert_eq!(TrayPanelNotice::PartialPreset, result.notice);
                assert_eq!(vec![sound_mode.clone()], result.confirmed_fields);
                assert_eq!(Some(wearing.clone()), result.unconfirmed_field);
                assert_eq!(TrayPresetStopReason::NotConfirmed, result.reason);
                assert_eq!(
                    crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
                    state.get_error_message().key.as_str(),
                    "a preset that applied a field did not keep its previous value"
                );
                assert!(
                    view.presets
                        .iter()
                        .all(|preset| preset.state != TrayPresetState::AppliedLast),
                    "a partial application is not the applied mark"
                );

                // A timed-out field says the unfinished write may have reached the device.
                assert!(app.tray_apply_preset("Work"));
                app.on_event(Event::PresetIncomplete {
                    mac_address: mac,
                    name: "Work".into(),
                    outcomes: vec![
                        applied_outcome(
                            SettingId::AmbientSoundMode,
                            Value::String("Normal".into()),
                        ),
                        SettingWriteOutcome {
                            setting_id: SettingId::WearingDetection,
                            outcome: WriteOutcome::TimedOut,
                        },
                    ],
                    may_have_written: true,
                });
                let interrupted = app.tray_panel_view();
                let result = interrupted
                    .preset_result
                    .as_ref()
                    .expect("the interrupted result is kept");
                assert_eq!(
                    TrayPresetStopReason::Interrupted {
                        may_have_written: true
                    },
                    result.reason
                );
                assert_eq!(vec![sound_mode.clone()], result.confirmed_fields);
                assert_eq!(Some(wearing.clone()), result.unconfirmed_field);
                assert_eq!(TrayPanelNotice::PartialPreset, interrupted.notice);

                // All reported outcomes are Applied, but the link was lost before the activation could be declared
                // complete: the confirmed fields stay named and the reason is Interrupted, not Failed.
                assert!(app.tray_apply_preset("Work"));
                app.on_event(Event::PresetIncomplete {
                    mac_address: mac,
                    name: "Work".into(),
                    outcomes: vec![
                        applied_outcome(
                            SettingId::AmbientSoundMode,
                            Value::String("Normal".into()),
                        ),
                        applied_outcome(SettingId::WearingDetection, Value::Bool(true)),
                    ],
                    may_have_written: true,
                });
                let lost = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::PartialPreset, lost.notice);
                let result = lost
                    .preset_result
                    .as_ref()
                    .expect("the link-loss result is kept");
                assert_eq!(
                    vec![sound_mode.clone(), wearing.clone()],
                    result.confirmed_fields
                );
                assert_eq!(None, result.unconfirmed_field);
                assert_eq!(
                    TrayPresetStopReason::Interrupted {
                        may_have_written: true
                    },
                    result.reason
                );
                assert_eq!(
                    crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
                    state.get_error_message().key.as_str()
                );
                assert!(
                    lost.presets
                        .iter()
                        .all(|preset| preset.state != TrayPresetState::AppliedLast),
                    "a lost confirmation is not the applied mark"
                );

                // A single rejected field that kept its value is a plain error: the banner may still say the device
                // kept its previous value.
                assert!(app.tray_apply_preset("Work"));
                app.on_event(Event::PresetIncomplete {
                    mac_address: mac,
                    name: "Work".into(),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::WearingDetection,
                        outcome: WriteOutcome::Rejected {
                            observed: Some(Value::Bool(false)),
                        },
                    }],
                    may_have_written: false,
                });
                let rejected = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::PartialPreset, rejected.notice);
                let result = rejected
                    .preset_result
                    .as_ref()
                    .expect("the rejected result is kept");
                assert!(result.confirmed_fields.is_empty());
                assert_eq!(Some(wearing.clone()), result.unconfirmed_field);
                assert_eq!(TrayPresetStopReason::NotConfirmed, result.reason);
                assert_eq!(
                    crate::messages::ERROR_SETTING_WRITE,
                    state.get_error_message().key.as_str(),
                    "nothing was applied, so the previous value is still the device's value"
                );

                // An unavailable field was never written: its shared availability cause is named instead of a
                // misleading "not confirmed".
                let ldac = TrayPresetField::new(SettingId::Ldac);
                assert!(app.tray_apply_preset("Work"));
                app.on_event(Event::PresetIncomplete {
                    mac_address: mac,
                    name: "Work".into(),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::Ldac,
                        outcome: WriteOutcome::UnsupportedInState {
                            reason: AvailabilityReason::RequiresBothEarbuds,
                        },
                    }],
                    may_have_written: false,
                });
                let unavailable = app.tray_panel_view();
                let result = unavailable
                    .preset_result
                    .as_ref()
                    .expect("the unavailable result is kept");
                assert!(result.confirmed_fields.is_empty());
                assert_eq!(Some(ldac), result.unconfirmed_field);
                assert_eq!(
                    TrayPresetStopReason::Unavailable {
                        reason: AvailabilityReason::RequiresBothEarbuds
                    },
                    result.reason
                );
                assert_eq!(
                    crate::messages::ERROR_SETTING_WRITE,
                    state.get_error_message().key.as_str()
                );

                // The link recovers while the application is pending: the pending mark goes at once, and the
                // command's typed failure is still admitted for the same attempt instead of staying pending or
                // marking the preset applied.
                assert!(app.tray_apply_preset("Work"));
                app.on_event(Event::Recovering {
                    mac_address: mac,
                    reason: SessionFailureReason::TransportLost,
                });
                let recovering = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Recovering, recovering.connection);
                assert_eq!(None, recovering.pending_preset);
                assert!(!recovering.accepts(&TrayPanelAction::ApplyPreset("Work".into())));
                app.on_event(Event::CommandFailed {
                    command_id: 0,
                    command: Command::ActivatePreset("Work".into()),
                    failure: Failure::Other("device refused".into()),
                });
                let failed = app.tray_panel_view();
                assert_eq!(None, failed.pending_preset);
                assert_eq!(TrayPanelNotice::CommandFailed, failed.notice);
                let result = failed
                    .preset_result
                    .as_ref()
                    .expect("the failed result is kept");
                assert_eq!(TrayPanelNotice::CommandFailed, result.notice);
                assert_eq!(TrayPresetStopReason::Failed, result.reason);
                assert!(result.confirmed_fields.is_empty());
                assert_eq!(None, result.unconfirmed_field);

                // A new target attempt clears the result, and a late report of the previous one changes nothing.
                app.on_event(Event::Disconnected(mac));
                let disconnected = app.tray_panel_view();
                assert!(disconnected.pending_preset.is_none());
                assert_eq!(TrayPanelNotice::None, disconnected.notice);
                assert!(disconnected.preset_result.is_none());
                app.on_event(Event::PresetIncomplete {
                    mac_address: mac,
                    name: "Work".into(),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::Applied {
                            observed: Value::String("Normal".into()),
                        },
                    }],
                    may_have_written: true,
                });
                assert_eq!(TrayPanelNotice::None, app.tray_panel_view().notice);
                assert!(app.tray_panel_view().preset_result.is_none());
            });
        });
    }

    #[test]
    fn setting_outcome_logs_carry_no_observed_values_or_addresses() {
        use openscq30_lib::client::availability::AvailabilityReason;

        let address = "AA:BB:CC:DD:EE:FF";
        let source = "Synthetic source";
        let outcomes = vec![
            SettingWriteOutcome {
                setting_id: SettingId::DualConnectionsDevices,
                outcome: WriteOutcome::Applied {
                    observed: Value::StringVec(vec![address.into(), source.into()]),
                },
            },
            SettingWriteOutcome {
                setting_id: SettingId::WearingDetection,
                outcome: WriteOutcome::Rejected {
                    observed: Some(Value::StringVec(vec![address.into()])),
                },
            },
            SettingWriteOutcome {
                setting_id: SettingId::SpatialAudio,
                outcome: WriteOutcome::TimedOut,
            },
            SettingWriteOutcome {
                setting_id: SettingId::Ldac,
                outcome: WriteOutcome::Disconnected,
            },
            SettingWriteOutcome {
                setting_id: SettingId::DualConnections,
                outcome: WriteOutcome::UnsupportedInState {
                    reason: AvailabilityReason::RequiresBothEarbuds,
                },
            },
        ];
        let preset = super::preset_incomplete_log("Synthetic preset", &outcomes);
        let write = super::settings_not_applied_log(
            &Command::SetSettings(vec![(
                SettingId::DualConnectionsDevices,
                Value::StringVec(vec![address.into(), source.into()]),
            )]),
            &outcomes,
        );
        for log in [&preset, &write] {
            assert!(log.contains("5 outcome(s)"), "{log}");
            for (setting_id, kind) in [
                (SettingId::DualConnectionsDevices, "applied"),
                (SettingId::WearingDetection, "rejected"),
                (SettingId::SpatialAudio, "timed_out"),
                (SettingId::Ldac, "disconnected"),
                (SettingId::DualConnections, "unsupported"),
            ] {
                assert!(
                    log.contains(&format!("{setting_id}={kind}")),
                    "the log keeps the stable setting id and the outcome kind: {log}"
                );
            }
            assert!(!log.contains(address), "the log names no address: {log}");
            assert!(!log.contains(source), "the log names no source: {log}");
            assert!(!log.contains("StringVec"), "{log}");
            assert!(!log.contains("observed"), "{log}");
        }
        assert!(preset.contains("Synthetic preset"));
        assert!(!write.contains("SetSettings"), "{write}");
    }

    #[test]
    fn c30i_exposes_controls_for_both_earbuds() {
        use openscq30_lib::OpenSCQ30Session;

        let model = DeviceModel::SoundcoreA3330;
        let mac_address = model.demo_mac_address();
        let paired = PairedDevice {
            mac_address,
            model,
            is_demo: true,
        };
        let dir = tempfile::tempdir().unwrap();
        let by_category = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let session = OpenSCQ30Session::new(dir.path().join("demo.sqlite"))
                    .await
                    .unwrap();
                session.pair(paired).await.unwrap();
                session
                    .connect(mac_address)
                    .await
                    .unwrap()
                    .settings_by_category()
            });
        let mut snapshot = snapshot();
        snapshot.mac_address = mac_address;
        snapshot.model = model;
        snapshot.categories = by_category
            .iter()
            .map(|(category, settings)| (*category, settings.keys().copied().collect()))
            .collect();
        snapshot.settings = by_category.into_values().flatten().collect();
        assert!(!snapshot.settings.contains_key(&SettingId::LeftSinglePress));
        assert!(!snapshot.settings.contains_key(&SettingId::RightSinglePress));

        with_headless_window(|window, _| {
            with_app(|app| {
                app.paired.push(paired);
                app.current = Some(mac_address);
                app.on_event(Event::Connected(snapshot));
                app.navigate(Page::Controls);
            });
            let state = window.global::<AppState>();
            assert!(state.get_has_sides(), "the earbud selector must be visible");
            let shows = |id: &str| {
                state
                    .get_panels()
                    .iter()
                    .any(|panel| panel.rows.iter().any(|row| row.id.as_str() == id))
            };
            assert!(shows("leftDoublePress"));
            assert!(shows("leftDoublePressDuringCall"));
            assert!(!shows("rightDoublePress"));
            window
                .global::<Actions>()
                .invoke_set_side(ControlSide::Right);
            for id in [
                "rightDoublePress",
                "rightTriplePress",
                "rightLongPress",
                "rightDoublePressDuringCall",
                "rightLongPressDuringCall",
            ] {
                assert!(shows(id), "{id} is missing");
            }
            assert!(!shows("leftDoublePress"));
            assert!(!shows("leftDoublePressDuringCall"));
        });
    }

    #[test]
    fn renders_the_current_page_and_open_dialogs_from_the_latest_snapshot() {
        with_headless_window(|window, _| {
            let state = window.global::<AppState>();
            let eq_id = SettingId::VolumeAdjustments;
            let eq = |value| Setting::Equalizer {
                setting: Equalizer {
                    band_hz: vec![100].into(),
                    fraction_digits: 1,
                    min: -120,
                    max: 134,
                },
                value: vec![value],
                read_only: false,
            };

            with_app(|app| {
                let mut snapshot = snapshot();
                snapshot.categories = vec![(CategoryId::Equalizer, vec![eq_id])];
                snapshot.settings.insert(eq_id, eq(0));
                snapshot.presets.push(QuickPreset {
                    name: "Test".into(),
                    fields: vec![QuickPresetField {
                        setting_id: eq_id,
                        value: vec![0i16].into(),
                        is_enabled: true,
                    }],
                });
                app.current = Some(snapshot.mac_address);
                app.paired.push(PairedDevice {
                    mac_address: snapshot.mac_address,
                    model: snapshot.model,
                    is_demo: true,
                });
                app.navigate(Page::Settings);
                app.on_event(Event::Connected(snapshot));
                assert_eq!(state.get_page(), Page::Settings);
                assert_eq!(state.get_layout_blocks().row_count(), 0);
            });

            window.global::<Actions>().invoke_edit_layout();
            assert!(state.get_editing_layout());
            assert!(state.get_layout_blocks().row_count() > 0);
            state.set_editing_layout(false);

            with_app(|app| {
                app.navigate(Page::Overview);
                assert_eq!(state.get_eq_band_count(), 1);
                assert_eq!(state.get_eq_bands().row_count(), 0);
                assert_eq!(state.get_preset_cards().row_count(), 0);

                app.navigate(Page::Equalizer);
                let bands = state.get_eq_bands();
                assert_eq!(bands.row_data(0).unwrap().value, 0);
                assert_eq!(
                    0.5,
                    state.get_eq_chart_inset(),
                    "a one-band chart keeps its drawn region in the middle (#344)"
                );
                app.navigate(Page::Overview);
                let Connection::Connected(snapshot) = &mut app.connection else {
                    panic!("expected a connected demo device");
                };
                snapshot.settings.insert(eq_id, eq(15));
                app.render();
                assert_eq!(bands.row_data(0).unwrap().value, 0);

                state.set_importing(true);
                app.editing_preset = Some("Test".into());
                app.render();
                assert_eq!(bands.row_data(0).unwrap().value, 15);
                assert_eq!(state.get_preset_groups().row_count(), 1);
                app.navigate(Page::Presets);
                assert_eq!(state.get_preset_cards().row_count(), 1);
            });
        });
    }

    #[test]
    fn a_preset_card_keeps_its_fields_model_while_the_fields_do_not_change() {
        with_headless_window(|window, _| {
            let state = window.global::<AppState>();
            with_app(|app| {
                let mut snapshot = snapshot();
                let id = SettingId::SpatialAudio;
                snapshot
                    .settings
                    .insert(id, Setting::Toggle { value: true });
                snapshot.presets.push(QuickPreset {
                    name: "Commute".into(),
                    fields: vec![QuickPresetField {
                        setting_id: id,
                        value: true.into(),
                        is_enabled: true,
                    }],
                });
                app.current = Some(snapshot.mac_address);
                app.paired.push(PairedDevice {
                    mac_address: snapshot.mac_address,
                    model: snapshot.model,
                    is_demo: true,
                });
                app.on_event(Event::Connected(snapshot));
                app.navigate(Page::Presets);
            });

            let shown = state.get_preset_cards().row_data(0).unwrap().fields;
            assert_eq!(1, shown.row_count());

            with_app(|app| app.render());
            let kept = state.get_preset_cards().row_data(0).unwrap().fields;
            assert_eq!(
                shown, kept,
                "the card's field list was rebuilt even though it says the same"
            );

            with_app(|app| {
                let Connection::Connected(snapshot) = &mut app.connection else {
                    panic!("expected a connected demo device");
                };
                snapshot.presets[0].fields[0].value = false.into();
                app.render();
            });
            let changed = state.get_preset_cards().row_data(0).unwrap().fields;
            assert_ne!(
                changed, shown,
                "the card still shows the fields it had before"
            );
        });
    }

    #[test]
    fn recovering_keeps_the_snapshot_and_shows_a_banner() {
        let connection = Connection::Recovering(snapshot(), SessionFailureReason::TransportLost);

        assert!(snapshot_of(&connection).is_some());
        assert_eq!(
            ConnectionView::Recovering,
            connection_view(&connection, false)
        );
    }

    #[test]
    fn lost_drops_the_snapshot_and_uses_the_lost_screen() {
        let connection = Connection::Lost(SessionFailureReason::ConnectTimedOut);

        assert!(snapshot_of(&connection).is_none());
        assert_eq!(ConnectionView::Lost, connection_view(&connection, false));
    }

    /// The legacy backend sends the window keys, never sentences: a recovering or lost link quotes the typed cause
    /// as a catalog reason key, so both backends translate through the same catalog (#319).
    #[test]
    fn the_legacy_connection_causes_map_to_catalog_reason_keys() {
        assert_eq!(
            crate::messages::REASON_CONNECTION_LOST,
            reason_key(SessionFailureReason::TransportLost)
        );
        assert_eq!(
            crate::messages::REASON_NO_ANSWER,
            reason_key(SessionFailureReason::ConnectTimedOut)
        );
        assert_eq!(
            crate::messages::REASON_BLUETOOTH_UNAVAILABLE,
            reason_key(SessionFailureReason::BluetoothAdapterUnavailable)
        );
        assert_eq!(
            crate::messages::REASON_DEVICE_NOT_FOUND,
            reason_key(SessionFailureReason::DeviceNotFound)
        );
        assert_eq!(
            crate::messages::REASON_UNREADABLE_ANSWER,
            reason_key(SessionFailureReason::StateRefreshFailed)
        );
        assert_eq!(
            crate::messages::REASON_CONNECTION_FAILED,
            reason_key(SessionFailureReason::ConnectionFailed)
        );
        // Every typed cause has words, and a key is an identifier rather than a sentence.
        for reason in [
            SessionFailureReason::TransportLost,
            SessionFailureReason::ConnectionStatusDisconnected,
            SessionFailureReason::ReadChannelClosed,
            SessionFailureReason::WriteFailed,
            SessionFailureReason::WriteTimedOut,
            SessionFailureReason::SilenceWatchdogFailed,
            SessionFailureReason::ConnectTimedOut,
            SessionFailureReason::StateRefreshFailed,
            SessionFailureReason::BluetoothAdapterUnavailable,
            SessionFailureReason::DeviceNotFound,
            SessionFailureReason::PermissionDenied,
            SessionFailureReason::Unpaired,
            SessionFailureReason::SecurityFailure,
            SessionFailureReason::ConnectionFailed,
        ] {
            let key = reason_key(reason);
            assert!(!key.is_empty(), "{reason:?} has no catalog key");
            assert!(!key.contains(' '), "{key:?} is not a key");
        }
    }

    /// The legacy failure screen and error banner carry catalog keys too; a failed command's subject is the shared
    /// setting id (or a noun key), never a translated label or the library's own error text (#319).
    #[test]
    fn the_legacy_failure_and_banner_messages_are_catalog_keys() {
        assert_eq!(
            crate::messages::CONNECT_NOT_FOUND,
            failure_message(&Failure::NotFound, false).key.as_str()
        );
        assert_eq!(
            crate::messages::CONNECT_TIMED_OUT,
            failure_message(&Failure::TimedOut, true).key.as_str()
        );
        let other = Failure::Other("no link".to_owned());
        assert_eq!(
            crate::messages::CONNECT_FAILED_HEADPHONES,
            failure_message(&other, false).key.as_str(),
            "the fallback advice depends on the device kind, not a library sentence"
        );
        assert_eq!(
            crate::messages::CONNECT_FAILED_SPEAKER,
            failure_message(&other, true).key.as_str()
        );
        assert!(
            failure_message(&Failure::BluetoothOff, false)
                .key
                .is_empty(),
            "the Bluetooth-off screen has its own words"
        );
        assert_eq!(
            crate::messages::ADD_FAILED,
            add_failure_message(Some(&other)).key.as_str()
        );
        assert_eq!(
            crate::messages::CONNECT_NOT_FOUND,
            add_failure_message(Some(&Failure::NotFound)).key.as_str()
        );
        assert!(add_failure_message(None).key.is_empty());

        let command = Command::SetSettings(vec![(SettingId::Ldac, Value::Bool(true))]);
        let subject: &'static str = SettingId::Ldac.into();
        assert_eq!(
            subject,
            command_subject(&command),
            "a setting write quotes the shared setting id, not a translated name"
        );
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE,
            error_message(&command, false).key.as_str()
        );
        assert_eq!(
            crate::messages::ERROR_SETTING_WRITE_UNCONFIRMED,
            error_message(&command, true).key.as_str()
        );
        let toggle = Command::TogglePresetField {
            name: "Preset".to_owned(),
            setting_id: SettingId::AmbientSoundMode,
            enabled: true,
        };
        let subject: &'static str = SettingId::AmbientSoundMode.into();
        assert_eq!(subject, command_subject(&toggle));
        assert_eq!(
            crate::messages::SUBJECT_QUICK_PRESET,
            command_subject(&Command::ActivatePreset("Preset".to_owned()))
        );
        assert_eq!(
            crate::messages::SUBJECT_QUICK_PRESET,
            command_subject(&Command::SavePreset("Preset".to_owned()))
        );
        let migration_subject: &'static str = SettingId::CustomEqualizerProfile.into();
        assert_eq!(
            migration_subject,
            command_subject(&Command::MigrateLegacyProfiles(Vec::new())),
            "the migration quotes the shared custom-profile setting id the old translated label named"
        );
        assert_eq!(
            "",
            command_subject(&Command::Disconnect),
            "a command with no subject quotes nothing at all"
        );
        assert!(
            error_message(&Command::Unpair(MacAddr6::nil()), false)
                .key
                .is_empty(),
            "a command without a subject publishes the empty message, so the banner stays hidden"
        );
    }

    /// A failed storage action names no setting or noun to quote: its failure publishes the empty message and the
    /// window draws no banner, exactly as the retired empty label hid it (#319 review).
    #[test]
    fn a_refusal_without_a_subject_keeps_the_banner_hidden() {
        with_headless_window(|window, _events| {
            let state = window.global::<AppState>();
            for command in [
                Command::Unpair(MacAddr6::nil()),
                Command::Connect(MacAddr6::nil()),
                Command::Disconnect,
            ] {
                with_app(|app| {
                    app.on_event(Event::CommandFailed {
                        command_id: 0,
                        command: command.clone(),
                        failure: Failure::Other("the storage refused the change".to_owned()),
                    });
                });
                assert!(
                    state.get_error_message().key.is_empty(),
                    "{command:?} has no subject, so the banner must stay hidden"
                );
                assert_eq!(crate::messages::empty(), state.get_error_message());
            }
            // A command that names its subject still explains the failure above the page.
            with_app(|app| {
                app.on_event(Event::CommandFailed {
                    command_id: 0,
                    command: Command::SetSettings(vec![(SettingId::Ldac, Value::Bool(true))]),
                    failure: Failure::Other("the device refused the change".to_owned()),
                });
            });
            assert_eq!(
                crate::messages::ERROR_SETTING_WRITE,
                state.get_error_message().key.as_str(),
                "a setting write's refusal still gets the banner"
            );
        });
    }

    /// Every subject a failed command quotes is a shared setting id that the localization global resolves to a
    /// translated name: the banner never falls back to an identifier or the generic noun (#318, #319 review).
    #[test]
    fn the_banner_subjects_resolve_through_the_localization_global() {
        with_headless_window(|window, _events| {
            let localized = window.global::<crate::LocalizedText>();
            for command in [
                Command::SetSettings(vec![(SettingId::Ldac, Value::Bool(true))]),
                Command::SetSettings(vec![(SettingId::Volume, Value::Bool(true))]),
                Command::TogglePresetField {
                    name: "Preset".to_owned(),
                    setting_id: SettingId::AmbientSoundMode,
                    enabled: true,
                },
                Command::MigrateLegacyProfiles(Vec::new()),
            ] {
                let subject = command_subject(&command);
                assert!(!subject.is_empty(), "{command:?} has no subject");
                let label = localized.invoke_setting_label(subject.into(), "".into());
                assert!(
                    !label.is_empty(),
                    "{command:?} quotes {subject:?}, which the localization global does not translate"
                );
            }
            let migration_subject: &'static str = SettingId::CustomEqualizerProfile.into();
            assert_eq!(
                localized
                    .invoke_setting_label(migration_subject.into(), "".into())
                    .as_str(),
                "Custom Profile",
                "the migrated profiles are quoted with the custom-profile setting's translated name"
            );
        });
    }

    #[test]
    fn a_write_cut_off_by_the_reconnect_waits_before_it_shows_an_error() {
        let now = Instant::now();
        let command = Command::SetSettings(vec![(SettingId::DualConnections, Value::Bool(true))]);
        let outcomes = [SettingWriteOutcome {
            setting_id: SettingId::DualConnections,
            outcome: WriteOutcome::Disconnected,
        }];

        let WriteFailure::AfterReconnect(pending) = write_failure(command, &outcomes, now) else {
            panic!("a write cut off by the reconnect must wait");
        };
        assert!(
            !pending.is_due(now),
            "the error showed right after the command"
        );
        assert!(
            !pending.is_due(now + RECONNECT_WAIT - Duration::from_millis(1)),
            "the error showed before the reconnect window ended"
        );
        assert!(
            pending.is_due(now + RECONNECT_WAIT),
            "the error never showed after the reconnect window"
        );
    }

    #[test]
    fn ldac_and_dual_connections_wait_the_same_way() {
        for setting_id in [SettingId::DualConnections, SettingId::Ldac] {
            let outcomes = [SettingWriteOutcome {
                setting_id,
                outcome: WriteOutcome::Disconnected,
            }];

            assert!(
                matches!(
                    write_failure(
                        Command::SetSettings(vec![(setting_id, Value::Bool(true))]),
                        &outcomes,
                        Instant::now()
                    ),
                    WriteFailure::AfterReconnect(_)
                ),
                "{setting_id:?} reported its error at once"
            );
        }
    }

    #[test]
    fn a_write_the_device_rejected_is_reported_at_once() {
        let outcomes = [SettingWriteOutcome {
            setting_id: SettingId::Ldac,
            outcome: WriteOutcome::Rejected { observed: None },
        }];

        assert!(matches!(
            write_failure(
                Command::SetSettings(vec![(SettingId::Ldac, Value::Bool(true))]),
                &outcomes,
                Instant::now()
            ),
            WriteFailure::Now(_)
        ));
    }

    /// Dispatches one key press, as a user's keyboard gives it to the window.
    fn press_key(window: &AppWindow, text: &str) {
        window
            .window()
            .dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.into() });
    }

    /// The release window includes the same shared controls in its keyboard chain as the closed pilot (#346).
    ///
    /// This is the release entry (`start_with_dispatch`), not the pilot backend: its settings page draws the same
    /// `Segmented`, `Swatch`, `Toggle` and `CheckRow` components, and with `app-controls-focusable` published the
    /// Tab key reaches them and Space acts on them, exactly as the rest of the page's controls already do.
    #[test]
    fn the_release_window_puts_the_shared_controls_on_the_keyboard_chain() {
        with_headless_window(|window, events| {
            // A software window needs its size before its layout makes the page's controls focusable, as a shown
            // window has one. The window is wide enough that #341's content-scale fold never moves the page's rows
            // out of the two-column arrangement during the walk: the walk changes the content scale as it presses
            // Space on the choices it finds, and a window at the 1280 px default would fold the page into one column
            // at 125 %. The fold itself is covered by `responsive_layout` and by the UI Automation #341 phase.
            window.show().expect("the headless window shows");
            window
                .window()
                .set_size(slint::LogicalSize::new(1600.0, 900.0));
            let state = window.global::<AppState>();
            assert!(
                state.get_app_controls_focusable(),
                "the release window includes the shared controls in its keyboard chain (#346)"
            );
            let actions = window.global::<Actions>();
            let wait = |description: &str, ready: &dyn Fn() -> bool| {
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
                while !ready() {
                    let event = events
                        .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                        .unwrap_or_else(|err| panic!("waiting for {description}: {err}"));
                    with_app(|app| app.on_event(event));
                }
            };
            // The demo Liberty 4 Pro gives the settings page the shared controls a device adds: the one-earbud
            // badge Toggle and the sound-mode Segmented choice.
            actions.invoke_open_add_device();
            actions.invoke_set_demo(true);
            actions.invoke_choose_model("A3954".into());
            wait("the demo device", &|| {
                state.get_paired_options().row_count() > 0
            });
            let mac = state
                .get_paired_options()
                .row_data(0)
                .expect("the demo device")
                .mac;
            actions.invoke_pair(mac, "".into());
            wait("the demo connection", &|| {
                state.get_connection() == ConnectionView::Connected
            });
            assert!(
                state.get_one_earbud_badge_applies(),
                "the demo Liberty 4 Pro offers the one-earbud badge Toggle"
            );
            actions.invoke_navigate(Page::Settings);

            // Tab walks the page's shared controls and Space acts on each: the window draws the changed choice and
            // saves it through the control's own action. The window does not publish which element holds the focus,
            // so the test watches the state each control writes.
            let snapshot = || {
                (
                    state.get_app_theme(),
                    state.get_app_content_scale(),
                    state.get_app_palette(),
                    state.get_app_device_color(),
                    state.get_show_one_earbud_badge(),
                )
            };
            let mut changed = [false; 5];
            for _ in 0..64 {
                if state.get_page() != Page::Settings {
                    actions.invoke_navigate(Page::Settings);
                }
                press_key(window, "\t");
                let before = snapshot();
                press_key(window, " ");
                let after = snapshot();
                changed[0] |= before.0 != after.0;
                changed[1] |= before.1 != after.1;
                changed[2] |= before.2 != after.2;
                changed[3] |= before.3 != after.3;
                changed[4] |= before.4 != after.4;
                if changed.iter().all(|changed| *changed) {
                    break;
                }
            }
            assert!(
                changed[0],
                "Tab reaches the Theme Segmented choice and Space changes it"
            );
            assert!(
                changed[1],
                "Tab reaches the Content scale Segmented choice and Space changes it"
            );
            assert!(
                changed[2],
                "Tab reaches a Palette Swatch and Space changes it"
            );
            assert!(
                changed[3],
                "Tab reaches the device picture colour Segmented choice and Space changes it"
            );
            assert!(
                changed[4],
                "Tab reaches the one-earbud badge Toggle and Space changes it"
            );
        });
    }

    fn tray_information(value: &str, translated: &str) -> Setting {
        Setting::Information {
            value: value.to_owned(),
            translated_value: translated.to_owned(),
        }
    }

    fn tray_ambient_mode(value: &str) -> Setting {
        Setting::Select {
            setting: openscq30_lib::settings::Select {
                options: ["NoiseCanceling", "Transparency", "Normal"]
                    .iter()
                    .map(|option| (*option).into())
                    .collect(),
                localized_options: ["Noise canceling", "Transparency", "Normal"]
                    .iter()
                    .map(|label| (*label).to_owned())
                    .collect(),
            },
            value: value.to_owned().into(),
        }
    }

    fn tray_ambient_mode_with_airplane(value: &str) -> Setting {
        let mut setting = tray_ambient_mode(value);
        if let Setting::Select { setting, .. } = &mut setting {
            setting.options.insert(0, "AirplaneMode".into());
            setting
                .localized_options
                .insert(0, "Airplane mode".to_owned());
        }
        setting
    }

    fn tray_settings(ambient: Option<&str>) -> SettingMap {
        let mut settings = SettingMap::from([
            (
                SettingId::BatteryLevelLeft,
                tray_information("99/100", "99%"),
            ),
            (
                SettingId::BatteryLevelRight,
                tray_information("100/100", "100%"),
            ),
            (
                SettingId::CaseBatteryLevel,
                tray_information("10/10", "100%"),
            ),
            (
                SettingId::TwsStatus,
                tray_information("Connected", "Connected"),
            ),
            (SettingId::Ldac, Setting::Toggle { value: true }),
        ]);
        if let Some(ambient) = ambient {
            settings.insert(SettingId::AmbientSoundMode, tray_ambient_mode(ambient));
        }
        settings
    }

    fn tray_snapshot(
        mac_address: MacAddr6,
        model: DeviceModel,
        settings: SettingMap,
    ) -> Box<DeviceSnapshot> {
        Box::new(DeviceSnapshot {
            mac_address,
            model,
            is_demo: true,
            categories: Vec::new(),
            settings,
            presets: Vec::new(),
            last_applied_preset: None,
        })
    }

    #[test]
    fn the_release_tray_panel_follows_the_connection_and_keeps_confirmed_data_stale_through_loss() {
        use crate::app::tray::{
            TrayBatterySlot, TrayPanelAction, TrayPanelBattery, TrayPanelConnection,
            TrayPresetState,
        };

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                assert_eq!(
                    TrayPanelConnection::NoDevice,
                    app.tray_panel_view().connection
                );

                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                let off = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Disconnected, off.connection);
                assert!(off.can_connect);
                assert!(off.accepts(&TrayPanelAction::Connect));
                assert!(off.batteries.is_empty());

                let mut snapshot = tray_snapshot(mac, model, tray_settings(Some("NoiseCanceling")));
                snapshot.presets.push(QuickPreset {
                    name: "Work".into(),
                    fields: vec![QuickPresetField {
                        setting_id: SettingId::Ldac,
                        value: Value::Bool(true),
                        is_enabled: true,
                    }],
                });
                snapshot.last_applied_preset = Some("Work".into());
                app.on_event(Event::Connected(snapshot.clone()));
                let ready = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Ready, ready.connection);
                assert_eq!(crate::view::model_name(model), ready.device_name);
                assert_eq!(crate::view::model_art(model), ready.art);
                assert_eq!(
                    vec![
                        TrayPanelBattery {
                            slot: TrayBatterySlot::Left,
                            percent: Some(99),
                        },
                        TrayPanelBattery {
                            slot: TrayBatterySlot::Right,
                            percent: Some(100),
                        },
                        TrayPanelBattery {
                            slot: TrayBatterySlot::Case,
                            percent: Some(100),
                        },
                    ],
                    ready.batteries
                );
                assert_eq!(
                    vec!["NoiseCanceling", "Transparency", "Normal"],
                    ready
                        .modes
                        .iter()
                        .map(|mode| mode.key.as_str())
                        .collect::<Vec<_>>()
                );
                assert_eq!(Some(0), ready.mode_index);
                assert!(ready.modes.iter().all(|mode| mode.enabled));
                assert_eq!(TrayPresetState::AppliedLast, ready.presets[0].state);
                assert!(ready.presets[0].enabled);
                assert!(!ready.can_connect && !ready.can_retry);
                assert!(ready.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
                assert!(ready.accepts(&TrayPanelAction::ApplyPreset("Work".into())));
                assert!(!ready.accepts(&TrayPanelAction::ChooseMode("AirplaneMode".into())));

                app.on_event(Event::Recovering {
                    mac_address: mac,
                    reason: SessionFailureReason::TransportLost,
                });
                let recovering = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Recovering, recovering.connection);
                assert_eq!(ready.batteries, recovering.batteries);
                assert_eq!(Some(0), recovering.mode_index);
                assert!(recovering.modes.iter().all(|mode| !mode.enabled));
                assert_eq!(
                    TrayPresetState::MatchesCurrent,
                    recovering.presets[0].state,
                    "the stale applied mark is not the last applied mark of a live connection"
                );
                assert!(!recovering.presets[0].enabled);
                assert!(
                    !recovering.accepts(&TrayPanelAction::ChooseMode("Normal".into())),
                    "writes are closed while the link recovers"
                );

                app.on_event(Event::ConnectionLost {
                    mac_address: mac,
                    reason: SessionFailureReason::TransportLost,
                });
                let lost = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Disconnected, lost.connection);
                assert_eq!(
                    ready.batteries, lost.batteries,
                    "the last confirmed values stay visible as stale"
                );
                assert_eq!(Some(0), lost.mode_index);
                assert!(lost.can_connect);
                assert!(lost.accepts(&TrayPanelAction::Connect));
                assert!(!lost.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
                assert!(lost.modes.iter().all(|mode| !mode.enabled));
                assert!(!lost.presets[0].enabled);
                assert_eq!(TrayPresetState::MatchesCurrent, lost.presets[0].state);

                app.on_event(Event::ConnectFailed {
                    mac_address: mac,
                    failure: Failure::NotFound,
                });
                let failed = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Failed, failed.connection);
                assert!(failed.batteries.is_empty());
                assert!(failed.modes.is_empty());
                assert!(failed.can_retry);
                assert!(failed.accepts(&TrayPanelAction::Retry));
                assert!(!failed.accepts(&TrayPanelAction::Connect));
                assert_eq!(crate::view::model_name(model), failed.device_name);

                app.on_event(Event::Connecting(mac));
                let connecting = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Connecting, connecting.connection);
                assert!(connecting.batteries.is_empty());
                assert!(!connecting.can_connect && !connecting.can_retry);
                assert!(!connecting.accepts(&TrayPanelAction::ChooseMode("Normal".into())));

                app.on_event(Event::Connected(snapshot));
                let again = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Ready, again.connection);
                assert_eq!(ready.batteries, again.batteries);
                assert_eq!(TrayPresetState::AppliedLast, again.presets[0].state);
            });
        });
    }

    #[test]
    fn switching_the_release_tray_target_clears_data_and_rejects_previous_target_events() {
        use crate::app::tray::{
            TrayBatterySlot, TrayPanelAction, TrayPanelBattery, TrayPanelConnection,
        };

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac_a = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let mac_b = MacAddr6::new(0, 0, 0, 0, 0, 2);
                let model = DeviceModel::SoundcoreA3954;
                for mac in [mac_a, mac_b] {
                    app.paired.push(PairedDevice {
                        mac_address: mac,
                        model,
                        is_demo: true,
                    });
                }
                app.current = Some(mac_a);
                let mut snapshot_a =
                    tray_snapshot(mac_a, model, tray_settings(Some("NoiseCanceling")));
                snapshot_a.presets.push(QuickPreset {
                    name: "Work".into(),
                    fields: vec![QuickPresetField {
                        setting_id: SettingId::Ldac,
                        value: Value::Bool(true),
                        is_enabled: true,
                    }],
                });
                snapshot_a.last_applied_preset = Some("Work".into());
                app.on_event(Event::Connected(snapshot_a.clone()));
                let before = app.tray_panel_view();
                assert_eq!(1, before.presets.len());
                let request = before
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits the mode");

                // The production connect path selects the second record of the same model; its snapshot has not
                // arrived yet. Without the path's cleanup/epoch the old view would still be shown.
                app.connect(mac_b, false);
                assert_eq!(Some(mac_b), app.current);
                let switching = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Connecting, switching.connection);
                assert_ne!(
                    before.stamp, switching.stamp,
                    "connect opens a new tray action generation"
                );
                assert!(switching.batteries.is_empty());
                assert!(switching.modes.is_empty());
                assert!(switching.presets.is_empty());
                assert!(
                    !switching.still_admits(&request),
                    "an action admitted for the previous record is stale after connect"
                );
                assert_eq!(None, switching.mode_index);
                assert_eq!(crate::view::model_name(model), switching.device_name);
                assert_eq!(crate::view::model_art(model), switching.art);
                assert!(!switching.accepts(&TrayPanelAction::ChooseMode("Normal".into())));

                // A late snapshot of the previous record (same model code) must not repopulate the view.
                app.on_event(Event::Connected(snapshot_a.clone()));
                let late_snapshot = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Connecting, late_snapshot.connection);
                assert!(late_snapshot.batteries.is_empty());

                // A late Connecting event of the old target must not select it again.
                app.on_event(Event::Connecting(mac_a));
                assert_eq!(Some(mac_b), app.current);
                assert_eq!(
                    TrayPanelConnection::Connecting,
                    app.tray_panel_view().connection
                );

                let settings_b = SettingMap::from([
                    (
                        SettingId::BatteryLevelLeft,
                        tray_information("50/100", "50%"),
                    ),
                    (
                        SettingId::TwsStatus,
                        tray_information("Disconnected", "Disconnected"),
                    ),
                    (SettingId::AmbientSoundMode, tray_ambient_mode("Normal")),
                ]);
                let snapshot_b = tray_snapshot(mac_b, model, settings_b);
                app.on_event(Event::Connected(snapshot_b));
                let ready_b = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Ready, ready_b.connection);
                assert_eq!(
                    vec![
                        TrayPanelBattery {
                            slot: TrayBatterySlot::Left,
                            percent: Some(50),
                        },
                        TrayPanelBattery {
                            slot: TrayBatterySlot::Right,
                            percent: None,
                        },
                    ],
                    ready_b.batteries,
                    "the new record's own state, not the previous record's"
                );
                assert_ne!(before.stamp, ready_b.stamp);
                assert!(
                    !ready_b.still_admits(&request),
                    "an action admitted for the previous target is stale after a same-model switch"
                );
                assert!(ready_b.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
            });
        });
    }

    #[test]
    fn the_release_tray_view_does_not_depend_on_the_main_window_being_visible() {
        use crate::app::tray::TrayPanelConnection;

        with_headless_window(|window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                window.hide().expect("the headless window hides");
                let snapshot = tray_snapshot(mac, model, tray_settings(Some("Normal")));
                app.on_event(Event::Connected(snapshot));
                app.render();
                let hidden = app.tray_panel_view();
                assert_eq!(
                    TrayPanelConnection::Ready,
                    hidden.connection,
                    "a hidden main window still receives the confirmed tray state"
                );
                assert_eq!(Some(2), hidden.mode_index);
                assert!(hidden.is_current());
                assert_eq!(3, hidden.batteries.len());
            });
        });
    }

    #[test]
    fn the_release_tray_view_and_its_debug_carry_no_device_identifiers() {
        use crate::app::tray::TrayPanelConnection;

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0x01);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                let snapshot = tray_snapshot(mac, model, tray_settings(Some("Normal")));
                app.on_event(Event::Connected(snapshot));
                let panel = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Ready, panel.connection);
                let debug = format!("{panel:?}");
                assert!(!debug.contains("AA:BB"));
                assert!(!debug.contains("aa:bb"));
                assert!(!debug.contains("170.187"));
                assert_eq!("TrayPanelStamp(..)", format!("{:?}", panel.stamp));
            });
        });
    }

    #[test]
    fn the_release_tray_mode_choice_keeps_the_confirmed_mode_until_a_fresh_snapshot_reports_the_key()
     {
        use crate::app::tray::{TrayPanelAction, TrayPanelConnection, TrayPanelNotice};

        with_headless_window(|window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                app.on_event(Event::Connected(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let view = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Ready, view.connection);
                assert_eq!(Some(0), view.mode_index);
                assert_eq!(
                    vec!["NoiseCanceling", "Transparency", "Normal"],
                    view.modes
                        .iter()
                        .map(|mode| mode.key.as_str())
                        .collect::<Vec<_>>()
                );

                // The mode the device already reports is a no-op: no command leaves the window.
                let no_op = view
                    .admit(TrayPanelAction::ChooseMode("NoiseCanceling".into()))
                    .expect("the live view offers the confirmed mode");
                assert!(app.tray_choose_mode(no_op));
                assert!(app.sent_commands.is_empty());
                let after_noop = app.tray_panel_view();
                assert_eq!(None, after_noop.pending_mode);
                assert_eq!(Some(0), after_noop.mode_index);
                assert_eq!(TrayPanelNotice::None, after_noop.notice);

                // "Normal" is index 2 in the legacy registration order: the stable key resolves to that edit,
                // not to a stored position of the panel view.
                let request = after_noop
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("a live enabled mode is admitted");
                assert!(app.tray_choose_mode(request.clone()));
                assert_eq!(1, app.sent_commands.len());
                match &app.sent_commands[0] {
                    Command::SetSettings(values) => assert_eq!(
                        &vec![(SettingId::AmbientSoundMode, Value::String("Normal".into()))],
                        values,
                        "the write goes through the same ambientSoundMode row edit as the main screen"
                    ),
                    other => panic!("unexpected command for a mode choice: {other:?}"),
                }
                let pending = app.tray_panel_view();
                assert_eq!(Some("Normal".into()), pending.pending_mode);
                assert_eq!(
                    Some(0),
                    pending.mode_index,
                    "the requested value is not the confirmed mode"
                );
                assert_eq!(TrayPanelNotice::None, pending.notice);
                assert!(pending.busy());
                assert!(pending.still_admits(&request));
                assert!(!pending.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())));

                // Only a fresh confirmed snapshot reporting the requested key moves the confirmed mode.
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("Normal")),
                )));
                let confirmed = app.tray_panel_view();
                assert_eq!(None, confirmed.pending_mode);
                assert_eq!(Some(2), confirmed.mode_index);
                assert_eq!(TrayPanelNotice::None, confirmed.notice);
                assert!(!confirmed.busy());
                assert!(app.sent_commands.len() == 1, "confirmation sends no frame");

                // Back to the original mode, again by key, with the main window hidden: the cycle only needs the
                // session and the snapshot.
                window.hide().expect("the headless window hides");
                let request = confirmed
                    .admit(TrayPanelAction::ChooseMode("NoiseCanceling".into()))
                    .expect("the restored mode is offered");
                assert!(app.tray_choose_mode(request));
                assert_eq!(
                    Some("NoiseCanceling".into()),
                    app.tray_panel_view().pending_mode
                );
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let restored = app.tray_panel_view();
                assert_eq!(None, restored.pending_mode);
                assert_eq!(Some(0), restored.mode_index);
                assert_eq!(2, app.sent_commands.len());

                // A change made from the main window's sound-mode row updates the same pull view.
                app.edit("ambientSoundMode", Edit::Option(2));
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("Normal")),
                )));
                let from_window = app.tray_panel_view();
                assert_eq!(Some(2), from_window.mode_index);
                assert_eq!(None, from_window.pending_mode);
                assert_eq!(TrayPanelNotice::None, from_window.notice);
            });
        });
    }

    #[test]
    fn the_release_tray_mode_choice_rejects_stale_actions_and_clears_a_lost_confirmation() {
        use crate::app::tray::{TrayPanelAction, TrayPanelConnection, TrayPanelNotice};
        use openscq30_lib::device::{SettingWriteOutcome, WriteOutcome};

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac_a = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let mac_b = MacAddr6::new(0, 0, 0, 0, 0, 2);
                let model = DeviceModel::SoundcoreA3954;
                for mac in [mac_a, mac_b] {
                    app.paired.push(PairedDevice {
                        mac_address: mac,
                        model,
                        is_demo: true,
                    });
                }
                app.current = Some(mac_a);
                app.on_event(Event::Connected(tray_snapshot(
                    mac_a,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));

                // A write the device did not confirm (a timeout) is not a confirmation: pending clears, the panel
                // shows the failure and the existing Retry may repeat the exact command.
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits the mode");
                assert!(app.tray_choose_mode(request));
                assert_eq!(Some("Normal".into()), app.tray_panel_view().pending_mode);
                assert_eq!(1, app.sent_commands.len());
                let command = Command::SetSettings(vec![(
                    SettingId::AmbientSoundMode,
                    Value::String("Normal".into()),
                )]);
                app.on_event(Event::SettingsNotApplied {
                    command_id: app
                        .tray_mode_pending
                        .as_ref()
                        .expect("the admitted selection is pending")
                        .command_id,
                    command,
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::TimedOut,
                    }],
                });
                let failed = app.tray_panel_view();
                assert_eq!(None, failed.pending_mode);
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, failed.notice);
                assert_eq!(Some(0), failed.mode_index, "a timeout confirms nothing");
                assert!(failed.accepts(&TrayPanelAction::Retry));
                assert_eq!(
                    1,
                    app.sent_commands.len(),
                    "the failure sends no second frame"
                );

                // A new target record: an action admitted for the previous record is stale even for one model and is
                // never sent to the new record; its old pending selection is gone.
                let stale = failed
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits the mode");
                app.connect(mac_b, false);
                let switching = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Connecting, switching.connection);
                assert_eq!(None, switching.pending_mode);
                assert_eq!(TrayPanelNotice::None, switching.notice);
                assert!(!app.tray_choose_mode(stale));
                assert_eq!(
                    1,
                    app.sent_commands.len(),
                    "the stale action sent no command"
                );

                // A pending write followed by a lost link: pending clears with the failure notice, and after the
                // fresh synchronization nothing repeats the lost command.
                app.on_event(Event::Connected(tray_snapshot(
                    mac_b,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let ready_b = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Ready, ready_b.connection);
                let request = ready_b
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the second record's view admits the mode");
                assert!(app.tray_choose_mode(request));
                assert_eq!(2, app.sent_commands.len());
                assert_eq!(Some("Normal".into()), app.tray_panel_view().pending_mode);
                app.on_event(Event::Recovering {
                    mac_address: mac_b,
                    reason: SessionFailureReason::TransportLost,
                });
                let recovering = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Recovering, recovering.connection);
                assert_eq!(None, recovering.pending_mode);
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, recovering.notice);
                assert!(!recovering.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
                assert!(
                    !recovering.accepts(&TrayPanelAction::Retry),
                    "a lost write is not retried behind the user's back"
                );
                app.on_event(Event::Connected(tray_snapshot(
                    mac_b,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let resynchronized = app.tray_panel_view();
                assert_eq!(TrayPanelConnection::Ready, resynchronized.connection);
                assert_eq!(None, resynchronized.pending_mode);
                assert_eq!(
                    Some(0),
                    resynchronized.mode_index,
                    "the fresh snapshot is the confirmed state, not the lost request"
                );
                assert_eq!(
                    2,
                    app.sent_commands.len(),
                    "recovery does not repeat the lost command automatically"
                );
                assert!(resynchronized.accepts(&TrayPanelAction::ChooseMode("Normal".into())));

                // The offered set changed since the view that admitted the action: the key is unknown now, the
                // action is refused before any command and the panel shows the failure.
                let stale_key = resynchronized
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the mode is offered in the current view");
                let mut shortened = tray_settings(Some("NoiseCanceling"));
                if let Some(Setting::Select { setting, .. }) =
                    shortened.get_mut(&SettingId::AmbientSoundMode)
                {
                    setting.options = ["NoiseCanceling", "Transparency"]
                        .iter()
                        .map(|option| (*option).into())
                        .collect();
                    setting.localized_options = ["Noise canceling", "Transparency"]
                        .iter()
                        .map(|label| (*label).to_owned())
                        .collect();
                }
                app.on_event(Event::Changed(tray_snapshot(mac_b, model, shortened)));
                let refused = app.tray_panel_view();
                assert!(!refused.accepts(&TrayPanelAction::ChooseMode("Normal".into())));
                assert!(!app.tray_choose_mode(stale_key));
                assert_eq!(TrayPanelNotice::ModeRejected, app.tray_panel_view().notice);
                assert_eq!(None, app.tray_panel_view().pending_mode);
                assert_eq!(
                    2,
                    app.sent_commands.len(),
                    "the refused action sent no command"
                );
            });
        });
    }

    #[test]
    fn the_release_tray_mode_retry_is_a_fresh_pending_selection_and_only_its_own_failure() {
        use crate::app::tray::{TrayPanelAction, TrayPanelNotice};
        use openscq30_lib::device::{SettingWriteOutcome, WriteOutcome};

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                app.on_event(Event::Connected(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));

                // A failure of another command (an equalizer write from the main window) is not the tray
                // mode's retry: its own failed_command is not the panel's failed selection.
                app.on_event(Event::CommandFailed {
                    command_id: 0,
                    command: Command::SetSettings(vec![(
                        SettingId::VolumeAdjustments,
                        Value::I32(0),
                    )]),
                    failure: Failure::Other("other".into()),
                });
                let foreign = app.tray_panel_view();
                assert!(!foreign.can_retry);
                assert!(!foreign.accepts(&TrayPanelAction::Retry));
                assert!(!app.tray_retry());
                assert_eq!(0, app.sent_commands.len());

                // A tray mode selection the device did not confirm is the panel's own failed selection.
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits the mode");
                assert!(app.tray_choose_mode(request));
                app.on_event(Event::SettingsNotApplied {
                    command_id: app
                        .tray_mode_pending
                        .as_ref()
                        .expect("the admitted selection is pending")
                        .command_id,
                    command: Command::SetSettings(vec![(
                        SettingId::AmbientSoundMode,
                        Value::String("Normal".into()),
                    )]),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::TimedOut,
                    }],
                });
                let failed = app.tray_panel_view();
                assert_eq!(None, failed.pending_mode);
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, failed.notice);
                assert!(failed.can_retry);
                assert!(failed.accepts(&TrayPanelAction::Retry));
                assert_eq!(1, app.sent_commands.len());

                // Another command's later failure does not replace the tray panel's own failed key.
                app.on_event(Event::CommandFailed {
                    command_id: 0,
                    command: Command::SetSettings(vec![(
                        SettingId::VolumeAdjustments,
                        Value::I32(0),
                    )]),
                    failure: Failure::Other("other".into()),
                });
                let still = app.tray_panel_view();
                assert!(
                    still.can_retry,
                    "the tray mode retry survives another command's failure"
                );
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, still.notice);
                assert_eq!(1, app.sent_commands.len());

                // The panel's Retry is a fresh pending selection of its own key: notice clears, busy is true,
                // another mode cannot start, and a repeated Retry sends nothing.
                assert!(app.tray_retry());
                let retried = app.tray_panel_view();
                assert_eq!(Some("Normal".into()), retried.pending_mode);
                assert!(retried.busy());
                assert_eq!(TrayPanelNotice::None, retried.notice);
                assert!(!retried.can_retry);
                assert!(!retried.accepts(&TrayPanelAction::ChooseMode("NoiseCanceling".into())));
                assert!(!retried.accepts(&TrayPanelAction::Retry));
                assert!(
                    !app.tray_retry(),
                    "a repeated Retry sends nothing while pending"
                );
                assert_eq!(
                    2,
                    app.sent_commands.len(),
                    "the retry sent exactly one more mode command"
                );
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("Normal")),
                )));
                let confirmed = app.tray_panel_view();
                assert_eq!(None, confirmed.pending_mode);
                assert_eq!(Some(2), confirmed.mode_index);
                assert_eq!(TrayPanelNotice::None, confirmed.notice);
                assert!(!confirmed.can_retry);
                assert!(!confirmed.accepts(&TrayPanelAction::Retry));
                assert_eq!(2, app.sent_commands.len());

                // The window's banner Retry for the tray mode's own failed command goes through the same tray
                // handler: it restores pending/busy and clears the notice instead of resending beside the panel.
                let request = confirmed
                    .admit(TrayPanelAction::ChooseMode("NoiseCanceling".into()))
                    .expect("the restored mode is offered");
                assert!(app.tray_choose_mode(request));
                app.on_event(Event::SettingsNotApplied {
                    command_id: app
                        .tray_mode_pending
                        .as_ref()
                        .expect("the admitted selection is pending")
                        .command_id,
                    command: Command::SetSettings(vec![(
                        SettingId::AmbientSoundMode,
                        Value::String("NoiseCanceling".into()),
                    )]),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::TimedOut,
                    }],
                });
                assert!(app.tray_panel_view().can_retry);
                app.retry();
                let via_banner = app.tray_panel_view();
                assert_eq!(Some("NoiseCanceling".into()), via_banner.pending_mode);
                assert!(via_banner.busy());
                assert_eq!(TrayPanelNotice::None, via_banner.notice);
                assert_eq!(4, app.sent_commands.len());
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                assert_eq!(Some(0), app.tray_panel_view().mode_index);
                assert_eq!(None, app.tray_panel_view().pending_mode);
                assert_eq!(4, app.sent_commands.len());
            });
        });
    }
    #[test]
    fn the_release_tray_notice_slot_follows_the_later_of_a_mode_and_a_preset_result() {
        use crate::app::tray::{
            TrayPanelAction, TrayPanelNotice, TrayPanelNoticeOwner, TrayPresetField,
            TrayPresetState, TrayPresetStopReason,
        };
        use openscq30_lib::device::{SettingWriteOutcome, WriteOutcome};

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                let mut snapshot = tray_snapshot(mac, model, tray_settings(Some("NoiseCanceling")));
                snapshot.presets.push(QuickPreset {
                    name: "Work".into(),
                    fields: vec![
                        QuickPresetField {
                            setting_id: SettingId::AmbientSoundMode,
                            value: Value::String("Normal".into()),
                            is_enabled: true,
                        },
                        QuickPresetField {
                            setting_id: SettingId::WearingDetection,
                            value: Value::Bool(true),
                            is_enabled: true,
                        },
                    ],
                });
                app.on_event(Event::Connected(snapshot.clone()));

                // The device confirms the mode and rejects the wearing-detection field of "Work".
                let incomplete = || Event::PresetIncomplete {
                    mac_address: mac,
                    name: "Work".into(),
                    outcomes: vec![
                        SettingWriteOutcome {
                            setting_id: SettingId::AmbientSoundMode,
                            outcome: WriteOutcome::Applied {
                                observed: Value::String("Normal".into()),
                            },
                        },
                        SettingWriteOutcome {
                            setting_id: SettingId::WearingDetection,
                            outcome: WriteOutcome::Rejected {
                                observed: Some(Value::Bool(false)),
                            },
                        },
                    ],
                    may_have_written: false,
                };
                let mode_failure =
                    |mode: &'static str, command_id: u64| Event::SettingsNotApplied {
                        command_id,
                        command: Command::SetSettings(vec![(
                            SettingId::AmbientSoundMode,
                            Value::String(mode.into()),
                        )]),
                        outcomes: vec![SettingWriteOutcome {
                            setting_id: SettingId::AmbientSoundMode,
                            outcome: WriteOutcome::TimedOut,
                        }],
                    };

                // 1. A partial preset owns the notice.
                assert!(app.tray_apply_preset("Work"));
                let begun = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::None, begun.notice);
                assert_eq!(Some("Work".into()), begun.pending_preset);
                app.on_event(incomplete());
                let partial = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::PartialPreset, partial.notice);
                assert_eq!(Some(TrayPanelNoticeOwner::Preset), partial.notice_owner);
                assert!(partial.preset_notice().is_some());
                assert_eq!(
                    vec![TrayPresetField::new(SettingId::AmbientSoundMode)],
                    partial.preset_result.as_ref().unwrap().confirmed_fields
                );
                assert_eq!(
                    Some(TrayPresetField::new(SettingId::WearingDetection)),
                    partial.preset_result.as_ref().unwrap().unconfirmed_field
                );
                assert_eq!(
                    TrayPresetStopReason::NotConfirmed,
                    partial.preset_result.as_ref().unwrap().reason
                );
                assert!(
                    partial
                        .presets
                        .iter()
                        .all(|preset| preset.state != TrayPresetState::AppliedLast),
                    "a partial application is not the applied mark"
                );
                assert!(!partial.can_retry);
                let after_partial = partial.notice_sequence;

                // 2. A partial preset followed by a failed mode: the later mode notice owns the slot and the
                // panel offers Retry for its own failed mode, not for the preset result.
                let request = partial
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits the mode");
                assert!(app.tray_choose_mode(request));
                let mode_pending = app.tray_panel_view();
                assert_eq!(Some("Normal".into()), mode_pending.pending_mode);
                assert_eq!(TrayPanelNotice::None, mode_pending.notice);
                assert_eq!(None, mode_pending.notice_owner);
                assert!(
                    mode_pending.preset_notice().is_none(),
                    "the new mode selection cleared the older preset notice"
                );
                assert!(mode_pending.preset_result.is_some());
                assert!(mode_pending.notice_sequence > after_partial);

                let command_id = app
                    .tray_mode_pending
                    .as_ref()
                    .expect("the admitted selection is pending")
                    .command_id;
                app.on_event(mode_failure("Normal", command_id));
                let mode_failed = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, mode_failed.notice);
                assert_eq!(Some(TrayPanelNoticeOwner::Mode), mode_failed.notice_owner);
                assert!(
                    mode_failed.preset_notice().is_none(),
                    "a later mode notice masks the older preset detail"
                );
                assert!(mode_failed.preset_result.is_some());
                assert!(mode_failed.can_retry);
                assert!(mode_failed.accepts(&TrayPanelAction::Retry));
                assert!(mode_failed.notice_sequence > mode_pending.notice_sequence);
                let after_mode_failure = mode_failed.notice_sequence;

                // 3. A failed mode followed by a partial preset: the later preset result owns the slot, and Retry
                // is not offered for the mode whose notice it replaced.
                assert!(app.tray_apply_preset("Work"));
                let preset_pending = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::None, preset_pending.notice);
                assert_eq!(None, preset_pending.notice_owner);
                assert!(preset_pending.notice_sequence > after_mode_failure);
                assert!(!preset_pending.can_retry);
                app.on_event(incomplete());
                let partial_again = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::PartialPreset, partial_again.notice);
                assert_eq!(
                    Some(TrayPanelNoticeOwner::Preset),
                    partial_again.notice_owner
                );
                assert!(partial_again.preset_notice().is_some());
                assert!(
                    !partial_again.can_retry,
                    "a preset result never offers the mode's Retry"
                );
                assert!(!partial_again.accepts(&TrayPanelAction::Retry));
                assert!(
                    !app.tray_retry(),
                    "the mode failure masked by the preset result is not retried through the panel's Retry"
                );
                assert!(partial_again.notice_sequence > preset_pending.notice_sequence);
                let after_second_preset = partial_again.notice_sequence;

                // 4. A successful mode choice clears the older preset notice, and the stored preset detail does
                // not come back after it was replaced.
                let request = partial_again
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits the mode");
                assert!(app.tray_choose_mode(request));
                let mut normal = (*snapshot).clone();
                normal.settings = tray_settings(Some("Normal"));
                app.on_event(Event::Changed(Box::new(normal)));
                let mode_confirmed = app.tray_panel_view();
                assert_eq!(None, mode_confirmed.pending_mode);
                assert_eq!(Some(2), mode_confirmed.mode_index);
                assert_eq!(TrayPanelNotice::None, mode_confirmed.notice);
                assert_eq!(None, mode_confirmed.notice_owner);
                assert!(
                    mode_confirmed.preset_notice().is_none(),
                    "the cleared preset detail does not resurface"
                );
                assert!(mode_confirmed.preset_result.is_some());
                assert!(mode_confirmed.notice_sequence > after_second_preset);
                assert!(!mode_confirmed.can_retry);
                assert!(!app.tray_retry());
                let after_mode_success = mode_confirmed.notice_sequence;

                // 5. A successful preset clears the older mode failure; the earlier mode's Retry is gone too.
                let request = mode_confirmed
                    .admit(TrayPanelAction::ChooseMode("NoiseCanceling".into()))
                    .expect("the ready view admits the mode");
                assert!(app.tray_choose_mode(request));
                let command_id = app
                    .tray_mode_pending
                    .as_ref()
                    .expect("the admitted selection is pending")
                    .command_id;
                app.on_event(mode_failure("NoiseCanceling", command_id));
                let mode_failed = app.tray_panel_view();
                assert_eq!(Some(TrayPanelNoticeOwner::Mode), mode_failed.notice_owner);
                assert!(mode_failed.can_retry);
                assert!(mode_failed.notice_sequence > after_mode_success);
                let after_later_mode_failure = mode_failed.notice_sequence;

                assert!(app.tray_apply_preset("Work"));
                assert!(app.tray_panel_view().notice_sequence > after_later_mode_failure);
                app.on_event(Event::PresetApplied {
                    mac_address: mac,
                    name: "Work".into(),
                });
                let preset_applied = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::None, preset_applied.notice);
                assert_eq!(None, preset_applied.notice_owner);
                assert!(
                    preset_applied.preset_result.is_none(),
                    "a successful preset clears its own stored detail"
                );
                assert!(
                    !preset_applied.can_retry,
                    "a preset success also masks the earlier failed mode's Retry"
                );
                assert!(!preset_applied.accepts(&TrayPanelAction::Retry));
                assert!(!app.tray_retry());
                assert!(preset_applied.notice_sequence > after_later_mode_failure);
            });
        });
    }

    /// W7 (#445): the release window's left click uses the same panel host; a platform error or an unhosted tray
    /// falls back to opening the main window.
    #[cfg(target_os = "windows")]
    #[test]
    fn the_release_tray_panel_toggle_uses_the_one_host_and_falls_back_to_the_main_window() {
        with_headless_window_at(|window, _events, _| {
            let (host, surface, _, _) = crate::app::tray_panel_host::test_support::headless_host();
            with_app(|app| {
                app.tray_panel = Some(host);
                app.tray_hosted_override = Some(true);
                app.render();
            });
            with_app(App::toggle_tray_panel);
            assert_eq!(1, surface.toggles());
            assert!(surface.is_fake_open(), "the first click shows the panel");
            with_app(App::toggle_tray_panel);
            assert_eq!(2, surface.toggles());
            assert!(!surface.is_fake_open(), "the repeated click hides it");

            surface.fail_next_toggle();
            with_app(App::toggle_tray_panel);
            assert!(
                window.window().is_visible(),
                "a panel error falls back to the main window"
            );
            with_app(|app| {
                assert!(
                    app.tray_panel.is_some(),
                    "the same host stays for the next click after a failed show"
                );
            });
        });
    }

    /// W7 (#445): the panel's callbacks route through W5/W6 admission from a fresh view; disabled, busy or
    /// unknown keys send nothing; Retry reaches only the failed mode; Open and Quit reach the app lifecycle.
    #[test]
    fn the_release_tray_panel_actions_are_admitted_from_a_fresh_view_and_reach_existing_paths() {
        use crate::app::tray::{TrayPanelAction, TrayPanelNotice};
        use openscq30_lib::{
            device::{SettingWriteOutcome, WriteOutcome},
            settings::Value,
        };

        with_headless_window_at(|window, _events, _| {
            let (host, surface) = crate::app::tray_panel_host::test_support::headless_host_with(
                Box::new(|action| with_app(|app| app.on_tray_panel_action(action))),
                Box::new(|| with_app(App::show_main_window)),
            );
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                let mut snapshot = tray_snapshot(mac, model, tray_settings(Some("NoiseCanceling")));
                snapshot.presets.push(QuickPreset {
                    name: "Work".into(),
                    fields: vec![QuickPresetField {
                        setting_id: SettingId::AmbientSoundMode,
                        value: Value::String("Normal".into()),
                        is_enabled: true,
                    }],
                });
                app.tray_panel = Some(host);
                app.tray_hosted_override = Some(true);
                app.on_event(Event::Connected(snapshot.clone()));
                app.render();

                let before = app.sent_commands.len();
                app.on_tray_panel_action(TrayPanelAction::ChooseMode("NoSuchMode".into()));
                assert_eq!(
                    before,
                    app.sent_commands.len(),
                    "an unknown key sends nothing"
                );

                app.on_tray_panel_action(TrayPanelAction::ChooseMode("Normal".into()));
                assert_eq!(Some("Normal".into()), app.tray_panel_view().pending_mode);
                assert_eq!(before + 1, app.sent_commands.len());
                {
                    let panel = app.tray_panel.as_ref().unwrap().panel();
                    assert_eq!("Normal", panel.get_pending_mode().as_str());
                    assert!(panel.get_busy());
                }

                // A busy view admits no second mode or preset write; a preset is not applied by an unknown name.
                app.on_tray_panel_action(TrayPanelAction::ChooseMode("NoiseCanceling".into()));
                app.on_tray_panel_action(TrayPanelAction::ApplyPreset("Work".into()));
                app.on_tray_panel_action(TrayPanelAction::ApplyPreset("Missing".into()));
                assert_eq!(before + 1, app.sent_commands.len());

                // The failed mode owns the notice and can_retry; the panel's Retry repeats that mode only.
                app.on_event(Event::SettingsNotApplied {
                    command_id: app
                        .tray_mode_pending
                        .as_ref()
                        .expect("the admitted selection is pending")
                        .command_id,
                    command: Command::SetSettings(vec![(
                        SettingId::AmbientSoundMode,
                        Value::String("Normal".into()),
                    )]),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::TimedOut,
                    }],
                });
                let failed = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, failed.notice);
                assert!(failed.can_retry);
                app.on_tray_panel_action(TrayPanelAction::Retry);
                assert_eq!(Some("Normal".into()), app.tray_panel_view().pending_mode);
                assert_eq!(before + 2, app.sent_commands.len());

                let mut confirmed = (*snapshot).clone();
                confirmed.settings = tray_settings(Some("Normal"));
                app.on_event(Event::Changed(Box::new(confirmed)));
                assert_eq!(None, app.tray_panel_view().pending_mode);

                let before_preset = app.sent_commands.len();
                app.on_tray_panel_action(TrayPanelAction::ApplyPreset("Work".into()));
                assert_eq!(Some("Work".into()), app.tray_panel_view().pending_preset);
                assert_eq!(before_preset + 1, app.sent_commands.len());
                {
                    let panel = app.tray_panel.as_ref().unwrap().panel();
                    assert_eq!("Work", panel.get_pending_preset().as_str());
                }
                app.on_tray_panel_action(TrayPanelAction::ApplyPreset("Work".into()));
                app.on_tray_panel_action(TrayPanelAction::ChooseMode("Normal".into()));
                assert_eq!(
                    before_preset + 1,
                    app.sent_commands.len(),
                    "the busy view admits no second command"
                );
            });

            // Invoke the wrapper's user callbacks outside the app borrow, as Slint does.
            let panel = {
                let mut panel = None;
                with_app(|app| panel = app.tray_panel.as_ref().map(|host| host.panel()));
                panel.expect("the release window keeps its panel host")
            };
            panel.invoke_open();
            assert!(
                window.window().is_visible(),
                "the panel's Open restores the main window"
            );
            assert!(!surface.is_fake_open(), "Open hides the panel first");
            panel.invoke_quit();
            with_app(|app| {
                assert!(app.tray_panel.is_none(), "Quit releases the panel host");
            });
        });
    }

    /// R2-P1: W2's direct show confirms its placement synchronously inside `toggle_at_cursor`, while the click
    /// callback still borrows the app. A width-clamped confirmation must hide the panel and open the main window
    /// from that same borrow, not re-enter `with_app` and be ignored as a nested call.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_synchronous_width_clamp_during_the_click_opens_the_release_main_window() {
        use crate::tray_window::{TrayPlacement, TrayPoint, TraySize};

        with_headless_window_at(|window, _events, _| {
            let (host, surface) = crate::app::tray_panel_host::test_support::headless_host_with(
                Box::new(|action| with_app(|app| app.on_tray_panel_action(action))),
                Box::new(|| with_app(App::show_main_window)),
            );
            with_app(|app| {
                app.tray_panel = Some(host);
                app.tray_hosted_override = Some(true);
                app.render();
            });
            let narrow = TrayPlacement {
                position: TrayPoint::new(0, 0),
                size: TraySize::new(300, 400),
                size_clamped: true,
                dpi: 96,
            };
            surface.set_sync_placement(Some(narrow));
            with_app(App::toggle_tray_panel);
            assert!(
                window.window().is_visible(),
                "the synchronous width clamp opens the main window from inside the click borrow"
            );
            assert!(!surface.is_fake_open(), "the width-clamped panel is hidden");
        });
    }

    /// P3(d): the real fallback closure of the release host opens the main window after a W2 layout failure.
    #[test]
    fn a_layout_failure_through_the_release_host_fallback_opens_the_main_window() {
        with_headless_window_at(|window, _events, _| {
            let (host, _surface) = crate::app::tray_panel_host::test_support::headless_host_with(
                Box::new(|action| with_app(|app| app.on_tray_panel_action(action))),
                Box::new(|| with_app(App::show_main_window)),
            );
            let host_for_test = host.clone();
            with_app(|app| {
                app.tray_panel = Some(host);
                app.tray_hosted_override = Some(true);
                app.render();
            });
            host_for_test.handle_hidden(crate::tray_window::TrayHideReason::LayoutFailed);
            assert!(
                window.window().is_visible(),
                "LayoutFailed reaches the app's main-window fallback"
            );
        });
    }

    /// R2-P2: a main window hidden into the tray is restored by the panel's Open button and by a second launch while
    /// the panel is open; both close the panel and open no command/session.
    #[test]
    fn open_and_a_second_launch_restore_a_release_window_hidden_to_the_tray() {
        with_headless_window_at(|window, _events, _| {
            let (host, surface) = crate::app::tray_panel_host::test_support::headless_host_with(
                Box::new(|action| with_app(|app| app.on_tray_panel_action(action))),
                Box::new(|| with_app(App::show_main_window)),
            );
            let host_for_test = host.clone();
            with_app(|app| {
                app.tray_panel = Some(host);
                app.tray_hosted_override = Some(true);
                app.render();
            });
            window.show().expect("the main window shows");
            assert!(window.window().is_visible());
            let mut commands_before = 0;
            with_app(|app| commands_before = app.sent_commands.len());

            // The user closed the main window into the tray; the panel is then opened from the tray icon.
            window
                .window()
                .hide()
                .expect("the main window hides into the tray");
            assert!(!window.window().is_visible());
            let _ = host_for_test
                .toggle_at_cursor()
                .expect("the fake panel shows");
            assert!(surface.is_fake_open());
            let panel = {
                let mut panel = None;
                with_app(|app| panel = app.tray_panel.as_ref().map(|host| host.panel()));
                panel.expect("the release window keeps its panel host")
            };
            panel.invoke_open();
            assert!(
                window.window().is_visible(),
                "the panel's Open button restores the hidden main window"
            );
            assert!(!surface.is_fake_open(), "Open hides the panel first");

            // The main window is hidden into the tray again while the panel is open; a second launch restores it.
            window
                .window()
                .hide()
                .expect("the main window hides into the tray again");
            assert!(!window.window().is_visible());
            let _ = host_for_test
                .toggle_at_cursor()
                .expect("the fake panel shows");
            assert!(surface.is_fake_open());
            crate::app::show_from_elsewhere();
            assert!(
                !surface.is_fake_open(),
                "the second launch closes the panel"
            );
            assert!(
                window.window().is_visible(),
                "the second launch restores the main window"
            );
            let mut commands_after = 0;
            with_app(|app| commands_after = app.sent_commands.len());
            assert_eq!(
                commands_before, commands_after,
                "restoring the window sends no new command or session action"
            );
        });
    }

    /// P3(c): switching the target keeps the already created host and republishes the new model into it.
    #[test]
    fn switching_the_target_reuses_the_release_panel_host_and_republishes_it() {
        with_headless_window_at(|_window, _events, _| {
            let (host, _surface) = crate::app::tray_panel_host::test_support::headless_host_with(
                Box::new(|action| with_app(|app| app.on_tray_panel_action(action))),
                Box::new(|| with_app(App::show_main_window)),
            );
            let host_for_test = host.clone();
            let mut initial = None;
            with_app(|app| {
                let first = MacAddr6::new(0, 0, 0, 0, 0, 1);
                app.paired.push(PairedDevice {
                    mac_address: first,
                    model: DeviceModel::SoundcoreA3954,
                    is_demo: true,
                });
                app.paired.push(PairedDevice {
                    mac_address: MacAddr6::new(0, 0, 0, 0, 0, 2),
                    model: DeviceModel::SoundcoreA3062,
                    is_demo: true,
                });
                app.current = Some(first);
                app.tray_panel = Some(host);
                app.tray_hosted_override = Some(true);
                app.on_event(Event::Connected(tray_snapshot(
                    first,
                    DeviceModel::SoundcoreA3954,
                    tray_settings(Some("NoiseCanceling")),
                )));
                initial = app
                    .tray_panel
                    .as_ref()
                    .map(|host| host.panel().get_device_name().to_string());
            });
            assert_eq!(
                Some(crate::view::model_name(DeviceModel::SoundcoreA3954)),
                initial
            );

            let mut same_host = false;
            let mut name = None;
            with_app(|app| {
                let second = MacAddr6::new(0, 0, 0, 0, 0, 2);
                app.current = Some(second);
                app.on_event(Event::Connected(tray_snapshot(
                    second,
                    DeviceModel::SoundcoreA3062,
                    tray_settings(Some("Normal")),
                )));
                same_host = app
                    .tray_panel
                    .as_ref()
                    .is_some_and(|host| host.same_host(&host_for_test));
                name = app
                    .tray_panel
                    .as_ref()
                    .map(|host| host.panel().get_device_name().to_string());
            });
            assert!(same_host, "the existing panel host is reused");
            assert_eq!(
                Some(crate::view::model_name(DeviceModel::SoundcoreA3062)),
                name
            );
        });
    }

    /// S1/S5 and Spec Q2: the release native menu resolves its index through the published key snapshot, admits
    /// through W5/W6 from a fresh view, hides modes and disables presets while busy, and sends no command then.
    #[test]
    fn the_release_native_menu_actions_use_published_keys_and_respect_busy() {
        use crate::app::tray::tray_menu_view;
        use openscq30_lib::settings::Value;

        with_headless_window_at(|_window, _events, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                let mut snapshot = tray_snapshot(mac, model, tray_settings(Some("NoiseCanceling")));
                snapshot.presets.push(QuickPreset {
                    name: "Work".into(),
                    fields: vec![QuickPresetField {
                        setting_id: SettingId::AmbientSoundMode,
                        value: Value::String("Normal".into()),
                        is_enabled: true,
                    }],
                });
                app.tray_hosted_override = Some(true);
                app.on_event(Event::Connected(snapshot.clone()));
                app.render();

                let view = app.tray_panel_view();
                let expected: Vec<String> = view
                    .modes
                    .iter()
                    .filter(|mode| mode.enabled)
                    .map(|mode| mode.key.clone())
                    .collect();
                assert_eq!(expected, *app.tray_menu_modes.borrow());
                assert_ne!(Some("Normal"), expected.first().map(String::as_str));

                // The old menu's index 0 is resolved through its own key snapshot to "Normal"; a fresh-list lookup
                // would pick the confirmed first mode instead.
                *app.tray_menu_modes.borrow_mut() = vec!["Normal".to_owned()];
                app.tray_menu_choose_mode(0);
                assert_eq!(Some("Normal".into()), app.tray_panel_view().pending_mode);
                assert!(
                    app.tray_menu_modes.borrow().is_empty(),
                    "busy hides menu modes"
                );
                let menu = tray_menu_view(&app.tray_panel_view(), true);
                assert!(menu.modes.is_empty());
                assert!(menu.presets.iter().all(|preset| !preset.enabled));

                let after_choose = app.sent_commands.len();
                app.tray_menu_choose_mode(0);
                app.tray_menu_apply_preset("Work");
                app.tray_menu_set_ldac(true);
                app.tray_menu_connect();
                assert_eq!(
                    after_choose,
                    app.sent_commands.len(),
                    "busy/disabled menu actions send no command"
                );

                let mut confirmed = (*snapshot).clone();
                confirmed.settings = tray_settings(Some("Normal"));
                app.on_event(Event::Changed(Box::new(confirmed)));
                assert_eq!(None, app.tray_panel_view().pending_mode);
                assert!(
                    !app.tray_menu_modes.borrow().is_empty(),
                    "the menu modes return after the confirmation"
                );

                let before_preset = app.sent_commands.len();
                app.tray_menu_apply_preset("Work");
                assert_eq!(Some("Work".into()), app.tray_panel_view().pending_preset);
                assert_eq!(before_preset + 1, app.sent_commands.len());
                let before_missing = app.sent_commands.len();
                app.tray_menu_apply_preset("Missing");
                assert_eq!(before_missing, app.sent_commands.len());
            });
        });
    }

    /// The optional tray Airplane Mode switch hides that mode from the release panel and menu, remaps the confirmed
    /// index by key, refuses stale AirplaneMode clicks before admission, and returns the tile live when switched on.
    #[test]
    fn the_optional_tray_airplane_mode_hides_and_returns_live_in_panel_and_menu() {
        use crate::app::tray::{TrayPanelAction, TrayPanelRequest, tray_menu_view};

        with_headless_window_at(|_window, _events, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                app.config.settings.tray_items.airplane_mode = true;
                app.tray_hosted_override = Some(true);
                let mut settings = tray_settings(None);
                settings.insert(
                    SettingId::AmbientSoundMode,
                    tray_ambient_mode_with_airplane("Normal"),
                );
                let snapshot = tray_snapshot(mac, model, settings);
                app.on_event(Event::Connected(snapshot.clone()));
                app.render();

                let shown = app.tray_panel_view();
                assert_eq!(
                    vec!["AirplaneMode", "NoiseCanceling", "Transparency", "Normal"],
                    shown
                        .modes
                        .iter()
                        .map(|mode| mode.key.as_str())
                        .collect::<Vec<_>>()
                );
                assert_eq!(Some(3), shown.mode_index, "Normal is confirmed");
                assert_eq!(
                    vec!["AirplaneMode", "NoiseCanceling", "Transparency", "Normal"],
                    app.tray_menu_modes.borrow().clone(),
                    "the native menu publishes the same four modes"
                );
                assert!(shown.accepts(&TrayPanelAction::ChooseMode("AirplaneMode".into())));
                assert!(
                    tray_menu_view(&shown, true)
                        .modes
                        .iter()
                        .any(|mode| mode.key == "AirplaneMode")
                );

                // Switch the tray composition off without restarting: the mode leaves both surfaces and Normal's
                // index shifts from 3 to 2 (remapped by key, not by list position).
                app.config.settings.tray_items.airplane_mode = false;
                app.render();
                let hidden = app.tray_panel_view();
                assert_eq!(
                    vec!["NoiseCanceling", "Transparency", "Normal"],
                    hidden
                        .modes
                        .iter()
                        .map(|mode| mode.key.as_str())
                        .collect::<Vec<_>>()
                );
                assert_eq!(Some(2), hidden.mode_index);
                assert_eq!(
                    vec!["NoiseCanceling", "Transparency", "Normal"],
                    app.tray_menu_modes.borrow().clone()
                );
                assert!(!hidden.accepts(&TrayPanelAction::ChooseMode("AirplaneMode".into())));
                assert!(
                    !tray_menu_view(&hidden, false)
                        .modes
                        .iter()
                        .any(|mode| mode.key == "AirplaneMode")
                );

                // A stale panel request that names the hidden key is refused before a command with no pending mode.
                let before = app.sent_commands.len();
                let stale = TrayPanelRequest {
                    action: TrayPanelAction::ChooseMode("AirplaneMode".into()),
                    stamp: hidden.stamp,
                    preset_revision: 0,
                };
                assert!(!app.tray_choose_mode(stale));
                assert_eq!(None, app.tray_panel_view().pending_mode);
                assert_eq!(before, app.sent_commands.len());
                // A stale menu key snapshot cannot admit the hidden mode either.
                *app.tray_menu_modes.borrow_mut() = vec!["AirplaneMode".to_owned()];
                app.tray_menu_choose_mode(0);
                assert_eq!(None, app.tray_panel_view().pending_mode);
                assert_eq!(before, app.sent_commands.len());
                assert!(
                    !app.tray_menu_modes
                        .borrow()
                        .contains(&"AirplaneMode".to_owned())
                );

                // If the confirmed mode itself is the hidden one, the index is unknown while hidden and returns
                // with the original position when the tile is shown again.
                let mut airplane_snapshot = (*snapshot).clone();
                let mut airplane_settings = tray_settings(None);
                airplane_settings.insert(
                    SettingId::AmbientSoundMode,
                    tray_ambient_mode_with_airplane("AirplaneMode"),
                );
                airplane_snapshot.settings = airplane_settings;
                app.on_event(Event::Changed(Box::new(airplane_snapshot)));
                app.render();
                let hidden_selected = app.tray_panel_view();
                assert_eq!(None, hidden_selected.mode_index);
                assert!(
                    !hidden_selected
                        .modes
                        .iter()
                        .any(|mode| mode.key == "AirplaneMode")
                );

                app.config.settings.tray_items.airplane_mode = true;
                app.render();
                let returned = app.tray_panel_view();
                assert_eq!(Some(0), returned.mode_index);
                assert!(returned.modes.iter().any(|mode| mode.key == "AirplaneMode"));
                assert!(
                    app.tray_menu_modes
                        .borrow()
                        .contains(&"AirplaneMode".to_owned())
                );
                assert!(returned.accepts(&TrayPanelAction::ChooseMode("AirplaneMode".into())));
            });
        });
    }

    /// S1: a main-window mode write (Normal) whose snapshot and failure arrive while the tray's Transparency
    /// selection is pending must not settle or clear that pending selection. Its own snapshot still confirms it.
    #[test]
    fn a_main_window_mode_result_does_not_settle_the_trays_pending_mode() {
        use crate::app::tray::{TrayPanelAction, TrayPanelNotice};
        use openscq30_lib::device::{SettingWriteOutcome, WriteOutcome};

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                app.on_event(Event::Connected(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let mode_command = |key: &'static str| {
                    Command::SetSettings(vec![(
                        SettingId::AmbientSoundMode,
                        Value::String(key.into()),
                    )])
                };
                let rejected = || {
                    vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::Rejected {
                            observed: Some(Value::String("NoiseCanceling".into())),
                        },
                    }]
                };

                // The main window asks for Normal; before its answer the tray selects Transparency.
                app.edit("ambientSoundMode", Edit::Option(2));
                assert_eq!(1, app.sent_commands.len());
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Transparency".into()))
                    .expect("the ready view admits Transparency");
                assert!(app.tray_choose_mode(request));
                assert_eq!(2, app.sent_commands.len());
                assert_eq!(
                    Some("Transparency".into()),
                    app.tray_panel_view().pending_mode
                );

                // The main write's intermediate snapshot reports Normal; the tray's Transparency stays pending.
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("Normal")),
                )));
                let intermediate = app.tray_panel_view();
                assert_eq!(Some("Transparency".into()), intermediate.pending_mode);
                assert!(intermediate.busy());
                assert_eq!(TrayPanelNotice::None, intermediate.notice);
                assert!(!intermediate.can_retry);
                assert_eq!(2, app.sent_commands.len());

                // The main write's own failure (a refusal before any frame) is not the tray request's result.
                app.on_event(Event::SettingsNotApplied {
                    command_id: 0,
                    command: mode_command("Normal"),
                    outcomes: rejected(),
                });
                let after_foreign_failure = app.tray_panel_view();
                assert_eq!(
                    Some("Transparency".into()),
                    after_foreign_failure.pending_mode
                );
                assert!(after_foreign_failure.busy());
                assert_eq!(TrayPanelNotice::None, after_foreign_failure.notice);
                assert!(!after_foreign_failure.can_retry);
                assert_eq!(
                    2,
                    app.sent_commands.len(),
                    "the foreign failure sends no second command or retry"
                );

                // The tray request's own confirmed snapshot still settles it as a success.
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("Transparency")),
                )));
                let confirmed = app.tray_panel_view();
                assert_eq!(None, confirmed.pending_mode);
                assert_eq!(Some(1), confirmed.mode_index);
                assert_eq!(TrayPanelNotice::None, confirmed.notice);
                assert!(!confirmed.busy());
                assert_eq!(2, app.sent_commands.len());

                // The same holds when the main write fails with an error event instead of typed outcomes.
                app.edit("ambientSoundMode", Edit::Option(2));
                assert_eq!(3, app.sent_commands.len());
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("NoiseCanceling".into()))
                    .expect("the ready view admits NoiseCanceling");
                assert!(app.tray_choose_mode(request));
                assert_eq!(4, app.sent_commands.len());
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("Normal")),
                )));
                app.on_event(Event::CommandFailed {
                    command_id: 0,
                    command: mode_command("Normal"),
                    failure: Failure::Other("device rejected".into()),
                });
                let after_foreign_command_failed = app.tray_panel_view();
                assert_eq!(
                    Some("NoiseCanceling".into()),
                    after_foreign_command_failed.pending_mode
                );
                assert!(after_foreign_command_failed.busy());
                assert_eq!(TrayPanelNotice::None, after_foreign_command_failed.notice);
                assert_eq!(4, app.sent_commands.len());
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let confirmed = app.tray_panel_view();
                assert_eq!(None, confirmed.pending_mode);
                assert_eq!(Some(0), confirmed.mode_index);
                assert_eq!(TrayPanelNotice::None, confirmed.notice);
                assert_eq!(4, app.sent_commands.len());

                // The tray's own failure still clears its pending selection and offers its own Retry.
                let request = confirmed
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits Normal");
                assert!(app.tray_choose_mode(request));
                assert_eq!(5, app.sent_commands.len());
                app.on_event(Event::SettingsNotApplied {
                    command_id: app
                        .tray_mode_pending
                        .as_ref()
                        .expect("the admitted selection is pending")
                        .command_id,
                    command: mode_command("Normal"),
                    outcomes: rejected(),
                });
                let own_failure = app.tray_panel_view();
                assert_eq!(None, own_failure.pending_mode);
                assert_eq!(TrayPanelNotice::ModeRejected, own_failure.notice);
                assert_eq!(Some(0), own_failure.mode_index);
                assert!(own_failure.can_retry);
                assert!(own_failure.accepts(&TrayPanelAction::Retry));
                assert_eq!(
                    5,
                    app.sent_commands.len(),
                    "the failure did not repeat the command automatically"
                );
            });
        });
    }

    /// F5: a legacy refusal before a frame and a timeout after sending are shown as different notices, while the
    /// confirmed mode stays what the device reported and no automatic repeat is sent.
    #[test]
    fn tray_mode_notices_distinguish_refusal_before_send_from_unconfirmed_write() {
        use crate::app::tray::{TrayPanelAction, TrayPanelNotice};
        use openscq30_lib::{
            device::{SettingWriteOutcome, WriteOutcome},
            settings::Setting,
        };

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                app.on_event(Event::Connected(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let normal_command = || {
                    Command::SetSettings(vec![(
                        SettingId::AmbientSoundMode,
                        Value::String("Normal".into()),
                    )])
                };
                let normal_index = app
                    .tray_panel_view()
                    .modes
                    .iter()
                    .position(|mode| mode.key == "Normal")
                    .expect("the fixture offers Normal");
                let normal_index = i32::try_from(normal_index).expect("the option index fits");

                // A stale action whose mode is no longer offered is refused before a frame: rejected.
                let stale = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the original view offers Normal");
                let mut shortened = tray_settings(Some("NoiseCanceling"));
                if let Some(Setting::Select { setting, .. }) =
                    shortened.get_mut(&SettingId::AmbientSoundMode)
                {
                    setting.options = ["NoiseCanceling", "Transparency"]
                        .into_iter()
                        .map(Into::into)
                        .collect();
                    setting.localized_options = ["Noise canceling", "Transparency"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect();
                }
                app.on_event(Event::Changed(tray_snapshot(mac, model, shortened)));
                assert!(!app.tray_choose_mode(stale));
                let refused = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::ModeRejected, refused.notice);
                assert_eq!(Some(0), refused.mode_index);
                assert_eq!(0, app.sent_commands.len());
                assert!(!refused.busy());

                // The full list returns; a rejected outcome after the write is a refusal: the device kept its value.
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the restored view offers Normal");
                assert!(app.tray_choose_mode(request));
                assert_eq!(1, app.sent_commands.len());
                app.on_event(Event::SettingsNotApplied {
                    command_id: app
                        .tray_mode_pending
                        .as_ref()
                        .expect("the admitted selection is pending")
                        .command_id,
                    command: normal_command(),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::Rejected {
                            observed: Some(Value::String("NoiseCanceling".into())),
                        },
                    }],
                });
                let rejected = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::ModeRejected, rejected.notice);
                assert_eq!(Some(0), rejected.mode_index);
                assert_eq!(1, app.sent_commands.len());

                // A timeout after sending is unconfirmed: the current value is unknown.
                let request = rejected
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits Normal again");
                assert!(app.tray_choose_mode(request));
                assert_eq!(2, app.sent_commands.len());
                app.on_event(Event::SettingsNotApplied {
                    command_id: app
                        .tray_mode_pending
                        .as_ref()
                        .expect("the admitted selection is pending")
                        .command_id,
                    command: normal_command(),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::TimedOut,
                    }],
                });
                let unconfirmed = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, unconfirmed.notice);
                assert_ne!(refused.notice, unconfirmed.notice);
                assert_eq!(
                    Some(0),
                    unconfirmed.mode_index,
                    "the unconfirmed request is not a confirmed mode"
                );
                assert_eq!(
                    2,
                    app.sent_commands.len(),
                    "an unconfirmed write is not repeated automatically"
                );
                assert!(unconfirmed.can_retry);

                // A plain command error of this mode is a refusal before a confirmed write.
                let request = unconfirmed
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits Normal for a plain command failure");
                assert!(app.tray_choose_mode(request));
                assert_eq!(3, app.sent_commands.len());
                app.on_event(Event::CommandFailed {
                    command_id: app
                        .tray_mode_pending
                        .as_ref()
                        .expect("the admitted selection is pending")
                        .command_id,
                    command: normal_command(),
                    failure: Failure::Other("device refused the mode".into()),
                });
                let command_failed = app.tray_panel_view();
                assert_eq!(TrayPanelNotice::ModeRejected, command_failed.notice);
                assert_eq!(Some(0), command_failed.mode_index);
                assert_eq!(3, app.sent_commands.len());
                assert_ne!(command_failed.notice, unconfirmed.notice);

                // The option index itself is unchanged in the restored view: the fixture's Normal is index 2.
                assert_eq!(2, normal_index);
            });
        });
    }

    /// A late result of the previous target's pending selection cannot clear or replace the new target's pending
    /// selection and its clean notice.
    #[test]
    fn a_late_mode_failure_of_the_previous_target_does_not_touch_the_new_pending_selection() {
        use crate::app::tray::{TrayPanelAction, TrayPanelNotice};
        use openscq30_lib::device::{SettingWriteOutcome, WriteOutcome};

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac_a = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let mac_b = MacAddr6::new(0, 0, 0, 0, 0, 2);
                let model = DeviceModel::SoundcoreA3954;
                for mac in [mac_a, mac_b] {
                    app.paired.push(PairedDevice {
                        mac_address: mac,
                        model,
                        is_demo: true,
                    });
                }
                app.current = Some(mac_a);
                app.on_event(Event::Connected(tray_snapshot(
                    mac_a,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the first target admits Normal");
                assert!(app.tray_choose_mode(request));
                assert_eq!(1, app.sent_commands.len());

                // Switch to the other target before the first write answers.
                app.connect(mac_b, false);
                assert_eq!(None, app.tray_panel_view().pending_mode);
                app.on_event(Event::Connected(tray_snapshot(
                    mac_b,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Transparency".into()))
                    .expect("the second target admits Transparency");
                assert!(app.tray_choose_mode(request));
                assert_eq!(2, app.sent_commands.len());
                assert_eq!(
                    Some("Transparency".into()),
                    app.tray_panel_view().pending_mode
                );

                // Both late answers of the previous target's Normal write arrive for the new target.
                app.on_event(Event::SettingsNotApplied {
                    command_id: 0,
                    command: Command::SetSettings(vec![(
                        SettingId::AmbientSoundMode,
                        Value::String("Normal".into()),
                    )]),
                    outcomes: vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::TimedOut,
                    }],
                });
                app.on_event(Event::CommandFailed {
                    command_id: 0,
                    command: Command::SetSettings(vec![(
                        SettingId::AmbientSoundMode,
                        Value::String("Normal".into()),
                    )]),
                    failure: Failure::Other("late answer".into()),
                });
                let still = app.tray_panel_view();
                assert_eq!(Some("Transparency".into()), still.pending_mode);
                assert!(still.busy());
                assert_eq!(TrayPanelNotice::None, still.notice);
                assert!(!still.can_retry);
                assert_eq!(2, app.sent_commands.len());

                app.on_event(Event::Changed(tray_snapshot(
                    mac_b,
                    model,
                    tray_settings(Some("Transparency")),
                )));
                let confirmed = app.tray_panel_view();
                assert_eq!(None, confirmed.pending_mode);
                assert_eq!(Some(1), confirmed.mode_index);
                assert_eq!(TrayPanelNotice::None, confirmed.notice);
                assert_eq!(2, app.sent_commands.len());
            });
        });
    }

    /// F4 in the legacy path: the tray's admitted preset request belongs to the saved record's contents, not only
    /// its name. Replacing or deleting that record invalidates the old request before a command is sent; a fresh
    /// request from the new view applies the current record.
    #[test]
    fn a_legacy_tray_preset_request_is_bound_to_the_saved_records_contents() {
        use crate::app::tray::TrayPanelAction;

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                let mut snapshot = tray_snapshot(mac, model, tray_settings(Some("NoiseCanceling")));
                snapshot.presets.push(QuickPreset {
                    name: "Work".into(),
                    fields: vec![QuickPresetField {
                        setting_id: SettingId::AmbientSoundMode,
                        value: Value::String("Normal".into()),
                        is_enabled: true,
                    }],
                });
                app.on_event(Event::Connected(snapshot.clone()));

                let stale = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ApplyPreset("Work".into()))
                    .expect("the saved preset is offered");
                let mut replaced = (*snapshot).clone();
                replaced.presets[0].fields[0].value = Value::String("Transparency".into());
                app.on_event(Event::Changed(Box::new(replaced.clone())));
                assert!(
                    !app.tray_panel_view().still_admits(&stale),
                    "replacing the record's contents under its name invalidates the admitted request"
                );
                let sent = app.sent_commands.len();
                assert!(!app.tray_apply_preset_request(&stale));
                assert!(app.tray_panel_view().pending_preset.is_none());
                assert_eq!(
                    sent,
                    app.sent_commands.len(),
                    "the stale request sent no command"
                );

                let fresh = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ApplyPreset("Work".into()))
                    .expect("the replaced preset is offered");
                assert!(app.tray_apply_preset_request(&fresh));
                assert_eq!(sent + 1, app.sent_commands.len());
                assert!(matches!(
                    app.sent_commands.last(),
                    Some(Command::ActivatePreset(name)) if name == "Work"
                ));
                app.on_event(Event::PresetApplied {
                    mac_address: mac,
                    name: "Work".into(),
                });
                assert_eq!(None, app.tray_panel_view().pending_preset);

                let stale_deleted = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ApplyPreset("Work".into()))
                    .expect("the saved preset is offered before it is deleted");
                let mut without = (*snapshot).clone();
                without.presets.clear();
                app.on_event(Event::Changed(Box::new(without.clone())));
                assert!(!app.tray_panel_view().still_admits(&stale_deleted));
                let sent = app.sent_commands.len();
                assert!(!app.tray_apply_preset_request(&stale_deleted));
                assert!(app.tray_panel_view().pending_preset.is_none());
                assert_eq!(
                    sent,
                    app.sent_commands.len(),
                    "the deleted record's request sent no command"
                );

                let mut recreated = without;
                recreated.presets.push(QuickPreset {
                    name: "Work".into(),
                    fields: vec![QuickPresetField {
                        setting_id: SettingId::AmbientSoundMode,
                        value: Value::String("Normal".into()),
                        is_enabled: true,
                    }],
                });
                app.on_event(Event::Changed(Box::new(recreated)));
                let fresh = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ApplyPreset("Work".into()))
                    .expect("the recreated preset is offered");
                assert!(app.tray_apply_preset_request(&fresh));
                assert_eq!(sent + 1, app.sent_commands.len());
            });
        });
    }

    /// S1: a confirmed snapshot from the same target/generation that no longer offers the pending mode (its key was
    /// removed or the mode settings vanished) clears pending with ModeUnconfirmed and records Retry. A snapshot
    /// that still offers the mode is not proof about the pending write and leaves it waiting.
    #[test]
    fn a_confirmed_snapshot_without_the_pending_mode_marks_the_tray_write_unconfirmed() {
        use crate::app::tray::{TrayPanelAction, TrayPanelNotice};
        use openscq30_lib::settings::Setting;

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                app.on_event(Event::Connected(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));

                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits Normal");
                assert!(app.tray_choose_mode(request));
                assert_eq!(Some("Normal".into()), app.tray_panel_view().pending_mode);
                let sent = app.sent_commands.len();

                // Still offering Normal: the snapshot is not proof about this pending write.
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let waiting = app.tray_panel_view();
                assert_eq!(Some("Normal".into()), waiting.pending_mode);
                assert!(waiting.busy());
                assert_eq!(TrayPanelNotice::None, waiting.notice);
                assert_eq!(sent, app.sent_commands.len());

                // The same target/generation now reports a list without Normal: the write is unconfirmed.
                let mut shortened = tray_settings(Some("NoiseCanceling"));
                if let Some(Setting::Select { setting, .. }) =
                    shortened.get_mut(&SettingId::AmbientSoundMode)
                {
                    setting.options = ["NoiseCanceling", "Transparency"]
                        .into_iter()
                        .map(Into::into)
                        .collect();
                    setting.localized_options = ["Noise canceling", "Transparency"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect();
                }
                app.on_event(Event::Changed(tray_snapshot(mac, model, shortened)));
                let removed = app.tray_panel_view();
                assert_eq!(None, removed.pending_mode);
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, removed.notice);
                assert_eq!(Some("Normal"), app.tray_mode_retry.as_deref());
                assert!(!removed.busy());
                assert_eq!(Some(0), removed.mode_index);
                assert_eq!(sent, app.sent_commands.len());

                // A snapshot without the ambient mode setting disables every offered mode the same way.
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the restored view admits Normal");
                assert!(app.tray_choose_mode(request));
                let sent = app.sent_commands.len();
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(None),
                )));
                let disabled = app.tray_panel_view();
                assert_eq!(None, disabled.pending_mode);
                assert_eq!(TrayPanelNotice::ModeUnconfirmed, disabled.notice);
                assert_eq!(Some("Normal"), app.tray_mode_retry.as_deref());
                assert!(!disabled.busy());
                assert_eq!(None, disabled.mode_index);
                assert_eq!(sent, app.sent_commands.len());
            });
        });
    }

    /// S2: two surfaces can queue value-identical legacy mode writes. Only the result carrying the tray
    /// submission's own controller ID may settle its pending selection; the earlier main-window failure is ignored,
    /// and the tray write's own confirmed snapshot still settles it.
    #[test]
    fn an_earlier_identical_mode_write_does_not_settle_the_trays_pending_mode() {
        use crate::app::tray::{TrayPanelAction, TrayPanelNotice};
        use openscq30_lib::device::{SettingWriteOutcome, WriteOutcome};

        with_headless_window(|_window, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                app.on_event(Event::Connected(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("NoiseCanceling")),
                )));
                let rejected = || {
                    vec![SettingWriteOutcome {
                        setting_id: SettingId::AmbientSoundMode,
                        outcome: WriteOutcome::Rejected {
                            observed: Some(Value::String("NoiseCanceling".into())),
                        },
                    }]
                };

                // The main window asks for Transparency; before it answers the tray queues the same value.
                app.edit("ambientSoundMode", Edit::Option(1));
                let main_id = *app
                    .sent_command_ids
                    .last()
                    .expect("the main write was submitted");
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Transparency".into()))
                    .expect("the ready view admits Transparency");
                assert!(app.tray_choose_mode(request));
                let tray_id = *app
                    .sent_command_ids
                    .last()
                    .expect("the tray write was submitted");
                assert_ne!(main_id, tray_id);
                assert_eq!(app.sent_commands[0], app.sent_commands[1]);
                assert_eq!(
                    Some("Transparency".into()),
                    app.tray_panel_view().pending_mode
                );
                let sent = app.sent_commands.len();

                // The earlier main-window command fails with SettingsNotApplied; the tray selection stays pending.
                let main_command = app.sent_commands[0].clone();
                app.on_event(Event::SettingsNotApplied {
                    command_id: main_id,
                    command: main_command,
                    outcomes: rejected(),
                });
                let waiting = app.tray_panel_view();
                assert_eq!(Some("Transparency".into()), waiting.pending_mode);
                assert!(waiting.busy());
                assert_eq!(TrayPanelNotice::None, waiting.notice);
                assert!(!waiting.can_retry);
                assert_eq!(sent, app.sent_commands.len());

                // The tray request's own confirmed snapshot settles it.
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("Transparency")),
                )));
                let confirmed = app.tray_panel_view();
                assert_eq!(None, confirmed.pending_mode);
                assert_eq!(Some(1), confirmed.mode_index);
                assert_eq!(TrayPanelNotice::None, confirmed.notice);
                assert_eq!(sent, app.sent_commands.len());

                // The same holds when the earlier identical main-window write fails with CommandFailed (Normal).
                app.edit("ambientSoundMode", Edit::Option(2));
                let main_id = *app
                    .sent_command_ids
                    .last()
                    .expect("the second main write was submitted");
                let request = app
                    .tray_panel_view()
                    .admit(TrayPanelAction::ChooseMode("Normal".into()))
                    .expect("the ready view admits Normal");
                assert!(app.tray_choose_mode(request));
                let tray_id = *app
                    .sent_command_ids
                    .last()
                    .expect("the second tray write was submitted");
                assert_ne!(main_id, tray_id);
                assert_eq!(app.sent_commands[2], app.sent_commands[3]);
                let sent = app.sent_commands.len();
                app.on_event(Event::CommandFailed {
                    command_id: main_id,
                    command: app.sent_commands[2].clone(),
                    failure: Failure::Other("device rejected the main write".into()),
                });
                let waiting = app.tray_panel_view();
                assert_eq!(Some("Normal".into()), waiting.pending_mode);
                assert!(waiting.busy());
                assert_eq!(TrayPanelNotice::None, waiting.notice);
                assert!(!waiting.can_retry);
                assert_eq!(sent, app.sent_commands.len());
                app.on_event(Event::Changed(tray_snapshot(
                    mac,
                    model,
                    tray_settings(Some("Normal")),
                )));
                let confirmed = app.tray_panel_view();
                assert_eq!(None, confirmed.pending_mode);
                assert_eq!(Some(2), confirmed.mode_index);
                assert_eq!(TrayPanelNotice::None, confirmed.notice);
                assert_eq!(sent, app.sent_commands.len());
            });
        });
    }

    /// If the tray Airplane Mode option is turned off while that mode is pending, the accepted command must still
    /// settle normally: the hidden pending stays busy, a second choice is refused, and a fresh AirplaneMode snapshot
    /// clears the pending without a false failure notice.
    #[test]
    fn a_hidden_pending_airplane_mode_stays_busy_and_confirms_without_a_false_failure() {
        use crate::app::tray::{TrayPanelAction, TrayPanelNotice, TrayPanelRequest};

        with_headless_window_at(|_window, _events, _| {
            with_app(|app| {
                let mac = MacAddr6::new(0, 0, 0, 0, 0, 1);
                let model = DeviceModel::SoundcoreA3954;
                app.paired.push(PairedDevice {
                    mac_address: mac,
                    model,
                    is_demo: true,
                });
                app.current = Some(mac);
                app.config.settings.tray_items.airplane_mode = true;
                app.tray_hosted_override = Some(true);
                let mut settings = tray_settings(None);
                settings.insert(
                    SettingId::AmbientSoundMode,
                    tray_ambient_mode_with_airplane("Normal"),
                );
                let snapshot = tray_snapshot(mac, model, settings);
                app.on_event(Event::Connected(snapshot.clone()));
                app.render();
                let ready = app.tray_panel_view();
                assert_eq!(Some(3), ready.mode_index);
                let request = ready
                    .admit(TrayPanelAction::ChooseMode("AirplaneMode".to_owned()))
                    .expect("the ready view admits Airplane Mode while its tray option is on");
                let sent = app.sent_commands.len();
                assert!(app.tray_choose_mode(request));
                assert_eq!(sent + 1, app.sent_commands.len());
                assert_eq!(
                    Some("AirplaneMode".to_owned()),
                    app.tray_panel_view().pending_mode
                );

                // Hide the tile with the option off while the command is still awaiting confirmation.
                app.config.settings.tray_items.airplane_mode = false;
                app.render();
                let hidden = app.tray_panel_view();
                assert_eq!(
                    Some("AirplaneMode".to_owned()),
                    hidden.pending_mode,
                    "the accepted pending key is kept while its tile is policy-hidden"
                );
                assert!(hidden.busy(), "the hidden pending keeps the view busy");
                assert_eq!(Some(2), hidden.mode_index, "Normal shifted by key");
                assert!(
                    hidden
                        .admit(TrayPanelAction::ChooseMode("Normal".to_owned()))
                        .is_none(),
                    "no other mode can be admitted while the hidden pending awaits its result"
                );
                let sent = app.sent_commands.len();
                let blocked = TrayPanelRequest {
                    action: TrayPanelAction::ChooseMode("Normal".to_owned()),
                    stamp: hidden.stamp,
                    preset_revision: 0,
                };
                assert!(
                    !app.tray_choose_mode(blocked),
                    "the pending guard refuses a second mode choice independently of view busy"
                );
                assert_eq!(sent, app.sent_commands.len(), "no second command is sent");
                assert_eq!(
                    Some("AirplaneMode".to_owned()),
                    app.tray_panel_view().pending_mode
                );
                assert_eq!(TrayPanelNotice::None, app.tray_panel_view().notice);

                // The fresh confirmed snapshot reports AirplaneMode: success even though its option is still off.
                let mut confirmed = (*snapshot).clone();
                let mut changed = tray_settings(None);
                changed.insert(
                    SettingId::AmbientSoundMode,
                    tray_ambient_mode_with_airplane("AirplaneMode"),
                );
                confirmed.settings = changed;
                app.on_event(Event::Changed(Box::new(confirmed)));
                app.render();
                let settled = app.tray_panel_view();
                assert_eq!(None, settled.pending_mode);
                assert_eq!(
                    TrayPanelNotice::None,
                    settled.notice,
                    "a successful confirmation of a hidden AirplaneMode must not become CommandFailed"
                );
                assert_eq!(
                    None, settled.mode_index,
                    "the confirmed hidden mode has no visible selected index"
                );
                assert!(!settled.modes.iter().any(|mode| mode.key == "AirplaneMode"));
                assert_eq!(sent, app.sent_commands.len());

                // Turning the option back on shows AirplaneMode as the confirmed selection with no stale notice.
                app.config.settings.tray_items.airplane_mode = true;
                app.render();
                let returned = app.tray_panel_view();
                assert_eq!(Some(0), returned.mode_index);
                assert_eq!("AirplaneMode", returned.modes[0].key);
                assert_eq!(TrayPanelNotice::None, returned.notice);
                assert!(!returned.busy());
            });
        });
    }
}

/// How the window tells failures apart; the phrase for each cause lives in the catalog.
fn failure_kind(failure: &Failure) -> FailureKind {
    match failure {
        Failure::BluetoothOff | Failure::Other(_) => FailureKind::Other,
        Failure::NotFound => FailureKind::NotFound,
        Failure::TimedOut => FailureKind::TimedOut,
    }
}

/// The catalog message of a failed connection attempt. The causes the window has no sentence for get the advice for
/// the device kind the attempt was about, so no library error text reaches the window and every sentence is
/// translated (#319).
fn failure_message(failure: &Failure, speaker: bool) -> crate::UiMessage {
    match failure {
        Failure::NotFound => crate::messages::connect_not_found(),
        Failure::TimedOut => crate::messages::connect_timed_out(),
        // The Bluetooth-off screen has its own heading and advice, so there is no failure sentence next to it.
        Failure::BluetoothOff => crate::messages::empty(),
        Failure::Other(_) => crate::messages::connect_failed(speaker),
    }
}

/// The Add dialog's failure as a catalog message; the dialog draws its own lead-in.
fn add_failure_message(failure: Option<&Failure>) -> crate::UiMessage {
    match failure {
        None => crate::messages::empty(),
        Some(Failure::NotFound) => crate::messages::connect_not_found(),
        Some(Failure::TimedOut) => crate::messages::connect_timed_out(),
        // The Bluetooth-off banner in the dialog is the dialog's own; there is no second sentence to add.
        Some(Failure::BluetoothOff) => crate::messages::empty(),
        Some(Failure::Other(_)) => crate::messages::add_failed(),
    }
}

/// Ways to start the app in a given state, for development and screenshots; debug builds only.
mod dev {
    use openscq30_lib::DeviceModel;

    use crate::{Page, view};

    /// OPENSCQ30_DEMO=A3954 adds a demo device of the model, unless there is one, and connects to it.
    pub fn demo_model() -> Option<DeviceModel> {
        if !cfg!(debug_assertions) {
            return None;
        }
        view::find_model(&std::env::var("OPENSCQ30_DEMO").ok()?)
    }

    /// OPENSCQ30_PAGE=equalizer opens that page once the device connects.
    pub fn start_page() -> Option<Page> {
        if !cfg!(debug_assertions) {
            return None;
        }
        Some(match std::env::var("OPENSCQ30_PAGE").ok()?.as_str() {
            "modes" => Page::SoundModes,
            "equalizer" => Page::Equalizer,
            "effects" => Page::Effects,
            "presets" => Page::Presets,
            "controls" => Page::Controls,
            "comfort" => Page::Comfort,
            "power" => Page::Power,
            "connections" => Page::Connections,
            "case" => Page::Case,
            "about" => Page::About,
            "devices" => Page::Devices,
            "settings" => Page::Settings,
            _ => Page::Overview,
        })
    }
}
