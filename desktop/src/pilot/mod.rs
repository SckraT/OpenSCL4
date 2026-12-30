//! The standard desktop uses the existing OpenSCL4 window (`desktop/ui/app.slint`) and one modular
//! session (`SessionRunner` -> `SessionHandle`). The standalone `--desktop-pilot` flag remains an alias.
//!
//! [`app_wiring`] owns the window backend: it forwards confirmed session snapshots to the existing `AppState`, maps
//! the window's `Actions` to typed session commands, shows typed failures in the existing banner and hides the pages
//! and controls this milestone does not wire. [`app_preferences`] owns the app's own settings page in that window:
//! the saved appearance, language, home-screen order and notification area, applied through the release client's own
//! `Config`/`Presentation` and saved to the same `openscl4-config.toml`. [`app_eq`] is the same backend for the
//! existing Equalizer page: it publishes the confirmed curve and drives a band through the session's live equalizer
//! value. The previous separate
//! pilot window (`ui/pilot.slint` and the modules below) is kept only as an internal comparison behind
//! `OPENSCL4_PILOT_WINDOW`, together with its headless binding tests; it is not the interface `--desktop-pilot`
//! presents.
//!
//! Its window lifecycle belongs to the notification area ([`crate::app::tray`]): while a host shows the tray
//! icon and `closeToTray` is on, closing the window hides it into the tray and keeps the open session, the tray's
//! Open and Connect items show or reopen the window without a second session, and the tray's Quit ends the app after
//! which [`stop`] closes the session and releases its transport. Without a hosted icon or with `closeToTray = false`,
//! closing the window ends the app instead. Losing the host shows the window again only when the user closed it into
//! the tray; a window that is visible, in the background or minimized by hand was never hidden by the app and keeps
//! its state and focus. The platform's answer about the icon stays in the tray binding.

mod app_catalog;
mod app_diagnostics;
mod app_eq;
mod app_library;
mod app_modes;
mod app_preferences;
mod app_session;
mod app_settings;
mod app_transfer;
mod app_wiring;
mod audio;
mod banner;
mod catalog_source;
mod commands;
mod connection;
mod devices;
mod diagnostics;
#[path = "../bindings/dialog_rows.rs"]
mod dialog_rows;
mod lifecycle;
mod migration;
mod profiles;
mod settings;
#[cfg(test)]
mod test_fixtures;
#[cfg(test)]
mod tests;

use std::{cell::RefCell, path::Path, sync::Arc, time::Duration};

use openscl4_profiles::ProfileStore;
use openscl4_session::{SessionHandle, SessionView};
use slint::ComponentHandle;

use crate::app::tray::{TrayBinding, TrayHandlers, TraySession, TrayStatus};
use crate::config::Settings;

mod ui {
    include!(concat!(env!("OUT_DIR"), "/pilot.rs"));
}
use ui::{
    PilotConnection, PilotConnectionState, PilotDevices, PilotDiagnostics, PilotEq, PilotMode,
    PilotPresets, PilotProfiles, PilotSettings, PilotWindow,
};

/// Sends what the background worker and the bindings learn to the UI thread. `src/pilot/tests.rs` substitutes
/// a channel for it.
type Dispatch = Arc<dyn Fn(Event) + Send + Sync>;

/// Presents the window after the app hid it into the notification area: showing it, un-minimizing it and focusing it
/// are one platform operation. The production value is [`present_window`]; the headless tests record the request,
/// because a software window has no focus and no window manager to observe.
type Present = Box<dyn Fn(&PilotWindow)>;

