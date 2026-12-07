//! The closed desktop pilot: a separate entry point that opens one Liberty 4 Pro through the modular session
//! (`SessionRunner` -> `SessionHandle`) and shows it in a minimal Slint window. The release window and its
//! legacy controller are untouched; this entry is selected with `--desktop-pilot` instead of the normal
//! startup.
//!
//! The window is described in `ui/pilot.slint`, which is its own compilation unit. Three modules drive its
//! four globals: [`devices`] offers the virtual test device and the saved Liberty 4 Pro records and publishes
//! the result of each transport open, [`connection`] publishes the session's confirmed snapshot and its typed
//! failures only, and [`audio`] owns `PilotMode`, `PilotEq`, `PilotProfiles` and `PilotPresets` and submits
//! the sound mode, live and discrete equalizer writes, equalizer profiles and quick presets together with
//! their typed results. The profile and preset storage itself is [`profiles`], and [`migration`] imports the
//! OpenSCL4 1.x profiles and quick presets into it on the first start. Session ownership belongs to
//! the serialized [`lifecycle`] worker: it closes the previous session and waits for its transport release
//! before opening the next one, so a device switch, a repeated connect and leaving the pilot never overlap two
//! transports or leak a socket, subscription or task. Leaving the pilot closes the session and releases its
//! link.

mod audio;
mod connection;
mod devices;
mod lifecycle;
mod migration;
mod profiles;
#[cfg(test)]
mod tests;

use std::{cell::RefCell, path::Path, sync::Arc, time::Duration};

use openscl4_profiles::ProfileStore;
use openscl4_session::{SessionHandle, SessionView};
use slint::ComponentHandle;

mod ui {
    include!(concat!(env!("OUT_DIR"), "/pilot.rs"));
}
use ui::{
    PilotConnection, PilotDevices, PilotEq, PilotMode, PilotPresets, PilotProfiles, PilotWindow,
};

/// Sends what the background worker and the bindings learn to the UI thread. `src/pilot/tests.rs` substitutes
/// a channel for it.
type Dispatch = Arc<dyn Fn(Event) + Send + Sync>;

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
    /// A submitted audio action reached its typed end.
    AudioFinished { epoch: u64, report: audio::Report },
    /// The last live equalizer attempt has had its time to finish; the card reconciles the shown position with
    /// the confirmed curve. A readable value already cleared its pending position when the curve arrived.
    EqSettled {
        epoch: u64,
        generation: u64,
        setting: openscl4_session::EqualizerSetting,
    },
}

/// The time the pilot gives the session to close and its runtime to stop when leaving.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Everything the pilot keeps between callbacks; it lives on the UI thread.
struct Pilot {
    window: slint::Weak<PilotWindow>,
    devices: devices::DeviceBinding,
    connection: connection::ConnectionBinding,
    audio: audio::AudioBinding,
    lifecycle: lifecycle::Lifecycle,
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

/// Opens the closed pilot window and runs it until it is closed.
///
/// The selector always offers the virtual Liberty 4 Pro, which needs no Bluetooth, and every saved Liberty 4
/// Pro the release client knows about. The pilot starts on the virtual device so the contract scenario is
/// reproducible without hardware.
pub fn run() -> anyhow::Result<()> {
    let config_dir = crate::config_directory()?;
    let config = crate::config::Config::load(config_dir.join("openscl4-config.toml"));
    let language = crate::model::languages::apply(config.settings.language.as_deref());
    let numbers = crate::equalizer::Numbers {
        comma: crate::model::languages::find(language)
            .is_some_and(|language| language.decimal_comma),
    };
    let runtime = build_runtime()?;
    // The first start carries the 1.x profiles and presets over before the catalog opens the same database;
    // a later start opens the already active store. The platform client keeps owning the devices and the
    // settings, so neither is moved into the store.
    let library = open_library(&config_dir);
    let catalog = runtime.block_on(devices::load(&config_dir));
    let window = PilotWindow::new()?;
    start(
        &window,
        runtime,
        catalog,
        lifecycle::PlatformOpener,
        Arc::new(dispatch_to_ui),
        audio::Setup { library, numbers },
    )?;
    window.window().on_close_requested(|| {
        if let Err(error) = slint::quit_event_loop() {
            tracing::warn!("could not end the pilot event loop: {error}");
        }
        slint::CloseRequestResponse::HideWindow
    });
    let result = (|| -> anyhow::Result<()> {
        window.show()?;
        slint::run_event_loop()?;
        Ok(())
    })();
    // leaving the pilot closes its session and waits until the transport is released
    stop();
    result
}

/// The pilot's profile and preset library, from the versioned store beside the release configuration.
///
/// The first start imports the 1.x profiles and quick presets first, before the catalog opens their database;
/// a later start opens the already active store. The tests pass a temporary directory instead of the
/// application one, so no test reads or writes the user's data. A failed import opens an empty, read-only
/// library instead of activating anything: the reason becomes the library's stable code and the next start
/// retries from the kept source or its retained snapshot.
fn open_library(config_dir: &Path) -> profiles::Store {
    open_library_with(config_dir, migration::run)
}

/// [`open_library`] with the import step as a parameter, so a test can exercise the library path of an import
/// whose completion marker could not be written. Production always passes [`migration::run`].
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
fn build_runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?)
}

