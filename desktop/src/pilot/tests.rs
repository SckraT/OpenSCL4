//! Headless end-to-end coverage of the closed pilot's Slint path.
//!
//! The virtual Liberty 4 Pro is opened, read, changed and restored through the window's own `PilotConnection` and
//! `PilotMode` globals, and the typed timeout and disconnect results are checked together with the last confirmed
//! snapshot the card keeps on screen. Leaving the pilot closes the session and releases the virtual link, so no
//! session task, subscription or transport half is left behind. No Bluetooth and no display are needed.

use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::SeqCst},
        mpsc,
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::SOUND_MODE_COMMAND;
use openscl4_protocol::FrameDecoder;
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{SharedVirtualSoundcoreDevice, VirtualSoundcoreDevice};
use slint::ComponentHandle;
use slint::platform::{
    Platform, PlatformError, WindowAdapter,
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
};

use super::{
    Event,
    ui::{
        PilotConnection, PilotConnectionState, PilotMode, PilotModeKind, PilotOutcome, PilotWindow,
    },
};

/// The virtual Liberty 4 Pro is selected without connection metadata; the session reads its identity.
const TARGET: ConnectTarget = ConnectTarget {
    mac: RedactedMac::from_octets([0; 6]),
    service: None,
};

/// How the virtual link misbehaves once a sound-mode write is transmitted.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The virtual device answers everything and applies the write.
    None,
    /// The link drops right after the write, before its confirmation.
    DisconnectAfterModeWrite,
    /// The write and every later request are dropped, so no confirmation can arrive.
    DropAfterModeWrite,
}

/// Counts the virtual links the pilot opens, closes and lets go.
#[derive(Default)]
struct Counters {
    links_opened: AtomicUsize,
    closes: AtomicUsize,
    halves_dropped: AtomicUsize,
}

/// A virtual transport whose link can drop or go silent at the mode write.
struct TestProvider {
    acknowledged: bool,
    fault: Fault,
    counters: Arc<Counters>,
    shared: Option<SharedVirtualSoundcoreDevice>,
}

impl TestProvider {
    /// A virtual device that answers writes and starts in noise canceling.
    fn acknowledged(counters: Arc<Counters>) -> Self {
        Self {
            acknowledged: true,
            fault: Fault::None,
            counters,
            shared: None,
        }
    }

    /// A virtual device that confirms writes by read-back alone and fails the way `fault` says.
    fn faulted(counters: Arc<Counters>, fault: Fault) -> Self {
        Self {
            acknowledged: false,
            fault,
            counters,
            shared: Some(VirtualSoundcoreDevice::with_shared_state()),
        }
    }
}

#[async_trait]
impl TransportProvider for TestProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        self.counters.links_opened.fetch_add(1, SeqCst);
        let inner = if self.acknowledged {
            <VirtualSoundcoreDevice as TransportProvider>::connect(&VirtualSoundcoreDevice, target)
                .await?
        } else {
            self.shared
                .as_ref()
                .ok_or(TransportError::Unavailable)?
                .connect_with_fault_injection()
                .0
        };
        Ok(Box::new(TestLink {
            inner,
            fault: self.fault,
            counters: Arc::clone(&self.counters),
        }))
    }
}

struct TestLink {
    inner: Box<dyn TransportLink>,
    fault: Fault,
    counters: Arc<Counters>,
}

impl TransportLink for TestLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let Self {
            inner,
            fault,
            counters,
        } = *self;
        let (tx, rx) = inner.split();
        let (disconnected, disconnected_at) = tokio::sync::watch::channel(false);
        (
            Box::new(TestTx {
                inner: tx,
                fault,
                counters: Arc::clone(&counters),
                disconnected,
                faulted: false,
                dropped: false,
            }),
            Box::new(TestRx {
                inner: rx,
                fault,
                disconnected: disconnected_at,
                counters,
            }),
        )
    }
}

struct TestTx {
    inner: Box<dyn LinkTx>,
    fault: Fault,
    counters: Arc<Counters>,
    disconnected: tokio::sync::watch::Sender<bool>,
    /// Every later request fails, as a lost link does.
    faulted: bool,
    /// Every later request is dropped, as a silent link does.
    dropped: bool,
}

#[async_trait]
impl LinkTx for TestTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        if self.faulted {
            return Err(TransportError::Disconnected);
        }
        if self.dropped {
            return Ok(());
        }
        if command(&data) == Some(SOUND_MODE_COMMAND) {
            match self.fault {
                Fault::DisconnectAfterModeWrite => {
                    let sent = self.inner.send(data).await;
                    self.faulted = true;
                    self.disconnected.send_replace(true);
                    return sent;
                }
                Fault::DropAfterModeWrite => {
                    // No frame reaches the device, so no acknowledgement or read-back can arrive.
                    self.dropped = true;
                    return Ok(());
                }
                Fault::None => {}
            }
        }
        self.inner.send(data).await
    }

    async fn close(&mut self) {
        self.counters.closes.fetch_add(1, SeqCst);
        self.inner.close().await;
    }
}