/// What the background session worker and the bindings tell the window. Every session event carries the open
/// attempt (`epoch`) that produced it, so an event from a session that was already closed is ignored.
enum Event {
    /// A transport open started; the previous session is gone and the selected profile is being opened.
    Opening {
        epoch: u64,
        entry: Arc<devices::DeviceEntry>,
    },
    /// The new session exists. Its snapshots follow, and a new profile's views may change the card.
    Opened {
        epoch: u64,
        entry: Arc<devices::DeviceEntry>,
        handle: SessionHandle,
    },
    /// The transport could not be resolved or opened, so no session exists for the profile.
    OpenFailed {
        epoch: u64,
        entry: Arc<devices::DeviceEntry>,
        error: lifecycle::OpenError,
    },
    /// The session published a new snapshot; it may retain its last confirmed state through a loss.
    ViewChanged { epoch: u64, view: Arc<SessionView> },
    /// A sound-mode command reached its typed end: the backend resolves its main-window banner on the
    /// event-loop thread. The token carries the attempt epoch and connection generation it was admitted for.
    ModeFinished {
        epoch: u64,
        token: banner::CommandToken,
        tone: Option<banner::FailureTone>,
        /// The confirmed state revision the command completed on; a watcher snapshot older
        /// than this revision is stale and must not roll back the confirmed display.
        snapshot_revision: u64,
    },
    /// A factory chip finished. Its token identifies which edits can now use the confirmed curve.
    FactoryPresetFinished {
        token: banner::CommandToken,
        tone: Option<banner::FailureTone>,
        snapshot_revision: u64,
    },
    /// A tray-panel sound-mode command reached its typed end: the session confirmed it, refused it or did not
    /// confirm it. An unconfirmed write can leave the connection `Ready` without publishing a new snapshot, so
    /// this event is what tells W7 to re-read `tray_panel_view()` and republish the panel.
    TrayModeFinished {
        epoch: u64,
        generation: u64,
        key: String,
        /// The confirmed state revision the command completed on; see [`Self::ModeFinished`].
        snapshot_revision: u64,
    },
    /// A submitted audio action reached its typed end.
    AudioFinished { epoch: u64, report: audio::Report },
    /// A submitted device-settings action reached its typed end.
    SettingsFinished {
        epoch: u64,
        report: settings::Report,
    },
    /// The targeted reports the device pages read through their own commands (the D1301 alarm list and auto-stop
    /// timer) arrived for the shown connection.
    ReadoutFinished {
        epoch: u64,
        report: app_settings::ReadoutReport,
    },
    /// A submitted local export reached its typed end.
    DiagnosticsFinished { report: diagnostics::Report },
    /// One probe of the modular diagnostics page's run reached its typed end.
    DiagnosticsProbe {
        report: app_diagnostics::ProbeReport,
    },
    /// The modular diagnostics page's run reached its typed end.
    DiagnosticsRun { report: app_diagnostics::RunReport },
    /// The modular diagnostics page's save reached its typed end.
    DiagnosticsSaved { report: app_diagnostics::SaveReport },
    /// A local profile import or export reached its typed end. The result belongs to the open attempt that
    /// submitted it, so a file read or write that finishes after a device switch changes nothing.
    ProfileTransferFinished {
        epoch: u64,
        report: app_transfer::Report,
    },
    /// The last live equalizer attempt has had its time to finish; the card reconciles the shown position with
    /// the confirmed curve. A readable value already cleared its pending position when the curve arrived.
    EqSettled {
        epoch: u64,
        generation: u64,
        setting: openscl4_session::EqualizerSetting,
    },
    /// The Add device dialog's discovery listed the platform's paired devices of the chosen model. A result of a
    /// request the dialog abandoned (closed, another model, a refresh) changes nothing.
    DiscoveryFinished {
        token: u64,
        result: Result<openscq30_lib::DiscoverySnapshot, app_catalog::CatalogFailure>,
    },
    /// The Add device dialog's catalog write finished: the selected record is saved, or the typed cause is shown.
    Paired {
        token: u64,
        result: Result<openscq30_lib::storage::PairedDevice, app_catalog::CatalogFailure>,
    },
    /// The session worker abandoned the attempt the window cancelled: a running discovery was dropped and an open
    /// session (if any) was closed and released. The window has stopped showing the attempt, so this only makes the
    /// release observable.
    Cancelled,
    /// The session worker closed and released the session of a record the user is forgetting; the record may be
    /// removed from the catalog now that nothing holds its device any more.
    ForgottenForCatalog,
    /// The catalog path removed (or failed to remove) one saved record. A failure leaves its card in place.
    RecordRemoved {
        mac: openscl4_transport::RedactedMac,
        error: Option<app_catalog::CatalogFailure>,
    },
    /// The platform reports whether a notification-area host shows the app's icon, so a hidden window is not left
    /// unreachable. Windows has no host to ask and reports nothing.
    TrayStatus(TrayStatus),
}

