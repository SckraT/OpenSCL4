//! Headless end-to-end coverage of the closed pilot's Slint path and its serialized session lifecycle.
//!
//! The virtual Liberty 4 Pro is opened through the window's own `PilotDevices`, `PilotConnection` and
//! `PilotMode` globals. The device selector is exercised through the injected test transport: a saved entry
//! switches devices, a repeated connect reopens the same one, and both are checked against the order in which
//! the transports were opened and closed. A dropped link recovers with the last confirmed snapshot on screen,
//! the interrupted write keeps its typed result and writes become available again only after the recovered
//! session synchronized. A late command result from the previous connection is ignored, and a command issued
//! between the selection and the background `Opening` never reaches the session that is about to close. An
//! open the platform refuses before a session exists keeps its profile and typed result, and so does an open
//! whose session fails to connect; the result stays in progress until the session confirms the profile. A hung
//! discovery is cancelled by leaving or replaced by a queued open, and its bounded deadline produces a typed
//! result instead of blocking the worker. Leaving the pilot closes the session and releases the virtual link,
//! so no session task, transport half or snapshot subscription is left behind. No Bluetooth and no display are
//! needed.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
        mpsc,
        mpsc::Receiver,
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::SOUND_MODE_COMMAND;
use openscl4_protocol::FrameDecoder;
use openscl4_session::{CommandOutcome, ReconnectPolicy, SessionRunner};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{VirtualA3062, VirtualSoundcoreDevice};
use slint::platform::{
    Platform, PlatformError, WindowAdapter,
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
};
use slint::{ComponentHandle, Model};

use super::{
    Event,
    devices::{Catalog, CatalogError, DeviceEntry, DeviceSource},
    lifecycle::{OPEN_ATTEMPT_TIMEOUT, OpenError, OpenFuture, SessionOpener},
    mode::Report,
    ui::{
        PilotConnection, PilotConnectionState, PilotDevices, PilotMode, PilotModeKind,
        PilotOutcome, PilotWindow,
    },
};

/// How the injected transport identifies one entry in the recorded open/close order. The window never sees it;
/// it only keeps the two saved records of a test apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum EntryKey {
    Virtual,
    /// The last octet of a saved record's made-up address.
    Saved(u8),
}

/// The order in which the injected transports were opened and closed, and what is released.
#[derive(Default)]
struct Ledger {
    links_opened: AtomicUsize,
    closes: AtomicUsize,
    halves_dropped: AtomicUsize,
    /// Sound-mode writes that reached a transport.
    mode_writes: AtomicUsize,
    /// Transport opens the worker started, including attempts abandoned before a link exists.
    open_attempts: AtomicUsize,
    events: Mutex<Vec<String>>,
}

impl Ledger {
    fn record(&self, event: impl Into<String>) {
        self.events
            .lock()
            .expect("the ledger is not poisoned")
            .push(event.into());
    }

    fn events(&self) -> Vec<String> {
        self.events
            .lock()
            .expect("the ledger is not poisoned")
            .clone()
    }

    /// Opens and closes strictly alternate: the previous transport was released before the next one opened.
    fn assert_serialized(&self, expected: &[&str]) {
        assert_eq!(
            self.events(),
            expected,
            "the transports were not serialized"
        );
    }

    /// No transport is left open: every opened link was closed and both of its halves dropped.
    fn assert_released(&self, links: usize) {
        assert_eq!(
            self.links_opened.load(SeqCst),
            links,
            "the pilot opened exactly the expected links"
        );
        assert_eq!(
            self.closes.load(SeqCst),
            links,
            "the pilot closed every opened link"
        );
        assert_eq!(
            self.halves_dropped.load(SeqCst),
            links * 2,
            "both halves of every link were released"
        );
    }
}

/// How the injected transport behaves for one entry.
#[derive(Default)]
struct Behavior {
    /// The next opened link drops right after a sound-mode write reaches the device, before its confirmation.
    drop_next_write: AtomicBool,
    /// The next sound-mode write and every later frame are dropped, so no confirmation can arrive.
    silent_next_write: AtomicBool,
    /// How long every reconnect waits before the transport opens, so recovery is observable.
    reconnect_delay: Mutex<Duration>,
    /// The open fails before a session exists, with this typed platform result.
    fail_open: Mutex<Option<TransportError>>,
    /// The opener never answers, as a platform discovery that hangs does.
    hang_open: AtomicBool,
    /// The next transport connect fails before a link exists, so the session ends unconfirmed.
    fail_connect: AtomicBool,
    /// The saved address resolves to an A3062 instead of the selected A3954.
    different_model: AtomicBool,
    /// Signals the currently open link to drop, so the session starts its internal recovery.
    link: Mutex<Option<tokio::sync::watch::Sender<bool>>>,
}