impl Drop for TestTx {
    fn drop(&mut self) {
        self.counters.halves_dropped.fetch_add(1, SeqCst);
    }
}

struct TestRx {
    inner: Box<dyn LinkRx>,
    fault: Fault,
    disconnected: tokio::sync::watch::Receiver<bool>,
    counters: Arc<Counters>,
}

#[async_trait]
impl LinkRx for TestRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        let Self {
            inner,
            fault,
            disconnected,
            ..
        } = self;
        if *fault == Fault::DisconnectAfterModeWrite {
            tokio::select! {
                biased;
                _ = disconnected.wait_for(|disconnected| *disconnected) => {
                    Err(TransportError::Disconnected)
                }
                data = inner.recv() => data,
            }
        } else {
            inner.recv().await
        }
    }
}

impl Drop for TestRx {
    fn drop(&mut self) {
        self.counters.halves_dropped.fetch_add(1, SeqCst);
    }
}

/// The command of a complete outbound frame, as the session encodes it.
fn command(data: &[u8]) -> Option<[u8; 2]> {
    let mut decoder = FrameDecoder::default();
    decoder.push(data);
    decoder
        .next_frame()
        .ok()
        .flatten()
        .map(|frame| frame.command)
}

/// Runs `test` against a headless pilot window whose session uses `provider`.
///
/// The test leaves the pilot itself by calling `super::stop`, so it can assert what leaving released.
fn with_headless_pilot(
    provider: impl TransportProvider,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    struct Headless;
    impl Platform for Headless {
        fn create_window_adapter(&self) -> Result<std::rc::Rc<dyn WindowAdapter>, PlatformError> {
            Ok(MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer))
        }
    }
    slint::platform::set_platform(Box::new(Headless))
        .expect("this test thread's Slint context is free");
    let window = PilotWindow::new().expect("the pilot window compiles");
    let (dispatch, events) = mpsc::channel();
    super::start(
        &window,
        provider,
        TARGET,
        Arc::new(move |event| {
            let _ = dispatch.send(event);
        }),
    )
    .expect("the pilot starts");
    test(&window, &events);
}

/// Applies the pilot's background events until `ready` holds for the window.
fn wait(
    window: &PilotWindow,
    events: &Receiver<Event>,
    description: &str,
    ready: impl Fn(&PilotWindow) -> bool,
) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if ready(window) {
            return;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let event = events
            .recv_timeout(remaining)
            .unwrap_or_else(|error| panic!("waiting for {description}: {error}"));
        super::dispatch(event);
    }
}

/// Both halves of the virtual link and the session task are released once the pilot is left.
fn assert_released(counters: &Counters) {
    assert_eq!(
        counters.links_opened.load(SeqCst),
        1,
        "the pilot opens exactly one link"
    );
    assert_eq!(
        counters.closes.load(SeqCst),
        1,
        "the pilot closes the link once"
    );
    assert_eq!(
        counters.halves_dropped.load(SeqCst),
        2,
        "both halves of the virtual link are released"
    );
}

fn wait_for_ready(window: &PilotWindow, events: &Receiver<Event>) {
    wait(window, events, "the confirmed Liberty 4 Pro", |window| {
        window.global::<PilotConnection>().get_ready()
    });
}

#[test]
fn the_window_shows_the_confirmed_virtual_liberty_4_pro() {
    let counters = Arc::new(Counters::default());
    with_headless_pilot(
        TestProvider::acknowledged(Arc::clone(&counters)),
        |window, events| {
            wait_for_ready(window, events);
            let connection = window.global::<PilotConnection>();
            let mode = window.global::<PilotMode>();
            assert_eq!(connection.get_state(), PilotConnectionState::Ready);
            assert_eq!(connection.get_model().as_str(), "A3954");
            assert_eq!(
                connection.get_firmware().as_str(),
                "04.29 / 04.29 / 01.58",
                "only the model and firmware identify the device"
            );
            assert_eq!(connection.get_left_battery(), 96);
            assert_eq!(connection.get_right_battery(), 98);
            assert_eq!(connection.get_case_battery(), 100);
            assert_eq!(connection.get_device_battery(), -1);
            assert_eq!(mode.get_current(), PilotModeKind::NoiseCanceling);
            assert_eq!(mode.get_original(), PilotModeKind::NoiseCanceling);
            assert!(mode.get_available());
            assert!(!mode.get_busy());
            assert_eq!(mode.get_outcome(), PilotOutcome::None);

            super::stop();
            assert_released(&counters);
        },
    );
}