/// The time the pilot gives the session to close and its runtime to stop when leaving.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Everything the pilot keeps between callbacks; it lives on the UI thread.
struct Pilot {
    window: slint::Weak<PilotWindow>,
    devices: devices::DeviceBinding,
    connection: connection::ConnectionBinding,
    audio: audio::AudioBinding,
    settings: settings::SettingsBinding,
    diagnostics: diagnostics::DiagnosticsBinding,
    lifecycle: lifecycle::Lifecycle,
    /// The notification area: whether closing the window may leave the app there, and what its menu asks for.
    tray: TrayBinding,
    /// Ends the Slint event loop. The production one calls `slint::quit_event_loop`; the tests record the request,
    /// so leaving the app is observable on a platform without an event loop.
    end_event_loop: Box<dyn Fn()>,
    /// Shows and raises the window once the app restores it from the notification area.
    present: Present,
    /// The event loop has been asked to end; a late tray report must not show the window again.
    exiting: bool,
    /// Whether the window is off screen because the user closed it while a notification-area host showed the icon.
    /// Only such a window is shown again when the host goes away ([`Event::TrayStatus`]): a visible, background or
    /// hand-minimized window keeps its state and focus, because the app never hid it.
    hidden_to_tray: bool,
    /// The open attempt the window currently shows; events of any other attempt are stale.
    epoch: u64,
    runtime: tokio::runtime::Runtime,
}

thread_local! {
    static PILOT: RefCell<Option<Pilot>> = const { RefCell::new(None) };
}

/// Runs `f` with the pilot, unless the pilot is already busy (a callback while it updates the window) or gone.
fn with_pilot(f: impl FnOnce(&mut Pilot)) {
    PILOT.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => {
            if let Some(pilot) = slot.as_mut() {
                f(pilot);
            }
        }
        Err(_) => tracing::warn!("ignored a nested call into the pilot"),
    });
}

/// Opens the modular window until the user quits the application.
///
/// The selector always offers the virtual Liberty 4 Pro, which needs no Bluetooth, and every saved record of the
/// release client whose model the modular core implements; a record without a driver is listed with its reason. The
/// pilot starts on the virtual device so the contract scenario is reproducible without hardware.
pub fn run() -> anyhow::Result<()> {
    // The default `--desktop-pilot` start opens the existing release window through the modular session. The
    // previous pilot window is reachable only through the explicit developer opt-in while it is being retired, so a
    // start without that variable never presents the retired surface.
    match app_wiring::interface() {
        app_wiring::Interface::Window => app_wiring::run(),
        app_wiring::Interface::Stand => run_pilot_window(),
    }
}

/// The previous pilot window (`ui/pilot.slint`), kept only as a developer comparison.
fn run_pilot_window() -> anyhow::Result<()> {
    let config_dir = crate::config_directory()?;
    // The backend and the app identity are chosen before the window exists: Wayland makes a new native window when
    // the hidden one is shown again from the notification area, and it has to keep the app's identity.
    crate::window_chrome::init(keep_title_bar)?;
    let window = PilotWindow::new()?;
    if !launch(
        &window,
        &config_dir,
        Arc::new(dispatch_to_ui),
        lifecycle::PlatformOpener,
        &PlatformEnvironment,
        diagnostics::Setup {
            chooser: Arc::new(diagnostics::choose_path),
        },
    )? {
        return Ok(());
    }
    let result = (|| -> anyhow::Result<()> {
        window.show()?;
        slint::run_event_loop()?;
        Ok(())
    })();
    // leaving the pilot closes its session and waits until the transport is released
    stop();
    result
}

/// The pilot leaves the title bar to the system; only the release window keeps its own theme there after Slint's
/// events.
fn keep_title_bar() {}

/// The platform side of a pilot start: the process setup, the one-app claim, the notification area and its host
/// reports, and the event loop's end.
///
/// [`launch`] takes it as a parameter so the production wiring runs in `tests.rs` without a display, a notification
/// area or a second process.
trait PilotEnvironment {
    /// Process-level setup before the window: the installer mutex on Windows.
    fn prepare_process(&self);
    /// Claims the one app for the config folder; a later start asks the running window to show itself and ends.
    fn claim(&self, config_dir: &Path, show: fn()) -> bool;
    /// The notification area for the settings, with its menu wired to `handlers`.
    fn tray(&self, settings: &Settings, make_handlers: fn() -> TrayHandlers) -> TrayBinding;
    /// Starts the platform's report about the icon; `None` where the platform does not report.
    fn watch_tray(
        &self,
        runtime: &tokio::runtime::Handle,
        report: impl Fn(TrayStatus) + Send + 'static,
    ) -> Option<tokio::task::JoinHandle<()>>;
    /// Ends the event loop when the app quits.
    fn end_event_loop(&self) -> Box<dyn Fn()>;
}

