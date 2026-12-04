//! The closed desktop pilot: a separate entry point that opens one virtual Liberty 4 Pro through the modular
//! session (`SessionRunner` -> `SessionHandle`) and shows it in a minimal Slint window. The release window and its
//! legacy controller are untouched; this entry is selected with `--desktop-pilot` instead of the normal startup.
//!
//! The window is described in `ui/pilot.slint`, which is its own compilation unit. Two narrow bindings drive it:
//! [`connection`] publishes the session's confirmed snapshot and its typed failures to the `PilotConnection` global,
//! and [`mode`] submits mode writes and their typed results to the `PilotMode` global. Leaving the pilot closes the
//! session and releases its link, and with it the runtime and the snapshot subscription.

mod connection;
mod mode;
#[cfg(test)]
mod tests;

use std::{cell::RefCell, sync::Arc, time::Duration};

use openscl4_session::{SessionRunner, SessionView};
use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
use openscl4_transport_mock::VirtualSoundcoreDevice;
use slint::ComponentHandle;

mod ui {
    include!(concat!(env!("OUT_DIR"), "/pilot.rs"));
}
use ui::{PilotConnection, PilotMode, PilotWindow};

/// Sends what the background session and its bindings learn to the UI thread. `src/pilot/tests.rs` substitutes a
/// channel for it.
type Dispatch = Arc<dyn Fn(Event) + Send + Sync>;

/// What the background session and its bindings tell the window.
enum Event {
    /// The session published a new snapshot; it may retain its last confirmed state through a loss.
    ViewChanged(Arc<SessionView>),
    /// A submitted mode command reached its typed end.
    ModeFinished(mode::Report),
}

/// The time the pilot gives the session to close and its runtime to stop when leaving.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Everything the pilot keeps between callbacks; it lives on the UI thread.
struct Pilot {
    window: slint::Weak<PilotWindow>,
    connection: connection::ConnectionBinding,
    mode: mode::ModeBinding,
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

/// Whether the arguments select the closed pilot instead of the normal window.
pub fn requested<I>(arguments: I) -> bool
where
    I: IntoIterator,
    I::Item: AsRef<str>,
{
    arguments
        .into_iter()
        .any(|argument| argument.as_ref() == "--desktop-pilot")
}

/// Opens the closed pilot window and runs it until it is closed. The virtual Liberty 4 Pro needs no Bluetooth.
pub fn run() -> anyhow::Result<()> {
    let window = PilotWindow::new()?;
    start(
        &window,
        VirtualSoundcoreDevice,
        virtual_a3954_target(),
        Arc::new(dispatch_to_ui),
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
    // leaving the pilot releases the session, its link and the snapshot subscription
    stop();
    result
}

/// Opens one session for the window. `dispatch` is called from the session's runtime threads.
fn start(
    window: &PilotWindow,
    provider: impl TransportProvider,
    target: ConnectTarget,
    dispatch: Dispatch,
) -> anyhow::Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    let handle = runtime.block_on(async { SessionRunner::start(provider, target) });
    let connection = connection::ConnectionBinding::new(handle.clone());
    let mode = mode::ModeBinding::new(handle, runtime.handle().clone(), Arc::clone(&dispatch));
    let pilot = Pilot {
        window: window.as_weak(),
        connection,
        mode,
        runtime,
    };
    PILOT.with(|cell| *cell.borrow_mut() = Some(pilot));
    install_actions(window);
    with_pilot(|pilot| {
        pilot.sync_from_view();
        let runtime = pilot.runtime.handle().clone();
        pilot.connection.subscribe(&runtime, dispatch);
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

    fn sync_from_view(&mut self) {
        let confirmed = {
            let receiver = self.connection.handle().subscribe();
            let snapshot = receiver.borrow();
            Arc::clone(&*snapshot)
        };
        self.on_event(Event::ViewChanged(confirmed));
    }

    fn on_event(&mut self, event: Event) {
        let Some(window) = self.window() else {
            return;
        };
        match event {
            Event::ViewChanged(view) => {
                self.connection.apply(&window, &view);
                self.mode.apply_view(&window, &view);
            }
            Event::ModeFinished(report) => self.mode.apply_report(&window, report),
        }
    }

    fn shutdown(mut self) {
        self.connection.stop();
        let runtime = self.runtime;
        let closed = runtime
            .block_on(async { tokio::time::timeout(CLOSE_TIMEOUT, self.connection.close()).await });
        match closed {
            Ok(Ok(())) => tracing::debug!("the pilot session closed"),
            Ok(Err(error)) => tracing::debug!("the pilot session ended with {error:?}"),
            Err(_) => tracing::warn!("the pilot session did not close before its deadline"),
        }
        runtime.shutdown_timeout(CLOSE_TIMEOUT);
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

/// The virtual Liberty 4 Pro target. The session reads its identity from the state response, and no device
/// identifier is needed or published.
fn virtual_a3954_target() -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: None,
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
            pilot.mode.choose(&window, choice);
        });
    });
    mode.on_restore(|| {
        with_pilot(|pilot| {
            let Some(window) = pilot.window() else {
                return;
            };
            pilot.mode.restore(&window);
        });
    });
    window.global::<PilotConnection>().on_close(|| {
        if let Err(error) = slint::quit_event_loop() {
            tracing::warn!("could not end the pilot event loop: {error}");
        }
    });
}