#[test]
fn slint_changes_and_restores_the_confirmed_mode() {
    let counters = Arc::new(Counters::default());
    with_headless_pilot(
        TestProvider::acknowledged(Arc::clone(&counters)),
        |window, events| {
            wait_for_ready(window, events);

            window
                .global::<PilotMode>()
                .invoke_choose(PilotModeKind::Normal);
            wait(window, events, "the applied normal mode", |window| {
                let mode = window.global::<PilotMode>();
                mode.get_current() == PilotModeKind::Normal
                    && mode.get_outcome() == PilotOutcome::Applied
                    && !mode.get_busy()
            });
            {
                let mode = window.global::<PilotMode>();
                assert_eq!(mode.get_outcome_code().as_str(), "Applied");
                assert_eq!(mode.get_original(), PilotModeKind::NoiseCanceling);
                let connection = window.global::<PilotConnection>();
                assert_eq!(
                    connection.get_state(),
                    PilotConnectionState::Ready,
                    "the change is confirmed by the session"
                );
                assert_eq!(connection.get_left_battery(), 96);
                assert_eq!(connection.get_right_battery(), 98);
            }

            window.global::<PilotMode>().invoke_restore();
            wait(
                window,
                events,
                "the restored noise canceling mode",
                |window| {
                    let mode = window.global::<PilotMode>();
                    mode.get_current() == PilotModeKind::NoiseCanceling
                        && mode.get_outcome() == PilotOutcome::Applied
                        && !mode.get_busy()
                },
            );
            assert_eq!(
                window.global::<PilotMode>().get_outcome_code().as_str(),
                "Applied"
            );

            super::stop();
            assert_released(&counters);
        },
    );
}

#[test]
fn a_dropped_link_keeps_the_last_confirmed_mode_and_a_typed_result() {
    let counters = Arc::new(Counters::default());
    with_headless_pilot(
        TestProvider::faulted(Arc::clone(&counters), Fault::DisconnectAfterModeWrite),
        |window, events| {
            wait_for_ready(window, events);

            window
                .global::<PilotMode>()
                .invoke_choose(PilotModeKind::Normal);
            wait(window, events, "the disconnected result", |window| {
                // The command's typed result and the failed view are separate events; wait for both before
                // judging what the card shows.
                let mode = window.global::<PilotMode>();
                let connection = window.global::<PilotConnection>();
                mode.get_outcome() == PilotOutcome::Disconnected
                    && !mode.get_busy()
                    && connection.get_outcome() == PilotOutcome::Disconnected
            });
            let mode = window.global::<PilotMode>();
            assert_eq!(
                mode.get_current(),
                PilotModeKind::NoiseCanceling,
                "the last confirmed mode stays visible"
            );
            assert_eq!(
                mode.get_outcome_code().as_str(),
                "CommandError::Disconnected"
            );
            assert!(!mode.get_available(), "a lost session is not writable");

            let connection = window.global::<PilotConnection>();
            assert_eq!(connection.get_state(), PilotConnectionState::Disconnected);
            assert_eq!(connection.get_outcome(), PilotOutcome::Disconnected);
            assert!(
                connection
                    .get_outcome_code()
                    .starts_with("Failed(Transport"),
                "the typed connection failure names its variant: {}",
                connection.get_outcome_code()
            );
            assert_eq!(connection.get_model().as_str(), "A3954");
            assert_eq!(connection.get_left_battery(), 96);
            assert_eq!(connection.get_right_battery(), 98);

            super::stop();
            assert_released(&counters);
        },
    );
}

#[test]
fn a_missed_confirmation_deadline_keeps_the_last_confirmed_mode_and_a_typed_result() {
    let counters = Arc::new(Counters::default());
    with_headless_pilot(
        TestProvider::faulted(Arc::clone(&counters), Fault::DropAfterModeWrite),
        |window, events| {
            wait_for_ready(window, events);

            window
                .global::<PilotMode>()
                .invoke_choose(PilotModeKind::Normal);
            wait(window, events, "the timed-out result", |window| {
                let mode = window.global::<PilotMode>();
                mode.get_outcome() == PilotOutcome::TimedOut && !mode.get_busy()
            });
            let mode = window.global::<PilotMode>();
            assert_eq!(
                mode.get_current(),
                PilotModeKind::NoiseCanceling,
                "an unconfirmed write does not replace the confirmed mode"
            );
            assert!(
                mode.get_outcome_code().contains("Unconfirmed"),
                "the typed result names the unconfirmed write: {}",
                mode.get_outcome_code()
            );

            wait(window, events, "the timed-out session", |window| {
                window.global::<PilotConnection>().get_outcome() == PilotOutcome::TimedOut
            });
            let connection = window.global::<PilotConnection>();
            assert_eq!(connection.get_state(), PilotConnectionState::Disconnected);
            assert!(
                connection.get_outcome_code().contains("Timeout"),
                "the typed connection failure names its deadline: {}",
                connection.get_outcome_code()
            );
            assert_eq!(
                connection.get_model().as_str(),
                "A3954",
                "the last confirmed identity stays visible"
            );
            assert_eq!(connection.get_left_battery(), 96);
            assert_eq!(connection.get_right_battery(), 98);

            super::stop();
            assert_released(&counters);
        },
    );
}

#[test]
fn the_pilot_is_a_separate_entry_point_from_the_normal_window() {
    assert!(super::requested(["openscl4", "--desktop-pilot"]));
    assert!(!super::requested(["openscl4"]));
    assert!(!super::requested(["openscl4", "--pilot"]));
    assert!(!super::requested(std::iter::empty::<&str>()));
    // the normal startup arguments must not select the pilot
    assert!(!super::requested([
        "C:\\Program Files\\OpenSCL4\\openscl4.exe"
    ]));
}