/// The production environment: the process's single instance, its window chrome and Slint's event loop.
struct PlatformEnvironment;

impl PilotEnvironment for PlatformEnvironment {
    fn prepare_process(&self) {
        #[cfg(windows)]
        crate::single_instance::hold_setup_mutex();
    }

    fn claim(&self, config_dir: &Path, show: fn()) -> bool {
        crate::single_instance::claim(config_dir, show)
    }

    fn tray(&self, settings: &Settings, make_handlers: fn() -> TrayHandlers) -> TrayBinding {
        TrayBinding::platform(
            settings,
            make_handlers,
            #[cfg(windows)]
            |check| with_pilot(|pilot| pilot.poll_windows_tray(check)),
        )
    }

    fn watch_tray(
        &self,
        runtime: &tokio::runtime::Handle,
        report: impl Fn(TrayStatus) + Send + 'static,
    ) -> Option<tokio::task::JoinHandle<()>> {
        crate::app::tray::watch_host(runtime, report)
    }

    fn end_event_loop(&self) -> Box<dyn Fn()> {
        Box::new(end_event_loop)
    }
}

/// Loads the settings and starts the pilot's window and its one session. Returns `false` when another start already
/// runs the app for the config folder: that start was asked to show its window and this one ends without a session of
/// its own.
///
/// The platform side is [`PilotEnvironment`]; [`run`] passes the real one and the tests a double, so the claim, the
/// tray and its host reports, the settings and the session start run through the same production code.
fn launch(
    window: &PilotWindow,
    config_dir: &Path,
    dispatch: Dispatch,
    opener: impl lifecycle::SessionOpener,
    environment: &impl PilotEnvironment,
    diagnostics: diagnostics::Setup,
) -> anyhow::Result<bool> {
    environment.prepare_process();
    // A second start asks the running window to show, even while the notification area has it hidden, and ends
    // without a session or a second connection of its own.
    if !environment.claim(config_dir, show_from_elsewhere) {
        return Ok(false);
    }
    let config = crate::config::Config::load(config_dir.join("openscl4-config.toml"));
    let language = crate::model::languages::apply(config.settings.language.as_deref());
    let numbers = crate::equalizer::Numbers {
        comma: crate::model::languages::find(language)
            .is_some_and(|language| language.decimal_comma),
    };
    let runtime = build_runtime()?;
    // A notification-area host is asked before the window may hide. The settings decide whether the app shows an
    // icon at all; the watcher itself and the platform's answer belong to the tray binding.
    if config.settings.tray {
        let report = Arc::clone(&dispatch);
        let _watching = environment.watch_tray(runtime.handle(), move |status| {
            report(Event::TrayStatus(status));
        });
    }
    let (library, catalog) = runtime.block_on(devices::load_startup(config_dir));
    // The icon's menu keeps the app: Open shows the window, Connect opens the selected session again and Quit ends
    // the session after the event loop returns.
    let tray = environment.tray(&config.settings, || TrayHandlers {
        open: Box::new(show_from_elsewhere),
        toggle: Box::new(show_from_elsewhere),
        quit: Box::new(quit_from_tray),
        connect: Some(Box::new(reconnect_from_tray)),
        choose_mode: None,
        apply_stored_quick_preset: None,
        set_ldac: None,
    });
    start(
        window,
        runtime,
        catalog,
        opener,
        dispatch,
        WindowSetup {
            tray,
            audio: audio::Setup { library, numbers },
            end_event_loop: environment.end_event_loop(),
            present: Box::new(present_window),
        },
        diagnostics,
    )?;
    Ok(true)
}

/// Ends the Slint event loop once the app leaves: a close without a hosted notification area and the tray's Quit
/// both ask for it. The run returns from `run_event_loop` and [`stop`] closes the session.
fn end_event_loop() {
    if let Err(error) = slint::quit_event_loop() {
        tracing::warn!("could not end the pilot event loop: {error}");
    }
}