impl Behavior {
    fn reconnect_delay(&self) -> Duration {
        *self
            .reconnect_delay
            .lock()
            .expect("the behavior is not poisoned")
    }

    /// Drops the current link. The session then recovers on a new connection.
    fn disconnect(&self) {
        if let Some(link) = self
            .link
            .lock()
            .expect("the behavior is not poisoned")
            .as_ref()
        {
            link.send_replace(true);
        }
    }

    /// Remembers the drop signal of the newest link this behavior serves.
    fn watch_link(&self, link: tokio::sync::watch::Sender<bool>) {
        *self.link.lock().expect("the behavior is not poisoned") = Some(link);
    }
}

/// The injectable opener: it starts the virtual device through a transport that can drop, go silent or be
/// refused, and records what happened. The production opener ([`super::lifecycle::PlatformOpener`]) is the
/// platform path; this keeps the same window and worker code.
struct TestOpener {
    ledger: Arc<Ledger>,
    behaviors: Mutex<HashMap<EntryKey, Arc<Behavior>>>,
}

impl TestOpener {
    fn new(ledger: Arc<Ledger>) -> Self {
        Self {
            ledger,
            behaviors: Mutex::new(HashMap::new()),
        }
    }

    fn behavior(&self, key: EntryKey) -> Arc<Behavior> {
        Arc::clone(
            self.behaviors
                .lock()
                .expect("the behaviors are not poisoned")
                .entry(key)
                .or_default(),
        )
    }

    fn behavior_for(&self, entry: &DeviceEntry) -> Arc<Behavior> {
        self.behavior(key(entry))
    }
}

impl SessionOpener for TestOpener {
    fn open(&self, entry: &DeviceEntry) -> OpenFuture {
        self.ledger.open_attempts.fetch_add(1, SeqCst);
        let behavior = self.behavior_for(entry);
        let ledger = Arc::clone(&self.ledger);
        let id = id(entry);
        Box::pin(async move {
            if behavior.hang_open.load(SeqCst) {
                // A discovery that never answers: only the worker's deadline or a newer request ends it.
                return std::future::pending().await;
            }
            if let Some(error) = *behavior
                .fail_open
                .lock()
                .expect("the behavior is not poisoned")
            {
                return Err(OpenError::Transport(error));
            }
            let provider = TestProvider {
                id,
                ledger,
                behavior,
                connects: AtomicUsize::new(0),
            };
            Ok(SessionRunner::start_with_policy(
                provider,
                test_target(),
                // the same policy the pilot uses for hardware: the session leads the recovery window
                ReconnectPolicy::Internal,
            ))
        })
    }
}

/// The entry's ledger name. It is derived from the made-up address in tests only.
fn id(entry: &DeviceEntry) -> String {
    match entry.source {
        DeviceSource::Virtual => "virtual".to_owned(),
        DeviceSource::Saved(mac) => format!("saved-{:02x}", mac.octets()[5]),
    }
}

fn key(entry: &DeviceEntry) -> EntryKey {
    match entry.source {
        DeviceSource::Virtual => EntryKey::Virtual,
        DeviceSource::Saved(mac) => EntryKey::Saved(mac.octets()[5]),
    }
}

/// The injected transport: the virtual Liberty 4 Pro responder behind a link that can misbehave once.
struct TestProvider {
    id: String,
    ledger: Arc<Ledger>,
    behavior: Arc<Behavior>,
    connects: AtomicUsize,
}

#[async_trait]
impl TransportProvider for TestProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        if self.behavior.fail_connect.swap(false, SeqCst) {
            // The opener resolved the selection, but the session's own RFCOMM connect fails.
            return Err(TransportError::Busy);
        }
        // A reconnect waits, so the recovering stage is visible on the card instead of being coalesced away.
        if self.connects.fetch_add(1, SeqCst) > 0 {
            let delay = self.behavior.reconnect_delay();
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
        }
        let inner = if self.behavior.different_model.load(SeqCst) {
            VirtualA3062.connect(target).await?
        } else {
            VirtualSoundcoreDevice.connect(target).await?
        };
        self.ledger.record(format!("open:{}", self.id));
        self.ledger.links_opened.fetch_add(1, SeqCst);
        Ok(Box::new(TestLink {
            inner,
            id: self.id.clone(),
            ledger: Arc::clone(&self.ledger),
            behavior: Arc::clone(&self.behavior),
        }))
    }
}