/// Opens the pilot window against a loaded device list and `opener`. `dispatch` is called from the worker's
/// runtime threads.
fn start(
    window: &PilotWindow,
    runtime: tokio::runtime::Runtime,
    catalog: devices::Catalog,
    opener: impl lifecycle::SessionOpener,
    dispatch: Dispatch,
    setup: audio::Setup,
) -> anyhow::Result<()> {
    start_with_open_timeout(
        window,
        runtime,
        catalog,
        opener,
        dispatch,
        lifecycle::OPEN_ATTEMPT_TIMEOUT,
        setup,
    )
}

/// Opens the pilot window with an explicit bound on the transport-open attempt. [`start`] uses the
/// production deadline; the pilot tests shorten it so a hung discovery can be observed.
fn start_with_open_timeout(
    window: &PilotWindow,
    runtime: tokio::runtime::Runtime,
    catalog: devices::Catalog,
    opener: impl lifecycle::SessionOpener,
    dispatch: Dispatch,
    open_timeout: Duration,
    setup: audio::Setup,
) -> anyhow::Result<()> {
    let connection = connection::ConnectionBinding::new();
    let devices = devices::DeviceBinding::new(catalog);
    let session_runtime = runtime.handle().clone();
    let audio = audio::AudioBinding::new(session_runtime.clone(), Arc::clone(&dispatch), setup);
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
        lifecycle,
        epoch: 0,
        runtime,
    };
    PILOT.with(|cell| *cell.borrow_mut() = Some(pilot));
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
            self.connection.reset(&window);
            self.devices.opening(&window, &entry);
        }
        // Invalidate queued snapshots before the worker can begin closing the previous device.
        self.epoch += 1;
        self.lifecycle.open(self.epoch, entry);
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
                self.audio.attach(self.epoch, handle);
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
            }
            Event::ViewChanged { epoch, view } => {
                if epoch != self.epoch {
                    return;
                }
                self.connection.apply(&window, &view);
                let profile_ready = self.devices.apply_view(&window, &view);
                self.audio.apply_view(&window, &view, profile_ready);
            }
            Event::AudioFinished { epoch, report } => {
                if epoch != self.epoch {
                    return;
                }
                self.audio.apply_report(&window, report);
            }
            Event::EqSettled {
                epoch,
                generation,
                setting,
            } => {
                if epoch == self.epoch {
                    self.audio.apply_settled(&window, generation, setting);
                }
            }
        }
    }

    fn shutdown(mut self) {
        // The lifecycle worker closes the session and waits for its transport release; the audio binding only
        // drops its own handle and wait first.
        self.audio.stop();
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
            pilot.audio.save_profile(&window, &name);
        });
    });
    profiles.on_apply(|name| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.apply_profile(&window, &name);
        });
    });
    let presets = window.global::<PilotPresets>();
    presets.on_save(|name| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.save_preset(&window, &name);
        });
    });
    presets.on_apply(|name| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.audio.apply_preset(&window, &name);
        });
    });
    let devices = window.global::<PilotDevices>();
    devices.on_choose(|id| {
        let id = usize::try_from(id).unwrap_or(usize::MAX);
        with_pilot(|pilot| pilot.choose(id));
    });
    devices.on_reopen(|| with_pilot(Pilot::reopen));
    window.global::<PilotConnection>().on_close(|| {
        if let Err(error) = slint::quit_event_loop() {
            tracing::warn!("could not end the pilot event loop: {error}");
        }
    });
}