/// The pilot's profile and preset library, from the versioned store beside the release configuration.
///
/// The first start imports the 1.x profiles and quick presets first, before the catalog opens their database;
/// a later start opens the already active store. The tests pass a temporary directory instead of the
/// application one, so no test reads or writes the user's data. A failed import opens an empty, read-only
/// library instead of activating anything: the reason becomes the library's stable code and the next start
/// retries from the kept source or its retained snapshot.
#[cfg(test)]
fn open_library(config_dir: &Path) -> profiles::Store {
    open_library_with(config_dir, migration::run)
}

/// Accepts the import step as a parameter, so a test can exercise the library path of an import
/// whose completion marker could not be written or reuse the result of the startup import.
fn open_library_with(
    config_dir: &Path,
    import: impl FnOnce(&Path) -> Result<migration::Outcome, migration::Error>,
) -> profiles::Store {
    let store = ProfileStore::new(migration::destination(config_dir));
    match import(config_dir) {
        Ok(outcome) => {
            tracing::debug!(?outcome, "checked the 1.x profile and preset import");
            profiles::Store::open(store)
        }
        Err(error) => profiles::Store::unavailable(store, error.code()),
    }
}

/// The background runtime the session worker and the session itself run on. Two worker threads because the UI
/// thread blocks once, when leaving, on the worker's final close.
pub(super) fn build_runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?)
}

/// What the pilot window needs besides the session: its notification area, its local profile and preset store, the
/// end of the event loop and how it is presented when restored from the notification area.
struct WindowSetup {
    tray: TrayBinding,
    audio: audio::Setup,
    end_event_loop: Box<dyn Fn()>,
    /// Shows and raises the window when the app restores it from the notification area.
    present: Present,
}

/// Opens the pilot window against a loaded device list and `opener`. `dispatch` is called from the worker's
/// runtime threads.
fn start(
    window: &PilotWindow,
    runtime: tokio::runtime::Runtime,
    catalog: devices::Catalog,
    opener: impl lifecycle::SessionOpener,
    dispatch: Dispatch,
    setup: WindowSetup,
    diagnostics: diagnostics::Setup,
) -> anyhow::Result<()> {
    start_with_open_timeout(
        window,
        runtime,
        catalog,
        opener,
        dispatch,
        lifecycle::OPEN_ATTEMPT_TIMEOUT,
        setup,
        diagnostics,
    )
}

/// Opens the pilot window with an explicit bound on the transport-open attempt. [`start`] uses the
/// production deadline; the pilot tests shorten it so a hung discovery can be observed.
#[expect(
    clippy::too_many_arguments,
    reason = "the window, its session provider and the caller-owned test seams are one explicit start call"
)]
fn start_with_open_timeout(
    window: &PilotWindow,
    runtime: tokio::runtime::Runtime,
    catalog: devices::Catalog,
    opener: impl lifecycle::SessionOpener,
    dispatch: Dispatch,
    open_timeout: Duration,
    setup: WindowSetup,
    diagnostics_setup: diagnostics::Setup,
) -> anyhow::Result<()> {
    let WindowSetup {
        tray,
        audio: audio_setup,
        end_event_loop,
        present,
    } = setup;
    let connection = connection::ConnectionBinding::new();
    let devices = devices::DeviceBinding::new(catalog);
    let session_runtime = runtime.handle().clone();
    let audio =
        audio::AudioBinding::new(session_runtime.clone(), Arc::clone(&dispatch), audio_setup);
    let settings = settings::SettingsBinding::new(session_runtime.clone(), Arc::clone(&dispatch));
    let diagnostics = diagnostics::DiagnosticsBinding::new(
        session_runtime.clone(),
        Arc::clone(&dispatch),
        diagnostics_setup,
    );
    let lifecycle = lifecycle::Lifecycle::spawn(
        &session_runtime,
        opener,
        Arc::clone(&dispatch),
        open_timeout,
    );
    let first = devices.first();
    let pilot = Pilot {
        window: window.as_weak(),
        devices,
        connection,
        audio,
        settings,
        diagnostics,
        lifecycle,
        tray,
        end_event_loop,
        present,
        exiting: false,
        hidden_to_tray: false,
        epoch: 0,
        runtime,
    };
    PILOT.with(|cell| *cell.borrow_mut() = Some(pilot));
    // Closing the window keeps the app, and the one open session, in the notification area while a host shows the
    // icon; without one it ends the app, and [`stop`] closes the session once the event loop returns.
    window.window().on_close_requested(|| {
        with_pilot(Pilot::close_requested);
        slint::CloseRequestResponse::HideWindow
    });
    install_actions(window);
    with_pilot(|pilot| {
        let Some(window) = pilot.window() else {
            return;
        };
        pilot.devices.publish(&window);
        // open the virtual device first, so the window always starts on the reproducible scenario
        if let Some(entry) = first {
            pilot.open(entry);
        }
    });
    Ok(())
}