struct TestLink {
    inner: Box<dyn TransportLink>,
    id: String,
    ledger: Arc<Ledger>,
    behavior: Arc<Behavior>,
}

impl TransportLink for TestLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let Self {
            inner,
            id,
            ledger,
            behavior,
        } = *self;
        let (tx, rx) = inner.split();
        let (disconnected, disconnected_at) = tokio::sync::watch::channel(false);
        behavior.watch_link(disconnected.clone());
        (
            Box::new(TestTx {
                inner: tx,
                id: id.clone(),
                ledger: Arc::clone(&ledger),
                behavior,
                disconnected,
                faulted: false,
                dropped: false,
            }),
            Box::new(TestRx {
                inner: rx,
                disconnected: disconnected_at,
                ledger,
            }),
        )
    }
}

struct TestTx {
    inner: Box<dyn LinkTx>,
    id: String,
    ledger: Arc<Ledger>,
    behavior: Arc<Behavior>,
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
            self.ledger.mode_writes.fetch_add(1, SeqCst);
            if self.behavior.drop_next_write.swap(false, SeqCst) {
                // The write reaches the device, but the link drops before its confirmation.
                let sent = self.inner.send(data).await;
                self.faulted = true;
                self.ledger.record(format!("drop:{}", self.id));
                self.disconnected.send_replace(true);
                return sent;
            }
            if self.behavior.silent_next_write.swap(false, SeqCst) {
                // No frame reaches the device, so no acknowledgement or read-back can arrive.
                self.dropped = true;
                return Ok(());
            }
        }
        self.inner.send(data).await
    }

    async fn close(&mut self) {
        self.ledger.closes.fetch_add(1, SeqCst);
        self.ledger.record(format!("close:{}", self.id));
        self.inner.close().await;
    }
}

impl Drop for TestTx {
    fn drop(&mut self) {
        self.ledger.halves_dropped.fetch_add(1, SeqCst);
    }
}

struct TestRx {
    inner: Box<dyn LinkRx>,
    disconnected: tokio::sync::watch::Receiver<bool>,
    ledger: Arc<Ledger>,
}

#[async_trait]
impl LinkRx for TestRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        tokio::select! {
            biased;
            _ = self.disconnected.wait_for(|disconnected| *disconnected) => {
                Err(TransportError::Disconnected)
            }
            data = self.inner.recv() => data,
        }
    }
}

impl Drop for TestRx {
    fn drop(&mut self) {
        self.ledger.halves_dropped.fetch_add(1, SeqCst);
    }
}

/// The virtual link is identified from its state response; the target carries no device identifier.
fn test_target() -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: None,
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

/// A made-up saved address. The tests only need it to tell two records apart.
const SAVED_ADDRESS: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x55];

fn saved_entry(address: [u8; 6]) -> DeviceEntry {
    DeviceEntry::saved_a3954(
        "Liberty 4 Pro".to_owned(),
        RedactedMac::from_octets(address),
    )
}

/// The catalog the window starts with: the virtual device, then the given saved records.
fn catalog(saved: Vec<DeviceEntry>) -> Catalog {
    Catalog::new(saved, None)
}

/// Runs `test` against a headless pilot window whose selector opens devices through `opener`.
///
/// The test leaves the pilot itself by calling `super::stop`, so it can assert what leaving released.
fn with_headless_pilot(
    catalog: Catalog,
    opener: TestOpener,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    with_headless_pilot_with(catalog, opener, OPEN_ATTEMPT_TIMEOUT, test);
}