/// Releases the session and stops the background runtime. Called once the pilot window is gone.
pub(crate) fn stop() {
    let pilot = PILOT.with(|cell| cell.borrow_mut().take());
    if let Some(pilot) = pilot {
        pilot.shutdown();
    }
}

/// Shows the window when the notification area asks for it or a second start of the app asks the running one to
/// show itself. Restoring shows the session that is already open: it never opens another connection.
fn show_from_elsewhere() {
    with_pilot(Pilot::show_window);
}

/// Ends the app from the notification area's Quit item. [`stop`] closes the session once the event loop returns.
fn quit_from_tray() {
    with_pilot(Pilot::quit);
}

/// Presents the window after the app hid it into the notification area: shows it, un-minimizes it and gives it the
/// focus, so the tray's Open item, a second start and a lost tray host bring it back to the user.
fn present_window(window: &PilotWindow) {
    if let Err(error) = window.show() {
        tracing::warn!("could not show the pilot window: {error}");
        return;
    }
    use slint::winit_030::WinitWindowAccessor;
    window.window().with_winit_window(|window| {
        window.set_minimized(false);
        window.focus_window();
    });
    window.window().request_redraw();
}

/// Opens the selected session again from the notification area's Connect item, after the link was lost.
fn reconnect_from_tray() {
    with_pilot(Pilot::reopen);
}

impl Pilot {
    fn window(&self) -> Option<PilotWindow> {
        self.window.upgrade()
    }

    /// Selects an entry in the window. It does not open anything: selecting a device is the explicit action
    /// that starts the switch, through [`Self::open`].
    fn choose(&mut self, id: usize) {
        let Some(window) = self.window() else {
            return;
        };
        if let Some(entry) = self.devices.select(&window, id) {
            self.open(entry);
        }
    }

    /// Opens the selected entry again, or the first entry when nothing was selected. The lifecycle worker
    /// closes the previous session and waits for its transport release before starting this one.
    fn reopen(&mut self) {
        if let Some(entry) = self.devices.selected_entry() {
            self.open(entry);
        }
    }

    fn open(&mut self, entry: devices::DeviceEntry) {
        if let Some(window) = self.window() {
            self.audio.detach(&window);
            self.settings.detach(&window);
            self.diagnostics.detach(&window);
            self.connection.reset(&window);
            self.devices.opening(&window, &entry);
        }
        self.render_tray();
        // Invalidate queued snapshots before the worker can begin closing the previous device.
        self.epoch += 1;
        self.lifecycle.open(self.epoch, entry);
    }

    /// The user closed the window. While the notification area hosts the icon the app and its session stay there;
    /// otherwise the app ends and [`stop`] closes the session once the event loop returns.
    fn close_requested(&mut self) {
        if self.tray.can_hide() {
            // Only a window the platform actually hid is in the notification area. A failed hide leaves the app on
            // screen, and a tray report has nothing to restore.
            if self.hide_window() {
                self.hidden_to_tray = true;
            }
        } else {
            self.quit();
        }
    }

    #[cfg(windows)]
    fn poll_windows_tray(&mut self, check: crate::app::tray::WindowsTrayCheck) {
        if let Some((status, retry)) = self.tray.poll_windows(check) {
            self.on_event(Event::TrayStatus(status));
            if retry {
                self.tray.retry_windows_registration();
            }
        }
    }

    /// Takes the window off screen without touching the session. Returns whether the platform hid it.
    fn hide_window(&self) -> bool {
        let Some(window) = self.window() else {
            return false;
        };
        match window.hide() {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!("could not hide the pilot window: {error}");
                false
            }
        }
    }

    /// Shows the window on the last confirmed snapshot the bindings published, without opening a connection. The
    /// notification area's Open item and a second start of the app both ask for this; the open session never notices.
    /// The window is the app's again, so a later tray report does not present it a second time.
    fn show_window(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        self.hidden_to_tray = false;
        (self.present)(&window);
    }

    /// Publishes the confirmed session to the notification area's menu. A confirmed model makes it a device menu
    /// instead of "no devices"; the connection stage is shown while a session is opened or recovered.
    fn render_tray(&mut self) {
        let Some(window) = self.window() else {
            return;
        };
        let connection = window.global::<PilotConnection>();
        let devices = window.global::<PilotDevices>();
        let connecting = devices.get_opening()
            || matches!(
                connection.get_state(),
                PilotConnectionState::Connecting | PilotConnectionState::Recovering
            );
        let session = TraySession::from_connection(
            connection.get_model().as_str(),
            connection.get_ready(),
            connecting,
        );
        self.tray.show_session(session);
    }

    /// Ends the app from the notification area's Quit item: the icon goes, then the event loop, after which
    /// [`stop`] closes the session and waits for the transport to be released. An explicit quit is not a hide into
    /// the notification area, so a late tray report cannot bring the window back.
    fn quit(&mut self) {
        if self.exiting {
            return;
        }
        self.exiting = true;
        self.hidden_to_tray = false;
        self.tray.remove();
        self.hide_window();
        (self.end_event_loop)();
    }

    fn on_event(&mut self, event: Event) {
        let Some(window) = self.window() else {
            return;
        };
        match event {
            Event::Opening { epoch, entry } => {
                if epoch == self.epoch {
                    self.devices.opening(&window, &entry);
                }
            }
            // A delayed event from a superseded request cannot change the active selection.
            Event::Opened {
                epoch,
                entry,
                handle,
            } => {
                if epoch != self.epoch {
                    return;
                }
                self.devices.opened(&window, &entry);
                self.audio.attach(self.epoch, handle.clone());
                self.settings.attach(self.epoch, handle.clone());
                self.diagnostics.attach(handle);
            }
            Event::OpenFailed {
                epoch,
                entry,
                error,
            } => {
                if epoch != self.epoch {
                    return;
                }
                self.devices.failed(&window, &entry, error);
                self.connection.reset(&window);
                self.audio.detach(&window);
                self.settings.detach(&window);
                self.diagnostics.detach(&window);
            }
            Event::ViewChanged { epoch, view } => {
                if epoch != self.epoch {
                    return;
                }
                self.connection.apply(&window, &view);
                let profile_ready = self.devices.apply_view(&window, &view);
                self.audio.apply_view(&window, &view, profile_ready);
                self.settings.apply_view(&window, &view, profile_ready);
                self.diagnostics.publish(&window);
            }
            Event::AudioFinished { epoch, report } => {
                if epoch != self.epoch {
                    return;
                }
                self.audio.apply_report(&window, report);
            }
            Event::SettingsFinished { epoch, report } => {
                if epoch != self.epoch {
                    return;
                }
                self.settings.apply_report(&window, report);
            }
            Event::DiagnosticsFinished { report } => {
                self.diagnostics.apply_report(&window, report);
            }
            // The modular window's diagnostics page has its own backend (`app_wiring`); the comparison stand keeps
            // the panel of its own diagnostics binding and never submits the page's run.
            Event::DiagnosticsProbe { .. }
            | Event::DiagnosticsRun { .. }
            | Event::DiagnosticsSaved { .. } => {}
            // The previous pilot window has no local profile store, so only the release-window backend submits
            // profile imports and exports; its own tests drive those through the release-window binding.
            Event::ProfileTransferFinished { .. } => {}
            // The targeted D1301 reports belong to the release-window binding; the comparison stand publishes
            // only the settings its own card model shows.
            Event::ReadoutFinished { .. } => {}
            Event::EqSettled {
                epoch,
                generation,
                setting,
            } => {
                if epoch == self.epoch {
                    self.audio.apply_settled(&window, generation, setting);
                }
            }
            // The shell stopped showing the icon: only a window the pilot hid into the notification area has nowhere
            // to come back from, so only that window is shown again. A window that is visible, in the background or
            // minimized by hand keeps its state and focus. The session is not touched, so the restore never opens a
            // second connection.
            // The pilot's catalog events belong to the combined AppWindow backend (`app_wiring`); the comparison
            // stand keeps its own device binding and never opens the Add dialog.
            Event::DiscoveryFinished { .. }
            | Event::Paired { .. }
            | Event::Cancelled
            | Event::ForgottenForCatalog
            | Event::ModeFinished { .. }
            | Event::FactoryPresetFinished { .. }
            | Event::TrayModeFinished { .. }
            | Event::RecordRemoved { .. } => {}
            Event::TrayStatus(status) => {
                let lost = self.tray.apply(status);
                if lost && self.hidden_to_tray && !self.exiting {
                    self.show_window();
                }
            }
        }
        // Every event may change what the tray menu says about the session or its stage.
        self.render_tray();
    }

    fn shutdown(mut self) {
        // The lifecycle worker closes the session and waits for its transport release; the bindings only drop
        // their own handle and wait first.
        self.audio.stop();
        self.settings.stop();
        self.diagnostics.stop();
        self.lifecycle.shutdown(&self.runtime);
        self.runtime.shutdown_timeout(CLOSE_TIMEOUT);
    }
}