/// Runs `test` against a headless pilot window with an explicit bound on each transport-open attempt.
///
/// A shortened bound lets a hung opener be observed without waiting for the production deadline.
fn with_headless_pilot_with(
    catalog: Catalog,
    opener: TestOpener,
    open_timeout: Duration,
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
    let runtime = super::build_runtime().expect("the pilot runtime starts");
    let dispatch = Arc::new(move |event| {
        let _ = dispatch.send(event);
    });
    super::start_with_open_timeout(&window, runtime, catalog, opener, dispatch, open_timeout)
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

/// Applies the pilot's background events until the first one `selected` accepts arrives. The accepted
/// event is returned without being applied, so a test can dispatch it at a chosen later point.
fn wait_for_event(
    events: &Receiver<Event>,
    description: &str,
    selected: impl Fn(&Event) -> bool,
) -> Event {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let event = events
            .recv_timeout(remaining)
            .unwrap_or_else(|error| panic!("waiting for {description}: {error}"));
        if selected(&event) {
            return event;
        }
        super::dispatch(event);
    }
}

fn wait_for_ready(window: &PilotWindow, events: &Receiver<Event>) {
    wait(window, events, "the confirmed Liberty 4 Pro", |window| {
        window.global::<PilotConnection>().get_ready()
    });
}

/// The saved entry's selector id: the virtual entry is always first.
const SAVED: i32 = 1;

fn device_labels(window: &PilotWindow) -> Vec<String> {
    let devices = window.global::<PilotDevices>().get_devices();
    (0..devices.row_count())
        .map(|row| {
            devices
                .row_data(row)
                .expect("the selector row exists")
                .label
                .to_string()
        })
        .collect()
}

/// No task is left dispatching the window's events once the pilot is left.
fn assert_dispatch_stopped(events: &Receiver<Event>) {
    loop {
        match events.recv_timeout(Duration::from_secs(2)) {
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                panic!("a session task or snapshot subscription outlived the pilot")
            }
        }
    }
}

#[test]
fn the_window_shows_the_confirmed_virtual_liberty_4_pro() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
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

        // the selector starts on the virtual device and links that profile to the transport open result
        let devices = window.global::<PilotDevices>();
        assert_eq!(devices.get_devices().row_count(), 1);
        assert_eq!(devices.get_selected(), 0);
        assert!(!devices.get_opening());
        assert!(!devices.get_open_failed());
        assert_eq!(devices.get_catalog_code().as_str(), "");
        assert!(devices.get_profile().as_str().ends_with("(A3954)"));
        assert!(
            devices.get_open_result().as_str().starts_with("Started("),
            "the typed open result names the profile it opened: {}",
            devices.get_open_result()
        );
        assert!(
            !devices.get_open_result().contains("02:11:22:33:44:55"),
            "the address is never published"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn slint_changes_and_restores_the_confirmed_mode() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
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
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn the_selector_lists_the_virtual_device_and_the_saved_liberty_4_pro() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(
        catalog(vec![saved_entry(SAVED_ADDRESS)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);
            let devices = window.global::<PilotDevices>();
            assert_eq!(devices.get_devices().row_count(), 2);
            let labels = device_labels(window);
            assert!(labels[0].contains("Liberty 4 Pro"), "{}", labels[0]);
            assert!(labels[1].contains("Liberty 4 Pro"), "{}", labels[1]);
            let rows = devices.get_devices();
            assert!(rows.row_data(0).expect("the virtual row").demo);
            assert!(!rows.row_data(1).expect("the saved row").demo);
            assert_eq!(devices.get_selected(), 0, "the virtual device opens first");

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn selecting_a_saved_device_closes_the_previous_transport_first() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(
        catalog(vec![saved_entry(SAVED_ADDRESS)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);

            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(window, events, "the switched saved session", |window| {
                let devices = window.global::<PilotDevices>();
                let connection = window.global::<PilotConnection>();
                devices.get_selected() == SAVED
                    && devices.get_open_result().as_str().starts_with("Started(")
                    && !devices.get_opening()
                    && connection.get_ready()
            });
            assert_eq!(
                ledger.links_opened.load(SeqCst),
                2,
                "the virtual session and the saved one"
            );

            // switching back is serialized the same way
            window.global::<PilotDevices>().invoke_choose(0);
            wait(window, events, "the switched virtual session", |window| {
                let devices = window.global::<PilotDevices>();
                let connection = window.global::<PilotConnection>();
                devices.get_selected() == 0
                    && devices.get_open_result().as_str().starts_with("Started(")
                    && connection.get_ready()
            });
            assert_eq!(ledger.links_opened.load(SeqCst), 3);
            ledger.assert_serialized(&[
                "open:virtual",
                "close:virtual",
                "open:saved-55",
                "close:saved-55",
                "open:virtual",
            ]);

            super::stop();
            ledger.assert_released(3);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn reopening_the_same_device_waits_for_its_previous_transport() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        assert_eq!(ledger.links_opened.load(SeqCst), 1);

        window.global::<PilotDevices>().invoke_reopen();
        // the pilot resets the card before it closes the old session, so wait for that first
        wait(window, events, "the reopen to start", |window| {
            !window.global::<PilotConnection>().get_ready()
        });
        wait_for_ready(window, events);
        assert_eq!(ledger.links_opened.load(SeqCst), 2);
        ledger.assert_serialized(&["open:virtual", "close:virtual", "open:virtual"]);

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn a_failed_transport_open_keeps_its_typed_result_and_profile() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let saved = opener.behavior(EntryKey::Saved(0x55));
    *saved
        .fail_open
        .lock()
        .expect("the behavior is not poisoned") = Some(TransportError::DeviceNotFound);
    with_headless_pilot(
        catalog(vec![saved_entry(SAVED_ADDRESS)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);

            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(window, events, "the refused saved open", |window| {
                window.global::<PilotDevices>().get_open_failed()
            });
            let devices = window.global::<PilotDevices>();
            assert_eq!(devices.get_selected(), SAVED);
            assert!(!devices.get_opening());
            let result = devices.get_open_result().to_string();
            assert!(
                result.starts_with("Failed("),
                "the typed result names the failure: {result}"
            );
            assert!(
                result.contains("(A3954)"),
                "the typed result carries the profile metadata: {result}"
            );
            assert!(
                result.contains("Transport(DeviceNotFound)"),
                "the typed result names the transport cause: {result}"
            );
            assert_eq!(
                window.global::<PilotConnection>().get_state(),
                PilotConnectionState::Idle,
                "no session exists for a refused open"
            );
            assert!(!window.global::<PilotConnection>().get_ready());
            assert!(
                !window.global::<PilotMode>().get_available(),
                "a refused open leaves no session to write to"
            );
            // the previous session was closed before the refused attempt; a refused open records no transport
            ledger.assert_serialized(&["open:virtual", "close:virtual"]);
            assert_eq!(ledger.links_opened.load(SeqCst), 1);
            assert_eq!(ledger.closes.load(SeqCst), 1);

            // the same selection can be tried again once the platform finds the device
            *saved
                .fail_open
                .lock()
                .expect("the behavior is not poisoned") = None;
            window.global::<PilotDevices>().invoke_reopen();
            wait(window, events, "the recovered saved open", |window| {
                let devices = window.global::<PilotDevices>();
                devices.get_open_result().as_str().starts_with("Started(")
                    && window.global::<PilotConnection>().get_ready()
            });
            assert_eq!(ledger.links_opened.load(SeqCst), 2);

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn a_dropped_link_recovers_with_the_last_snapshot_and_a_typed_write_result() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    virtual_behavior.drop_next_write.store(true, SeqCst);
    *virtual_behavior
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_secs(1);
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::Normal);

        // the interrupted write keeps its typed result and the card keeps the last confirmed snapshot
        wait(window, events, "the dropped write", |window| {
            let mode = window.global::<PilotMode>();
            let connection = window.global::<PilotConnection>();
            mode.get_outcome() == PilotOutcome::Disconnected
                && !mode.get_busy()
                && connection.get_state() == PilotConnectionState::Recovering
        });
        {
            let mode = window.global::<PilotMode>();
            assert_eq!(
                mode.get_current(),
                PilotModeKind::NoiseCanceling,
                "the last confirmed mode stays on screen while recovering"
            );
            assert_eq!(
                mode.get_outcome_code().as_str(),
                "CommandError::Disconnected"
            );
            assert!(
                !mode.get_available(),
                "a recovering session is not writable"
            );

            let connection = window.global::<PilotConnection>();
            assert!(
                connection
                    .get_outcome_code()
                    .as_str()
                    .starts_with("Reconnecting("),
                "the recovery state names what it is recovering from: {}",
                connection.get_outcome_code()
            );
            assert_eq!(connection.get_model().as_str(), "A3954");
            assert_eq!(connection.get_left_battery(), 96);
            assert_eq!(connection.get_right_battery(), 98);
        }

        // the session reconnects, synchronizes fresh state and only then offers writes again
        wait(window, events, "the recovered session", |window| {
            window.global::<PilotConnection>().get_ready()
        });
        {
            let mode = window.global::<PilotMode>();
            assert!(
                mode.get_available(),
                "writes return after fresh synchronization"
            );
            assert_eq!(
                mode.get_current(),
                PilotModeKind::NoiseCanceling,
                "the recovered session reports the fresh device state"
            );
        }
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::Normal);
        wait(
            window,
            events,
            "the applied mode after recovery",
            |window| {
                let mode = window.global::<PilotMode>();
                mode.get_current() == PilotModeKind::Normal
                    && mode.get_outcome() == PilotOutcome::Applied
                    && !mode.get_busy()
            },
        );

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn a_missed_confirmation_keeps_the_last_confirmed_mode_and_a_typed_result() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    opener
        .behavior(EntryKey::Virtual)
        .silent_next_write
        .store(true, SeqCst);
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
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
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn a_device_switch_while_recovering_closes_the_recovering_transport_first() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let recovering = opener.behavior(EntryKey::Virtual);
    recovering.drop_next_write.store(true, SeqCst);
    // the reconnect attempt never finishes before the switch, so it cannot open a second link
    *recovering
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_secs(30);
    with_headless_pilot(
        catalog(vec![saved_entry(SAVED_ADDRESS)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);
            window
                .global::<PilotMode>()
                .invoke_choose(PilotModeKind::Normal);
            wait(window, events, "the recovering session", |window| {
                window.global::<PilotConnection>().get_state() == PilotConnectionState::Recovering
            });

            // a device switch during recovery closes the recovering session before it opens the next one
            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(window, events, "the switched saved session", |window| {
                let devices = window.global::<PilotDevices>();
                devices.get_selected() == SAVED
                    && devices.get_open_result().as_str().starts_with("Started(")
                    && window.global::<PilotConnection>().get_ready()
            });
            ledger.assert_serialized(&[
                "open:virtual",
                "drop:virtual",
                "close:virtual",
                "open:saved-55",
            ]);

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn leaving_the_pilot_while_recovering_releases_the_transport() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let recovering = opener.behavior(EntryKey::Virtual);
    recovering.drop_next_write.store(true, SeqCst);
    // the reconnect attempt is still waiting when the pilot is left, so no second link is opened
    *recovering
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_secs(30);
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::Normal);
        wait(window, events, "the recovering session", |window| {
            window.global::<PilotConnection>().get_state() == PilotConnectionState::Recovering
        });

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn a_late_applied_result_does_not_overwrite_a_reconnected_confirmed_view() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    with_headless_pilot(catalog(Vec::new()), opener, move |window, events| {
        wait_for_ready(window, events);
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::Normal);

        // Hold the command's applied result before the card sees it. A result generated before a
        // reconnect may be dispatched after the fresh view; it must not stamp the current mode.
        let mut held = None;
        let deadline = Instant::now() + Duration::from_secs(10);
        while held.is_none() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = events
                .recv_timeout(remaining)
                .expect("the applied mode result");
            let applied = matches!(
                &event,
                Event::ModeFinished {
                    report: Report::Outcome(outcome),
                    ..
                } if matches!(outcome.as_ref(), CommandOutcome::Applied(_))
            );
            if applied {
                held = Some(event);
            } else {
                super::dispatch(event);
            }
        }

        // The link drops and the session reconnects on a new connection generation. The virtual
        // device starts its new link in noise canceling, so the fresh snapshot contradicts the
        // held result, which described normal mode on the previous connection.
        virtual_behavior.disconnect();
        wait(window, events, "the recovering session", |window| {
            window.global::<PilotConnection>().get_state() == PilotConnectionState::Recovering
        });
        wait(window, events, "the reconnected session", |window| {
            window.global::<PilotConnection>().get_ready()
        });
        let mode = window.global::<PilotMode>();
        assert_eq!(
            mode.get_current(),
            PilotModeKind::NoiseCanceling,
            "the current mode follows the reconnected session's snapshot"
        );
        assert_eq!(
            mode.get_outcome(),
            PilotOutcome::Pending,
            "the session still owes the window a result"
        );
        assert!(mode.get_busy());

        // The delayed result belongs to the operation, and the fresh view owns the current mode.
        super::dispatch(held.expect("the held command result"));
        let mode = window.global::<PilotMode>();
        assert_eq!(
            mode.get_current(),
            PilotModeKind::NoiseCanceling,
            "a late result of the previous connection cannot overwrite the confirmed view"
        );
        assert_eq!(mode.get_outcome(), PilotOutcome::Applied);
        assert!(!mode.get_busy());

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn an_old_ready_cannot_confirm_the_newly_selected_profile() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(
        catalog(vec![saved_entry(SAVED_ADDRESS)]),
        opener,
        |window, events| {
            let previous_ready = wait_for_event(events, "the previous session's Ready", |event| {
                matches!(
                    event,
                    Event::ViewChanged { view, .. }
                        if matches!(&view.connection, openscl4_session::ConnectionState::Ready(_))
                )
            });
            assert!(!window.global::<PilotDevices>().get_opening());
            window.global::<PilotDevices>().invoke_choose(SAVED);
            let before = window.global::<PilotDevices>().get_open_result();
            assert!(before.starts_with("Opening("));

            super::dispatch(previous_ready);
            let after = window.global::<PilotDevices>().get_open_result();
            let ready = window.global::<PilotConnection>().get_ready();
            super::stop();

            assert_eq!(before, after);
            assert!(!ready);
        },
    );
}

#[test]
fn a_command_between_the_new_selection_and_its_opening_never_reaches_the_old_session() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(
        catalog(vec![saved_entry(SAVED_ADDRESS)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);
            assert_eq!(ledger.mode_writes.load(SeqCst), 0);

            // The selection moves to the saved record before the worker closes the virtual session.
            window.global::<PilotDevices>().invoke_choose(SAVED);
            assert_eq!(window.global::<PilotDevices>().get_selected(), SAVED);
            assert!(window.global::<PilotDevices>().get_opening());
            assert!(
                !window.global::<PilotMode>().get_available(),
                "command admission closes with the selection, not with the background Opening"
            );

            // A command in this window must not be submitted into the session that is about to close.
            window
                .global::<PilotMode>()
                .invoke_choose(PilotModeKind::Normal);
            let mode = window.global::<PilotMode>();
            assert_eq!(
                mode.get_outcome(),
                PilotOutcome::None,
                "no command was accepted for the previous session"
            );
            assert!(!mode.get_busy());

            // The switch still finishes on the selected profile.
            wait(window, events, "the switched saved session", |window| {
                let devices = window.global::<PilotDevices>();
                devices.get_selected() == SAVED
                    && devices.get_open_result().as_str().starts_with("Started(")
                    && window.global::<PilotConnection>().get_ready()
            });
            assert_eq!(
                ledger.mode_writes.load(SeqCst),
                0,
                "no mode write reached any transport"
            );
            ledger.assert_serialized(&["open:virtual", "close:virtual", "open:saved-55"]);

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn the_selected_profile_cannot_be_confirmed_by_a_different_model() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    opener
        .behavior(EntryKey::Saved(SAVED_ADDRESS[5]))
        .different_model
        .store(true, SeqCst);
    with_headless_pilot(
        catalog(vec![saved_entry(SAVED_ADDRESS)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);
            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(window, events, "the selected profile's result", |window| {
                let result = window.global::<PilotDevices>().get_open_result();
                result.starts_with("Started(") || result.starts_with("Failed(")
            });
            let devices = window.global::<PilotDevices>();
            assert_eq!(
                window.global::<PilotConnection>().get_model().as_str(),
                "A3062"
            );
            assert_eq!(
                devices.get_open_result().as_str(),
                "Failed(Liberty 4 Pro (A3954), ProfileMismatch { expected: A3954, actual: A3062 })"
            );
            assert!(!window.global::<PilotMode>().get_available());

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn a_session_that_fails_to_open_keeps_a_profile_bound_typed_result() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    opener
        .behavior(EntryKey::Saved(0x55))
        .fail_connect
        .store(true, SeqCst);
    with_headless_pilot(
        catalog(vec![saved_entry(SAVED_ADDRESS)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);
            window.global::<PilotDevices>().invoke_choose(SAVED);

            // The result is explicit and profile-bound while the transport and the session are opening.
            let devices = window.global::<PilotDevices>();
            assert!(devices.get_opening());
            let opening = devices.get_open_result().to_string();
            assert!(
                opening.starts_with("Opening("),
                "the in-progress result is typed: {opening}"
            );
            assert!(
                opening.contains("(A3954)"),
                "the in-progress result names its profile: {opening}"
            );
            assert!(!devices.get_open_failed());

            // The opener resolves the selection, but the session's own RFCOMM connect fails.
            wait(window, events, "the failed session open", |window| {
                window.global::<PilotDevices>().get_open_failed()
            });
            let devices = window.global::<PilotDevices>();
            let result = devices.get_open_result().to_string();
            assert!(
                result.starts_with("Failed("),
                "the typed result names the failure: {result}"
            );
            assert!(
                result.contains("(A3954)"),
                "the typed result carries the profile metadata: {result}"
            );
            assert!(
                !result.contains("Started"),
                "a failed open never leaves a stale started result: {result}"
            );
            assert!(
                result.contains("Session(Transport"),
                "the result names the session failure: {result}"
            );
            assert_eq!(devices.get_selected(), SAVED);
            assert!(!devices.get_opening());
            assert_eq!(
                window.global::<PilotConnection>().get_state(),
                PilotConnectionState::Disconnected,
                "no confirmed session exists for the failed open"
            );
            assert!(!window.global::<PilotMode>().get_available());
            assert_eq!(
                ledger.links_opened.load(SeqCst),
                1,
                "the failed session attempt opened no additional link"
            );

            // The same selection opens again once the transport answers.
            window.global::<PilotDevices>().invoke_reopen();
            wait(window, events, "the recovered saved session", |window| {
                let devices = window.global::<PilotDevices>();
                devices.get_open_result().as_str().starts_with("Started(")
                    && window.global::<PilotConnection>().get_ready()
            });
            assert_eq!(ledger.links_opened.load(SeqCst), 2);

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn leaving_cancels_a_hung_discovery_and_starts_the_queued_open() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    opener
        .behavior(EntryKey::Virtual)
        .hang_open
        .store(true, SeqCst);
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        // The first attempt is stuck in platform discovery; a queued open replaces it.
        window.global::<PilotDevices>().invoke_reopen();
        let event = wait_for_event(events, "the queued open attempt", |event| {
            matches!(event, Event::Opening { epoch: 2, .. })
        });
        assert!(
            matches!(event, Event::Opening { epoch: 2, .. }),
            "the queued open replaced the abandoned one"
        );

        // Leaving must not wait for the discovery that never answers.
        let started = Instant::now();
        super::stop();
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(4),
            "leaving waited for the hung discovery: {elapsed:?}"
        );
        assert_eq!(
            ledger.open_attempts.load(SeqCst),
            2,
            "the hung attempt was abandoned and the queued one started"
        );
        ledger.assert_released(0);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn a_hung_discovery_times_out_and_the_next_open_is_handled() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    virtual_behavior.hang_open.store(true, SeqCst);
    with_headless_pilot_with(
        catalog(Vec::new()),
        opener,
        Duration::from_millis(100),
        move |window, events| {
            // The attempt expires with its own typed result instead of blocking the worker.
            wait(window, events, "the timed-out open", |window| {
                let devices = window.global::<PilotDevices>();
                devices.get_open_failed() && !devices.get_opening()
            });
            let devices = window.global::<PilotDevices>();
            let result = devices.get_open_result().to_string();
            assert!(
                result.starts_with("Failed("),
                "the timed-out open has a typed result: {result}"
            );
            assert!(
                result.contains("(A3954)"),
                "the timed-out result names its profile: {result}"
            );
            assert!(
                result.contains("Timeout"),
                "the timed-out result names the open deadline: {result}"
            );
            assert_eq!(devices.get_selected(), 0);

            // The worker still handles the next request after the abandoned discovery.
            virtual_behavior.hang_open.store(false, SeqCst);
            window.global::<PilotDevices>().invoke_reopen();
            wait_for_ready(window, events);
            assert_eq!(ledger.open_attempts.load(SeqCst), 2);
            assert!(
                window
                    .global::<PilotDevices>()
                    .get_open_result()
                    .as_str()
                    .starts_with("Started(")
            );

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn an_unreadable_saved_list_still_offers_the_virtual_device() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(
        Catalog::new(Vec::new(), Some(CatalogError::Database)),
        opener,
        |window, events| {
            wait_for_ready(window, events);
            let devices = window.global::<PilotDevices>();
            assert_eq!(
                devices.get_catalog_code().as_str(),
                "SavedDevices(Database)"
            );
            assert_eq!(devices.get_devices().row_count(), 1);

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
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