fn dispatch(event: Event) {
    with_pilot(|pilot| pilot.on_event(event));
}

fn dispatch_to_ui(event: Event) {
    if slint::invoke_from_event_loop(move || dispatch(event)).is_err() {
        tracing::debug!("the pilot window is gone");
    }
}

/// Answers the window's callbacks from the bindings.
fn install_actions(window: &PilotWindow) {
    let mode = window.global::<PilotMode>();
    mode.on_choose(|choice| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.choose(&window, choice);
        });
    });
    mode.on_restore(|| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.restore(&window);
        });
    });
    let eq = window.global::<PilotEq>();
    eq.on_set_band(|index, gain| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.set_band(&window, index, gain);
        });
    });
    eq.on_apply(|| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.apply_curve(&window);
        });
    });
    let profiles = window.global::<PilotProfiles>();
    profiles.on_save(|name| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.save_equalizer_profile(&window, &name);
        });
    });
    profiles.on_apply(|name| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.apply_equalizer_profile(&window, &name);
        });
    });
    let presets = window.global::<PilotPresets>();
    presets.on_save(|name| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.save_quick_preset(&window, &name);
        });
    });
    presets.on_apply(|name| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.apply_stored_quick_preset(&window, &name);
        });
    });
    let devices = window.global::<PilotDevices>();
    devices.on_choose(|id| {
        let id = usize::try_from(id).unwrap_or(usize::MAX);
        with_pilot(|pilot| pilot.choose(id));
    });
    devices.on_reopen(|| with_pilot(Pilot::reopen));
    let settings = window.global::<PilotSettings>();
    settings.on_set_ldac(|enabled| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.set_ldac(&window, enabled);
        });
    });
    settings.on_set_atmospheric(|enabled| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot
                .settings
                .set_case_feature(&window, settings::CaseFeature::Atmospheric, enabled);
        });
    });
    settings.on_set_remote_camera(|enabled| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot
                .settings
                .set_case_feature(&window, settings::CaseFeature::RemoteCamera, enabled);
        });
    });
    settings.on_set_find_device(|enabled| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot
                .settings
                .set_case_feature(&window, settings::CaseFeature::FindDevice, enabled);
        });
    });
    settings.on_set_case_spatial_audio(|enabled| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.set_case_feature(
                &window,
                settings::CaseFeature::CaseSpatialAudio,
                enabled,
            );
        });
    });
    settings.on_cycle_case_language(|direction| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.cycle_case_language(&window, direction);
        });
    });
    settings.on_cycle_button(|id, direction| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.cycle_button(&window, id, direction);
        });
    });
    settings.on_reset_buttons(|| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.reset_buttons(&window);
        });
    });
    settings.on_set_dual_connections(|enabled| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.set_dual_connections(&window, enabled);
        });
    });
    settings.on_source_connect(|id| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.connect_source(&window, id);
        });
    });
    settings.on_source_disconnect(|id| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.disconnect_source(&window, id);
        });
    });
    settings.on_source_forget(|id| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.settings.forget_source(&window, id);
        });
    });
    let diagnostics = window.global::<PilotDiagnostics>();
    diagnostics.on_set_capturing(|enabled| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.diagnostics.set_capturing(&window, enabled);
        });
    });
    diagnostics.on_export(|| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.diagnostics.export(&window);
        });
    });
    // The window's Close button follows the title bar's close: a hosted notification area keeps the app there, and
    // without one the app ends.
    window
        .global::<PilotConnection>()
        .on_close(|| with_pilot(Pilot::close_requested));
}
