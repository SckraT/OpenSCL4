//! Headless end-to-end coverage of the closed pilot's Slint path and its serialized session lifecycle.
//!
//! The virtual Liberty 4 Pro or a model-specific virtual record is opened through the window's own `PilotDevices`,
//! `PilotConnection`, `PilotMode`, `PilotEq`, `PilotProfiles` and `PilotPresets` globals. The device selector is
//! exercised through the injected test transport: a saved entry switches devices, a repeated connect reopens the
//! same one, and both are checked against the order in which the transports were opened and closed. A dropped link
//! recovers with the last confirmed snapshot on screen, the interrupted write keeps its typed result and writes
//! become available again only after the recovered session synchronized. A late command result from the previous
//! connection is ignored, and a command issued between the selection and the background `Opening` never reaches
//! the session that is about to close. An open the platform refuses before a session exists keeps its profile and
//! typed result, and so does an open whose session fails to connect; the result stays in progress until the
//! session confirms the profile. A hung discovery is cancelled by leaving or replaced by a queued open, and its
//! bounded deadline produces a typed result instead of blocking the worker. The audio globals cover the mode, a
//! live band, the discrete curve, saved profiles and quick presets, the acknowledgement-only A3909 and the
//! refused-before-a-frame A3949. The window lifecycle is driven through the injected notification-area presence:
//! a close with a hosted tray hides the window and keeps the one session, a restore and a second start show the
//! fresh confirmed snapshot without another connection, losing the tray host brings back only a window the user
//! closed into the tray (a visible, background or hand-minimized window is not shown, raised or un-minimized), and a
//! close without a hosted tray or the tray's Quit ends the app, after which stopping it releases the virtual link,
//! so no session task, transport half or snapshot subscription is left behind. No Bluetooth and no display are
//! needed.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::Path,
    rc::Rc,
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
use openscl4_models::{
    A3909_EQUALIZER_COMMAND, A3949_EQUALIZER_COMMAND, EQUALIZER_COMMAND, ModelDriver,
    SOUND_MODE_COMMAND,
};
use openscl4_protocol::FrameDecoder;
use openscl4_session::{
    CommandError, CommandOutcome, ConnectionState, EqualizerSetting, ReconnectPolicy, SessionRunner,
};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{VirtualA3062, VirtualA3909, VirtualA3949, VirtualSoundcoreDevice};
use slint::platform::{
    Platform, PlatformError, WindowAdapter,
    software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
};
use slint::{ComponentHandle, Model};

use crate::app::tray::{TrayBinding, TrayHandlers, TraySession, TrayStatus};
use crate::config::Settings;

use super::{
    Event, WindowSetup,
    audio::{Area, End, Report, Setup},
    devices::{Catalog, CatalogError, DeviceEntry, DeviceSource},
    lifecycle::{OPEN_ATTEMPT_TIMEOUT, OpenError, OpenFuture, SessionOpener},
    profiles::Store,
    ui::{
        PilotConnection, PilotConnectionState, PilotDevices, PilotEq, PilotLibraryItem, PilotMode,
        PilotModeKind, PilotOutcome, PilotPresets, PilotProfiles, PilotWindow,
    },
};

thread_local! {
    /// How often the pilot asked the platform to present its window (show, un-minimize and focus). A headless window
    /// has no window manager and no focus, so a lifecycle test observes the request instead of the raised window.
    static PRESENTATIONS: Cell<usize> = const { Cell::new(0) };
}

/// How many times the pilot asked the platform to present its window.
fn presentations() -> usize {
    PRESENTATIONS.with(Cell::get)
}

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
    /// Equalizer writes a transport was asked to send, before any refusal was applied.
    equalizer_writes: AtomicUsize,
    /// Equalizer acknowledgements the device sent back, so a test can tell a settled position from one whose
    /// acknowledgement has not arrived yet.
    equalizer_acks: AtomicUsize,
    /// Every outbound command, so a test can assert that a rejected action sent no frame at all.
    commands: Mutex<Vec<[u8; 2]>>,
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

    fn commands(&self) -> Vec<[u8; 2]> {
        self.commands
            .lock()
            .expect("the ledger is not poisoned")
            .clone()
    }

    /// How many equalizer acknowledgements the virtual device sent back.
    fn equalizer_acks(&self) -> usize {
        self.equalizer_acks.load(SeqCst)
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
    /// The virtual device this entry answers as; `None` is the Liberty 4 Pro.
    device: Mutex<Option<TestDevice>>,
    /// The next equalizer write is swallowed, so the device keeps its old curve and the read-back mismatches.
    drop_equalizer: AtomicBool,
    /// Signals the currently open link to drop, so the session starts its internal recovery.
    link: Mutex<Option<tokio::sync::watch::Sender<bool>>>,
}

/// The virtual devices the injected transport can answer as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TestDevice {
    A3909,
    A3949,
}

impl TestDevice {
    /// The command the model's equalizer write uses, so the transport can count or swallow it.
    const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3909 => A3909_EQUALIZER_COMMAND,
            Self::A3949 => A3949_EQUALIZER_COMMAND,
        }
    }
}

impl Behavior {
    fn reconnect_delay(&self) -> Duration {
        *self
            .reconnect_delay
            .lock()
            .expect("the behavior is not poisoned")
    }

    fn device(&self) -> Option<TestDevice> {
        *self.device.lock().expect("the behavior is not poisoned")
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
        let inner = match self.behavior.device() {
            Some(TestDevice::A3909) => VirtualA3909.connect(target).await?,
            Some(TestDevice::A3949) => VirtualA3949.connect(target).await?,
            None if self.behavior.different_model.load(SeqCst) => {
                VirtualA3062.connect(target).await?
            }
            None => VirtualSoundcoreDevice.connect(target).await?,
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
        let device = behavior.device();
        (
            Box::new(TestTx {
                inner: tx,
                id: id.clone(),
                ledger: Arc::clone(&ledger),
                behavior,
                device,
                disconnected,
                faulted: false,
                dropped: false,
            }),
            Box::new(TestRx {
                inner: rx,
                disconnected: disconnected_at,
                ledger,
                device,
                decoder: FrameDecoder::default(),
            }),
        )
    }
}

struct TestTx {
    inner: Box<dyn LinkTx>,
    id: String,
    ledger: Arc<Ledger>,
    behavior: Arc<Behavior>,
    /// The virtual device behind this link, so its equalizer write can be recognized.
    device: Option<TestDevice>,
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
        let command = command(&data);
        if let Some(command) = command {
            self.ledger
                .commands
                .lock()
                .expect("the ledger is not poisoned")
                .push(command);
        }
        let equalizer_command = match self.device {
            Some(device) => device.equalizer_command(),
            None => EQUALIZER_COMMAND,
        };
        if command == Some(equalizer_command) {
            self.ledger.equalizer_writes.fetch_add(1, SeqCst);
            if self.behavior.drop_equalizer.swap(false, SeqCst) {
                // The write never reaches the device, so its state keeps the old curve and the read-back
                // after the missed acknowledgement mismatches the requested one.
                return Ok(());
            }
        }
        if command == Some(SOUND_MODE_COMMAND) {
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
    /// The virtual device behind this link, so its equalizer acknowledgement can be recognized.
    device: Option<TestDevice>,
    /// Inbound frames may span reads, so one decoder follows the link for its whole life.
    decoder: FrameDecoder,
}

#[async_trait]
impl LinkRx for TestRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        let data = tokio::select! {
            biased;
            _ = self.disconnected.wait_for(|disconnected| *disconnected) => {
                Err(TransportError::Disconnected)
            }
            data = self.inner.recv() => data,
        }?;
        if let Some(device) = self.device {
            self.decoder.push(&data);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                if frame.command == device.equalizer_command() {
                    self.ledger.equalizer_acks.fetch_add(1, SeqCst);
                }
            }
        }
        Ok(data)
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

/// A saved record of another pilot model. The production selector only offers the Liberty 4 Pro; the tests
/// build the entry directly so the A3949 and A3909 contract scenarios run through the same window and worker.
fn model_entry(model: ModelDriver) -> DeviceEntry {
    DeviceEntry {
        id: 0,
        label: format!("Test {}", model.code()),
        model,
        demo: false,
        source: DeviceSource::Saved(RedactedMac::from_octets(SAVED_ADDRESS)),
    }
}

/// The confirmed equalizer curve the card publishes, in tenths of a decibel.
fn confirmed_gains(window: &PilotWindow) -> Vec<i32> {
    let model = window.global::<PilotEq>().get_confirmed();
    (0..model.row_count())
        .map(|row| model.row_data(row).expect("the confirmed band exists"))
        .collect()
}

/// The shown equalizer curve the card publishes, in tenths of a decibel.
fn shown_gains(window: &PilotWindow) -> Vec<i32> {
    let model = window.global::<PilotEq>().get_bands();
    (0..model.row_count())
        .map(|row| model.row_data(row).expect("the shown band exists").gain)
        .collect()
}

/// The names of the saved profiles or presets the card publishes.
fn library_names(items: slint::ModelRc<PilotLibraryItem>) -> Vec<String> {
    (0..items.row_count())
        .map(|row| {
            items
                .row_data(row)
                .expect("the library item exists")
                .name
                .to_string()
        })
        .collect()
}

/// Events one entry of the saved profile or preset list.
fn library_item(items: slint::ModelRc<PilotLibraryItem>, index: usize) -> PilotLibraryItem {
    items.row_data(index).expect("the library item exists")
}

/// Applies the pilot's background events for a while, so a delayed result would be seen if one arrived.
fn settle(events: &Receiver<Event>, duration: Duration) {
    let deadline = Instant::now() + duration;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return;
        }
        match events.recv_timeout(remaining) {
            Ok(event) => super::dispatch(event),
            Err(_) => return,
        }
    }
}

/// The catalog the window starts with: the virtual device, then the given saved records.
fn catalog(saved: Vec<DeviceEntry>) -> Catalog {
    Catalog::new(saved, None)
}

/// Runs `test` against a headless pilot window whose selector opens devices through `opener`.
///
/// The test leaves the pilot itself by calling `super::stop`, so it can assert what leaving released. The window
/// starts with no notification area, as on a platform where nothing hosts the tray.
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
    run_headless_pilot(
        catalog,
        opener,
        open_timeout,
        TrayBinding::presence(false, false, true),
        test,
    );
}

/// Runs `test` against a headless pilot whose notification area has the given presence. The lifecycle scenarios
/// inject it directly, so closing, restoring and quitting run without a real tray or display.
fn with_headless_pilot_and_tray(
    catalog: Catalog,
    opener: TestOpener,
    tray: TrayBinding,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    run_headless_pilot(catalog, opener, OPEN_ATTEMPT_TIMEOUT, tray, test);
}

/// A headless pilot window, the platform that renders it and the channel its background events arrive on.
struct HeadlessWindow {
    window: PilotWindow,
    events: Receiver<Event>,
    dispatch: super::Dispatch,
}

/// Makes the headless window every test runs: a minimal software renderer, no display and its own event channel.
fn headless_window() -> HeadlessWindow {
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
    let dispatch = Arc::new(move |event| {
        let _ = dispatch.send(event);
    });
    HeadlessWindow {
        window,
        events,
        dispatch,
    }
}

/// The shared body of the harness: a window, the injected opener and the event channel of one test.
fn run_headless_pilot(
    catalog: Catalog,
    opener: TestOpener,
    open_timeout: Duration,
    tray: TrayBinding,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    let HeadlessWindow {
        window,
        events,
        dispatch,
    } = headless_window();
    PRESENTATIONS.with(|count| count.set(0));
    let runtime = super::build_runtime().expect("the pilot runtime starts");
    // Every test opens its own store in a temporary directory, so no test reads or writes the user's profiles.
    let directory = tempfile::tempdir().expect("temporary profile directory");
    let library = Store::open(openscl4_profiles::ProfileStore::new(
        directory.path().join("profiles.json"),
    ));
    super::start_with_open_timeout(
        &window,
        runtime,
        catalog,
        opener,
        dispatch,
        open_timeout,
        WindowSetup {
            tray,
            audio: Setup {
                library,
                numbers: crate::equalizer::Numbers::default(),
            },
            end_event_loop: Box::new(|| {}),
            // A restore shows the window and asks the platform to raise it; the request is what the headless tests
            // can observe of the focus a real window would get.
            present: Box::new(|window| {
                PRESENTATIONS.with(|count| count.set(count.get() + 1));
                super::present_window(window);
            }),
        },
    )
    .expect("the pilot starts");
    test(&window, &events);
}

/// What the production start asked of the environment, so a test can check the real wiring instead of a copy of it.
struct TestEnvironment {
    /// Whether this start is the first one for the config folder.
    first: bool,
    prepared: Cell<usize>,
    claims: Cell<usize>,
    /// The callback [`super::launch`] hands to the single-instance claim.
    show: RefCell<Option<fn()>>,
    tray_settings: RefCell<Option<Settings>>,
    tray_handlers: RefCell<Option<TrayHandlers>>,
    watches: Cell<usize>,
    end_requests: Rc<Cell<usize>>,
}

impl TestEnvironment {
    fn new(first: bool) -> Self {
        Self {
            first,
            prepared: Cell::new(0),
            claims: Cell::new(0),
            show: RefCell::new(None),
            tray_settings: RefCell::new(None),
            tray_handlers: RefCell::new(None),
            watches: Cell::new(0),
            end_requests: Rc::new(Cell::new(0)),
        }
    }

    /// The show callback the production claim received, for a test that simulates another start of the app.
    fn show_callback(&self) -> fn() {
        self.show.borrow().expect("the start claimed the app")
    }

    /// Invokes the Open item of the menu the production start built.
    fn open_menu(&self) {
        let handlers = self.tray_handlers.borrow();
        let handlers = handlers.as_ref().expect("the start built the tray menu");
        (handlers.open)();
    }

    /// Invokes the Quit item of the menu the production start built.
    fn quit_menu(&self) {
        let handlers = self.tray_handlers.borrow();
        let handlers = handlers.as_ref().expect("the start built the tray menu");
        (handlers.quit)();
    }

    /// Invokes the Connect item of the menu the production start built.
    fn connect_menu(&self) {
        let handlers = self.tray_handlers.borrow();
        let handlers = handlers.as_ref().expect("the start built the tray menu");
        let connect = handlers.connect.as_ref().expect("the start wired Connect");
        connect();
    }

    /// How often the app asked the event loop to end.
    fn end_requests(&self) -> usize {
        self.end_requests.get()
    }
}

impl super::PilotEnvironment for TestEnvironment {
    fn prepare_process(&self) {
        self.prepared.set(self.prepared.get() + 1);
    }

    fn claim(&self, _config_dir: &Path, show: fn()) -> bool {
        self.claims.set(self.claims.get() + 1);
        *self.show.borrow_mut() = Some(show);
        self.first
    }

    fn tray(&self, settings: &Settings, handlers: TrayHandlers) -> TrayBinding {
        *self.tray_settings.borrow_mut() = Some(settings.clone());
        *self.tray_handlers.borrow_mut() = Some(handlers);
        TrayBinding::presence(settings.tray, settings.tray, settings.close_to_tray)
    }

    fn watch_tray(
        &self,
        _runtime: &tokio::runtime::Handle,
        _report: impl Fn(TrayStatus) + Send + 'static,
    ) -> Option<tokio::task::JoinHandle<()>> {
        self.watches.set(self.watches.get() + 1);
        None
    }

    fn end_event_loop(&self) -> Box<dyn Fn()> {
        let requests = Rc::clone(&self.end_requests);
        Box::new(move || requests.set(requests.get() + 1))
    }
}

/// The settings a production start reads. English is explicit, so the machine's locale cannot change the translated
/// strings the other tests in this binary expect.
fn production_settings(settings: &str) -> String {
    format!("language = \"en\"\n{settings}")
}

/// Serializes the tests that run a production start, because selecting the app language is process-wide.
static PRODUCTION_START: Mutex<()> = Mutex::new(());

/// Runs the production start wiring against a headless window, a temporary config folder with `settings` and the
/// injected opener, then hands the window and its events to `test`.
fn with_production_start(
    environment: &TestEnvironment,
    settings: &str,
    opener: TestOpener,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    let _one_start = PRODUCTION_START
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let HeadlessWindow {
        window,
        events,
        dispatch,
    } = headless_window();
    let directory = tempfile::tempdir().expect("temporary config directory");
    std::fs::write(
        directory.path().join("openscl4-config.toml"),
        production_settings(settings),
    )
    .expect("write the pilot settings");
    assert!(
        super::launch(&window, directory.path(), dispatch, opener, environment)
            .expect("the pilot starts"),
        "the first start runs the pilot"
    );
    test(&window, &events);
}

/// Runs the production start of a later instance, which ends without a session, and returns whether it started the
/// pilot. The window it made is dropped.
fn start_later_instance(environment: &TestEnvironment, settings: &str, opener: TestOpener) -> bool {
    let _one_start = PRODUCTION_START
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let HeadlessWindow {
        window,
        events: _,
        dispatch,
    } = headless_window();
    let directory = tempfile::tempdir().expect("temporary config directory");
    std::fs::write(
        directory.path().join("openscl4-config.toml"),
        production_settings(settings),
    )
    .expect("write the pilot settings");
    super::launch(&window, directory.path(), dispatch, opener, environment)
        .expect("the later start ends")
}

/// The session the pilot's notification area currently shows.
fn tray_session() -> TraySession {
    let mut session = None;
    super::with_pilot(|pilot| session = Some(pilot.tray.session().clone()));
    session.expect("the pilot runs")
}

/// Closes the window as its title bar's close button does.
fn close_window(window: &PilotWindow) {
    window
        .window()
        .dispatch_event(slint::platform::WindowEvent::CloseRequested);
}

/// Whether the pilot asked the event loop to end; the run stops the pilot after the loop returns.
fn exit_requested() -> bool {
    super::PILOT.with(|cell| cell.borrow().as_ref().is_some_and(|pilot| pilot.exiting))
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

/// Applies the pilot's events until the session is ready and returns the confirmed view's attempt and snapshot.
/// A test that needs to compare a command result with the snapshot it was submitted from uses this instead of
/// [`wait_for_ready`], which keeps no reference to the view.
fn wait_for_confirmed_view(
    window: &PilotWindow,
    events: &Receiver<Event>,
) -> (u64, Arc<openscl4_session::SessionView>) {
    let deadline = Instant::now() + Duration::from_secs(15);
    let mut confirmed = None;
    loop {
        if window.global::<PilotConnection>().get_ready()
            && let Some(confirmed) = confirmed.take()
        {
            return confirmed;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        let event = events
            .recv_timeout(remaining)
            .unwrap_or_else(|error| panic!("waiting for the confirmed view: {error}"));
        if let Event::ViewChanged { epoch, view } = &event
            && matches!(view.connection, ConnectionState::Ready(_))
        {
            confirmed = Some((*epoch, Arc::clone(view)));
        }
        super::dispatch(event);
    }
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
fn closing_the_window_with_a_hosted_tray_keeps_the_session_and_hides_the_window() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, true),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);

            close_window(window);
            assert!(
                !window.window().is_visible(),
                "closing hides the window into the notification area"
            );
            assert!(!exit_requested(), "the app stays in the notification area");

            // The session is untouched by the close: nothing is closed and no second transport is opened.
            settle(events, Duration::from_millis(200));
            assert!(window.global::<PilotConnection>().get_ready());
            assert_eq!(ledger.links_opened.load(SeqCst), 1);
            assert_eq!(ledger.closes.load(SeqCst), 0);

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn restoring_the_window_shows_the_fresh_confirmed_snapshot_without_another_connection() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, true),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);
            close_window(window);
            assert!(!window.window().is_visible());

            // The session keeps publishing while the window is with the notification area, so the card follows the
            // device rather than the snapshot it had when it was hidden.
            window
                .global::<PilotMode>()
                .invoke_choose(PilotModeKind::Normal);
            wait(window, events, "the applied mode while hidden", |window| {
                let mode = window.global::<PilotMode>();
                mode.get_current() == PilotModeKind::Normal
                    && mode.get_outcome() == PilotOutcome::Applied
                    && !mode.get_busy()
            });

            // The tray's Open item and a second start of the app both come through this callback.
            super::show_from_elsewhere();
            assert!(window.window().is_visible(), "the window is shown again");
            assert_eq!(presentations(), 1, "restoring presents the window once");
            assert!(window.global::<PilotConnection>().get_ready());
            assert_eq!(
                window.global::<PilotConnection>().get_left_battery(),
                96,
                "the confirmed snapshot is still shown"
            );
            assert_eq!(
                window.global::<PilotMode>().get_current(),
                PilotModeKind::Normal,
                "the mode confirmed while hidden is shown, not the one from before hiding"
            );
            assert_eq!(
                ledger.links_opened.load(SeqCst),
                1,
                "restoring reuses the open session"
            );
            assert_eq!(ledger.closes.load(SeqCst), 0);

            // The window is the app's again after it was shown: a later lost host must not present it a second
            // time and take the focus from the user.
            super::dispatch(Event::TrayStatus(TrayStatus {
                host: false,
                registered: false,
            }));
            assert!(window.window().is_visible());
            assert_eq!(
                presentations(),
                1,
                "a window the app already showed is not restored again"
            );

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn a_second_start_shows_the_hidden_window_without_opening_another_session() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, true),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);
            close_window(window);
            assert!(!window.window().is_visible());

            // `run` passes this callback to `single_instance::claim`: the second start asks the running app to show
            // its window and ends without a session of its own.
            super::show_from_elsewhere();
            assert!(window.window().is_visible());
            assert!(window.global::<PilotConnection>().get_ready());
            assert_eq!(ledger.links_opened.load(SeqCst), 1);
            assert_eq!(ledger.closes.load(SeqCst), 0);

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn quitting_from_the_tray_ends_the_app_and_releases_the_session() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, true),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);
            close_window(window);
            assert!(!exit_requested(), "the close only hid the window");

            // The icon's Quit item ends the app even with the window in the notification area; the session closes
            // once the event loop returns.
            super::quit_from_tray();
            assert!(exit_requested(), "Quit asks the event loop to end");
            assert!(!window.window().is_visible());

            // An explicit quit is not a hide into the notification area: a late host loss cannot bring the window
            // back while the app leaves.
            super::dispatch(Event::TrayStatus(TrayStatus {
                host: false,
                registered: false,
            }));
            assert!(!window.window().is_visible());
            assert_eq!(presentations(), 0, "a quit is not a tray restore");

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn closing_without_a_hosted_tray_ends_the_app_and_releases_the_session() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        window.show().expect("the pilot window is shown");
        wait_for_ready(window, events);

        close_window(window);
        assert!(
            !window.window().is_visible(),
            "the window hides before the app ends"
        );
        assert!(
            exit_requested(),
            "without a hosted notification area the app ends"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn closing_ends_the_app_when_the_close_to_tray_setting_is_off() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, false),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);

            close_window(window);
            assert!(
                exit_requested(),
                "the settings ask for a quit even with a hosted tray"
            );

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn losing_the_tray_host_shows_the_hidden_window_again() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, true),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);
            close_window(window);
            assert!(!window.window().is_visible());
            assert!(!exit_requested());

            // The Linux host went away while the window was hidden; it must not be left unreachable.
            super::dispatch(Event::TrayStatus(TrayStatus {
                host: false,
                registered: false,
            }));
            assert!(
                window.window().is_visible(),
                "the window comes back when the tray host is lost"
            );
            assert_eq!(presentations(), 1, "the hidden window is presented once");
            assert!(!exit_requested());
            assert_eq!(
                ledger.links_opened.load(SeqCst),
                1,
                "showing it does not reopen the session"
            );
            assert_eq!(ledger.closes.load(SeqCst), 0);
            assert!(window.global::<PilotConnection>().get_ready());

            // With the host gone the next close has nowhere to hide the window and ends the app.
            close_window(window);
            assert!(exit_requested());

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn a_visible_window_keeps_its_state_and_focus_when_the_tray_host_is_lost() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, true),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);
            assert!(window.window().is_visible());
            assert_eq!(presentations(), 0, "a start is not a restore");

            // The host drops the icon while the user's window is on screen. The app did not hide it into the
            // notification area, so showing or raising it would take the focus from whatever the user is doing.
            super::dispatch(Event::TrayStatus(TrayStatus {
                host: false,
                registered: false,
            }));

            assert!(
                window.window().is_visible(),
                "the window stays where the user has it"
            );
            assert_eq!(
                presentations(),
                0,
                "a visible window is not shown or raised again"
            );
            assert!(!exit_requested(), "the app keeps running");
            assert!(window.global::<PilotConnection>().get_ready());
            assert_eq!(
                ledger.links_opened.load(SeqCst),
                1,
                "the session is untouched"
            );
            assert_eq!(ledger.closes.load(SeqCst), 0);

            // The tray is gone, so the next close ends the app and releases the one session.
            close_window(window);
            assert!(exit_requested());

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn a_hand_minimized_window_stays_minimized_when_the_tray_host_is_lost() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, true),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);
            // The user minimized the window by hand; it is not in the notification area, so the pilot must not
            // restore, raise or un-minimize it behind the user's back.
            window.window().set_minimized(true);
            assert!(window.window().is_minimized());

            super::dispatch(Event::TrayStatus(TrayStatus {
                host: false,
                registered: false,
            }));

            assert!(window.window().is_minimized(), "the window stays minimized");
            assert_eq!(
                presentations(),
                0,
                "a minimized window the app did not hide is not restored"
            );
            assert!(!exit_requested());
            assert!(window.global::<PilotConnection>().get_ready());
            assert_eq!(
                ledger.links_opened.load(SeqCst),
                1,
                "the session is untouched"
            );
            assert_eq!(ledger.closes.load(SeqCst), 0);

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn the_window_close_button_follows_the_title_bar_close() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_tray(
        catalog(Vec::new()),
        opener,
        TrayBinding::presence(true, true, true),
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);

            window.global::<PilotConnection>().invoke_close();
            assert!(!window.window().is_visible());
            assert!(!exit_requested(), "the hosted tray keeps the app");

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn the_production_start_claims_the_instance_and_publishes_the_session_to_the_tray() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let environment = TestEnvironment::new(true);
    with_production_start(&environment, "", opener, |window, events| {
        window.show().expect("the pilot window is shown");
        wait_for_ready(window, events);

        assert_eq!(environment.prepared.get(), 1, "the process setup runs");
        assert_eq!(environment.claims.get(), 1, "the start claims the one app");
        assert_eq!(
            environment.watches.get(),
            1,
            "the tray setting asks for host reports"
        );
        {
            let settings = environment.tray_settings.borrow();
            let settings = settings
                .as_ref()
                .expect("the start builds the tray from the settings");
            assert!(
                settings.tray && settings.close_to_tray,
                "the defaults show a tray and keep the app on close"
            );
        }
        {
            let handlers = environment.tray_handlers.borrow();
            let handlers = handlers.as_ref().expect("the start wires the tray menu");
            assert!(
                handlers.connect.is_some(),
                "the Connect item is wired, not left dead"
            );
        }

        // The menu shows the confirmed session instead of "no devices".
        let session = tray_session();
        assert_eq!(session.name.as_str(), "A3954");
        assert!(session.connected, "the confirmed session is connected");
        assert!(!session.connecting);

        // The claim received the production show callback; a later start invokes it through the claim.
        let expected: fn() = super::show_from_elsewhere;
        assert!(
            std::ptr::fn_addr_eq(environment.show_callback(), expected),
            "the claim receives the production show callback"
        );
        close_window(window);
        assert!(!window.window().is_visible());
        assert_eq!(
            environment.end_requests(),
            0,
            "the hosted tray hid the window"
        );
        environment.show_callback()();
        assert!(
            window.window().is_visible(),
            "the claimed callback shows the hidden window"
        );
        assert_eq!(
            ledger.links_opened.load(SeqCst),
            1,
            "showing it reuses the open session"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn the_production_tray_menu_restores_the_window_and_quits_the_app() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let environment = TestEnvironment::new(true);
    with_production_start(&environment, "", opener, |window, events| {
        window.show().expect("the pilot window is shown");
        wait_for_ready(window, events);

        close_window(window);
        assert!(!window.window().is_visible());
        assert_eq!(environment.end_requests(), 0);

        environment.open_menu();
        assert!(
            window.window().is_visible(),
            "the menu's Open item shows the window"
        );
        assert_eq!(ledger.links_opened.load(SeqCst), 1);
        assert!(!exit_requested());

        environment.quit_menu();
        assert!(exit_requested(), "the menu's Quit item ends the app");
        assert_eq!(
            environment.end_requests(),
            1,
            "Quit asks the event loop to end before the run stops the session"
        );
        assert!(!window.window().is_visible());

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn the_production_tray_menu_reopens_the_session() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let environment = TestEnvironment::new(true);
    with_production_start(&environment, "", opener, |window, events| {
        window.show().expect("the pilot window is shown");
        wait_for_ready(window, events);
        assert_eq!(ledger.links_opened.load(SeqCst), 1);

        // The menu's Connect item goes through the pilot's reopen, which closes the session first.
        environment.connect_menu();
        wait_for_ready(window, events);
        assert_eq!(ledger.links_opened.load(SeqCst), 2);
        ledger.assert_serialized(&["open:virtual", "close:virtual", "open:virtual"]);
        assert_eq!(tray_session().name.as_str(), "A3954");

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn a_later_start_ends_without_a_session_and_asks_the_running_app_to_show() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let environment = TestEnvironment::new(false);

    assert!(
        !start_later_instance(&environment, "", opener),
        "a later start does not run the pilot"
    );
    assert_eq!(
        environment.prepared.get(),
        1,
        "the process setup still runs"
    );
    assert_eq!(
        environment.claims.get(),
        1,
        "the start asks for the one app"
    );
    let expected: fn() = super::show_from_elsewhere;
    assert!(
        std::ptr::fn_addr_eq(environment.show_callback(), expected),
        "the claim receives the production show callback"
    );
    assert_eq!(
        environment.watches.get(),
        0,
        "no session starts, so nothing watches the tray"
    );
    assert!(
        environment.tray_settings.borrow().is_none(),
        "a later start builds no tray"
    );
    assert_eq!(
        ledger.open_attempts.load(SeqCst),
        0,
        "a later start opens no transport"
    );
    super::stop();
}

#[test]
fn the_production_start_takes_the_tray_and_close_settings_from_the_config() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let environment = TestEnvironment::new(true);
    with_production_start(
        &environment,
        "closeToTray = false\n",
        opener,
        |window, events| {
            window.show().expect("the pilot window is shown");
            wait_for_ready(window, events);
            {
                let settings = environment.tray_settings.borrow();
                let settings = settings.as_ref().expect("the start builds the tray");
                assert!(settings.tray);
                assert!(
                    !settings.close_to_tray,
                    "the config's closeToTray = false reaches the tray binding"
                );
            }

            close_window(window);
            assert!(
                exit_requested(),
                "the setting ends the app even with a hosted tray"
            );
            assert_eq!(environment.end_requests(), 1);

            super::stop();
            ledger.assert_released(1);
            assert_dispatch_stopped(events);
        },
    );
}

#[test]
fn the_production_start_does_not_watch_a_tray_that_is_off() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let environment = TestEnvironment::new(true);
    with_production_start(&environment, "tray = false\n", opener, |window, events| {
        window.show().expect("the pilot window is shown");
        wait_for_ready(window, events);
        assert_eq!(
            environment.watches.get(),
            0,
            "a start without a tray asks nobody for host reports"
        );
        {
            let settings = environment.tray_settings.borrow();
            let settings = settings.as_ref().expect("the start builds the tray");
            assert!(!settings.tray);
        }

        close_window(window);
        assert!(exit_requested(), "without a tray the close ends the app");
        assert_eq!(environment.end_requests(), 1);

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn the_tray_menu_follows_the_connection_stage() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let environment = TestEnvironment::new(true);
    let behavior = opener.behavior(EntryKey::Virtual);
    with_production_start(&environment, "", opener, |window, events| {
        window.show().expect("the pilot window is shown");
        wait_for_ready(window, events);

        behavior.disconnect();
        wait(window, events, "the recovering session", |window| {
            window.global::<PilotConnection>().get_state() == PilotConnectionState::Recovering
        });
        let session = tray_session();
        assert_eq!(session.name.as_str(), "A3954");
        assert!(!session.connected);
        assert!(
            session.connecting,
            "the menu says the session is reconnecting"
        );

        wait(window, events, "the recovered session", |window| {
            window.global::<PilotConnection>().get_ready()
        });
        let session = tray_session();
        assert!(session.connected, "the menu follows the recovered session");
        assert!(!session.connecting);

        super::stop();
        ledger.assert_released(2);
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
        let held = wait_for_event(events, "the applied mode result", |event| {
            matches!(
                event,
                Event::AudioFinished {
                    report: Report {
                        end: End::Outcome(outcome),
                        ..
                    },
                    ..
                } if matches!(outcome.as_ref(), CommandOutcome::Applied(_))
            )
        });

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
        super::dispatch(held);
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
/// The A3954 acceptance scenario: read the confirmed state, change the mode, move a live band, save and apply
/// an equalizer profile, save a quick preset and apply it. The published curve and the applied mark follow the
/// session's results, not the values the card requested.
#[test]
fn a_virtual_a3954_reads_changes_the_mode_saves_a_profile_and_applies_a_quick_preset() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        let eq = window.global::<PilotEq>();
        assert_eq!(confirmed_gains(window).len(), 10, "the confirmed curve");
        assert!(eq.get_available(), "the confirmed model admits a curve");
        assert!(window.global::<PilotProfiles>().get_available());
        assert!(window.global::<PilotPresets>().get_available());

        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::Normal);
        wait(window, events, "the applied normal mode", |window| {
            let mode = window.global::<PilotMode>();
            mode.get_current() == PilotModeKind::Normal
                && mode.get_outcome() == PilotOutcome::Applied
                && !mode.get_busy()
        });

        // a live band is written by the session and the confirmed curve follows its read-back
        window.global::<PilotEq>().invoke_set_band(0, 60);
        wait(window, events, "the confirmed live curve", |window| {
            confirmed_gains(window)[0] == 60 && !window.global::<PilotEq>().get_pending()
        });
        assert!(!window.global::<PilotEq>().get_busy());
        let saved = confirmed_gains(window);

        // the confirmed curve is saved as a profile and read back from the store
        window
            .global::<PilotProfiles>()
            .invoke_save("В дороге".into());
        wait(window, events, "the saved profile", |window| {
            library_names(window.global::<PilotProfiles>().get_items()) == ["В дороге"]
        });
        assert_eq!(
            window.global::<PilotProfiles>().get_outcome(),
            PilotOutcome::Saved,
            "a stored profile is a local result, not a device one"
        );

        // change the curve, then apply the saved profile: the confirmed curve returns to the saved one
        window.global::<PilotEq>().invoke_set_band(0, -60);
        wait(window, events, "the changed curve", |window| {
            confirmed_gains(window) != saved && confirmed_gains(window)[0] == -60
        });
        window
            .global::<PilotProfiles>()
            .invoke_apply("В дороге".into());
        wait(window, events, "the applied profile", |window| {
            let profiles = window.global::<PilotProfiles>();
            profiles.get_outcome() == PilotOutcome::Applied
                && confirmed_gains(window) == saved
                && !profiles.get_busy()
        });
        assert_eq!(
            window.global::<PilotProfiles>().get_outcome_code().as_str(),
            "Applied"
        );

        // the confirmed state is saved as a quick preset, then both the mode and the curve are changed
        window.global::<PilotPresets>().invoke_save("Работа".into());
        wait(window, events, "the saved preset", |window| {
            library_names(window.global::<PilotPresets>().get_items()) == ["Работа"]
        });
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::NoiseCanceling);
        wait(window, events, "the changed mode", |window| {
            window.global::<PilotMode>().get_current() == PilotModeKind::NoiseCanceling
                && window.global::<PilotMode>().get_outcome() == PilotOutcome::Applied
        });
        window.global::<PilotEq>().invoke_set_band(0, 0);
        wait(window, events, "the changed curve", |window| {
            confirmed_gains(window)[0] == 0 && !window.global::<PilotEq>().get_pending()
        });

        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        wait(window, events, "the applied preset", |window| {
            let preset = library_item(window.global::<PilotPresets>().get_items(), 0);
            preset.applied
                && window.global::<PilotMode>().get_current() == PilotModeKind::Normal
                && confirmed_gains(window) == saved
                && !window.global::<PilotEq>().get_busy()
        });
        let presets = window.global::<PilotPresets>();
        assert_eq!(presets.get_outcome_code().as_str(), "Applied");
        assert_eq!(presets.get_last_applied().as_str(), "Работа");
        assert!(
            library_item(presets.get_items(), 0).matches,
            "the confirmed state matches the applied preset"
        );

        super::stop();
        assert!(
            ledger.mode_writes.load(SeqCst) >= 2,
            "the chosen modes and the preset's mode field reached the device"
        );
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

/// The A3949 registers no custom equalizer preset, so the core refuses a custom curve before a frame. The card
/// learns the availability from the core, and a programmatic submission still ends with the typed refusal.
#[test]
fn an_a3949_refuses_a_custom_equalizer_before_a_frame() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    *opener
        .behavior(EntryKey::Saved(SAVED_ADDRESS[5]))
        .device
        .lock()
        .expect("the behavior is not poisoned") = Some(TestDevice::A3949);
    with_headless_pilot(
        catalog(vec![model_entry(ModelDriver::A3949)]),
        opener,
        |window, events| {
            // the pilot starts on the virtual Liberty 4 Pro; open it first, then select the A3949 record
            wait_for_ready(window, events);
            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(window, events, "the A3949 session", |window| {
                window.global::<PilotConnection>().get_ready()
                    && window.global::<PilotConnection>().get_model().as_str() == "A3949"
            });
            let initial = confirmed_gains(window);
            assert_eq!(initial.len(), 10, "the measured curve the state reports");
            assert!(
                window.global::<PilotEq>().get_available(),
                "the card takes availability from the core's capability and state, not from its own marker"
            );

            let before = ledger.commands().len();
            window.global::<PilotEq>().invoke_set_band(0, 60);
            wait(window, events, "the refused live curve", |window| {
                let eq = window.global::<PilotEq>();
                eq.get_outcome() == PilotOutcome::Rejected && !eq.get_busy()
            });
            assert!(
                window
                    .global::<PilotEq>()
                    .get_outcome_code()
                    .as_str()
                    .contains("InvalidEqualizer"),
                "the typed refusal names the custom curve: {}",
                window.global::<PilotEq>().get_outcome_code()
            );
            assert_eq!(
                ledger.commands().len(),
                before,
                "a refused live value sends no outbound frame at all"
            );
            assert_eq!(
                confirmed_gains(window),
                initial,
                "the requested bands never become the confirmed curve"
            );

            // the discrete write of the same custom curve is refused before its frame too
            let before_discrete = ledger.commands().len();
            window.global::<PilotEq>().invoke_apply();
            wait(window, events, "the refused discrete curve", |window| {
                let eq = window.global::<PilotEq>();
                eq.get_outcome() == PilotOutcome::Failed && !eq.get_busy()
            });
            assert!(
                window
                    .global::<PilotEq>()
                    .get_outcome_code()
                    .as_str()
                    .contains("InvalidEqualizerWrite"),
                "the session refused the custom curve: {}",
                window.global::<PilotEq>().get_outcome_code()
            );
            assert_eq!(
                ledger.commands().len(),
                before_discrete,
                "a refused discrete curve sends no outbound frame at all"
            );
            assert!(
                !ledger.commands().contains(&A3949_EQUALIZER_COMMAND),
                "no equalizer frame was sent"
            );
            assert_eq!(confirmed_gains(window), initial);

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

/// The A3909 state carries only the preset id, so a custom write can be acknowledged but never read back. The
/// session reports it as accepted, and the confirmed curve keeps what the device reports instead of the bands
/// the card asked for.
#[test]
fn an_a3909_reports_an_acknowledged_curve_without_substituting_the_requested_bands() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    *opener
        .behavior(EntryKey::Saved(SAVED_ADDRESS[5]))
        .device
        .lock()
        .expect("the behavior is not poisoned") = Some(TestDevice::A3909);
    with_headless_pilot(
        catalog(vec![model_entry(ModelDriver::A3909)]),
        opener,
        |window, events| {
            // the pilot starts on the virtual Liberty 4 Pro; open it first, then select the A3909 record
            wait_for_ready(window, events);
            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(window, events, "the A3909 session", |window| {
                window.global::<PilotConnection>().get_ready()
                    && window.global::<PilotConnection>().get_model().as_str() == "A3909"
            });
            let reported = confirmed_gains(window);
            assert!(window.global::<PilotEq>().get_available());
            let writes = ledger.equalizer_writes.load(SeqCst);

            // a live custom position, then the shown curve as one discrete write
            window.global::<PilotEq>().invoke_set_band(0, 60);
            window.global::<PilotEq>().invoke_apply();
            wait(window, events, "the acknowledged curve", |window| {
                let eq = window.global::<PilotEq>();
                eq.get_outcome() == PilotOutcome::Accepted && !eq.get_busy()
            });
            assert_eq!(
                window.global::<PilotEq>().get_outcome_code().as_str(),
                "Accepted",
                "an acknowledgement is not a confirmed value"
            );
            assert_eq!(
                confirmed_gains(window),
                reported,
                "the state keeps its measured curve instead of the requested bands"
            );
            assert!(
                ledger.equalizer_writes.load(SeqCst) > writes,
                "the write reached the transport and was acknowledged"
            );
            assert!(!window.global::<PilotEq>().get_pending());

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

/// The A3909 state carries only the preset id, so a live custom curve can be acknowledged but never read back.
/// The card must still reconcile its shown position with the confirmed state when the attempt is over instead
/// of leaving the pending position and disabled-looking sliders forever.
#[test]
fn an_a3909_live_curve_settles_back_to_the_confirmed_state() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    *opener
        .behavior(EntryKey::Saved(SAVED_ADDRESS[5]))
        .device
        .lock()
        .expect("the behavior is not poisoned") = Some(TestDevice::A3909);
    with_headless_pilot(
        catalog(vec![model_entry(ModelDriver::A3909)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);
            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(window, events, "the A3909 session", |window| {
                window.global::<PilotConnection>().get_ready()
                    && window.global::<PilotConnection>().get_model().as_str() == "A3909"
            });
            let reported = confirmed_gains(window);
            let acks = ledger.equalizer_acks();

            window.global::<PilotEq>().invoke_set_band(0, 60);
            assert!(
                window.global::<PilotEq>().get_pending(),
                "the moved position is shown while the session writes it"
            );
            assert_eq!(
                confirmed_gains(window),
                reported,
                "a requested band never becomes the confirmed curve"
            );
            assert_eq!(
                ledger.equalizer_acks(),
                acks,
                "no acknowledgement can have arrived yet"
            );

            // the attempt ends without a readable band: the card returns to the confirmed curve on its own,
            // and only after the device acknowledged the write
            wait(window, events, "the settled curve", |window| {
                let eq = window.global::<PilotEq>();
                !eq.get_pending()
                    && confirmed_gains(window) == reported
                    && ledger.equalizer_acks() > acks
            });
            assert_eq!(
                window.global::<PilotEq>().get_outcome(),
                PilotOutcome::None,
                "a settled live position is not a failure"
            );

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

/// The session orders a live position and a quick preset: a preset with a curve supersedes an earlier unsent
/// live value, and a slider value moved while the preset runs waits for it instead of overtaking it.
#[test]
fn a_quick_preset_supersedes_a_pending_live_position_and_a_slider_waits_for_the_preset() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        let reported = confirmed_gains(window);
        window.global::<PilotPresets>().invoke_save("Работа".into());
        wait(window, events, "the saved preset", |window| {
            library_names(window.global::<PilotPresets>().get_items()) == ["Работа"]
        });

        // a live position is accepted first, then the preset: the preset's curve wins
        window.global::<PilotEq>().invoke_set_band(0, 60);
        assert_eq!(
            shown_gains(window)[0],
            60,
            "the pending position is shown separately from the confirmed curve"
        );
        assert_eq!(
            confirmed_gains(window),
            reported,
            "a pending position is not published as the confirmed curve"
        );
        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        wait(window, events, "the applied preset", |window| {
            library_item(window.global::<PilotPresets>().get_items(), 0).applied
                && confirmed_gains(window) == reported
                && !window.global::<PilotEq>().get_busy()
        });
        // a superseded live position must never be written after the preset
        settle(events, Duration::from_millis(300));
        assert_eq!(
            confirmed_gains(window),
            reported,
            "the superseded live position never reaches the device"
        );

        // a slider value moved while the preset is in flight waits for it instead of overtaking it
        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        assert!(window.global::<PilotEq>().get_busy());
        window.global::<PilotEq>().invoke_set_band(0, -60);
        assert!(
            !window.global::<PilotEq>().get_pending(),
            "the slider value is not submitted while the preset runs"
        );
        // no second user action: once the preset finishes, the waiting position is written and confirmed
        wait(window, events, "the waiting slider position", |window| {
            confirmed_gains(window)[0] == -60
                && !window.global::<PilotEq>().get_pending()
                && !window.global::<PilotEq>().get_busy()
        });

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

/// A preset stops at the equalizer field when its write is not acknowledged and the read-back keeps the old
/// curve. The session keeps the confirmed mode field, reports the typed mismatch and does not mark the preset
/// applied.
#[test]
fn a_partially_applied_preset_keeps_the_confirmed_mode_and_the_reported_curve() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    with_headless_pilot(catalog(Vec::new()), opener, move |window, events| {
        wait_for_ready(window, events);
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::Normal);
        wait(window, events, "the applied normal mode", |window| {
            window.global::<PilotMode>().get_outcome() == PilotOutcome::Applied
        });
        window.global::<PilotEq>().invoke_set_band(0, 60);
        wait(window, events, "the confirmed curve", |window| {
            confirmed_gains(window)[0] == 60 && !window.global::<PilotEq>().get_pending()
        });
        window.global::<PilotPresets>().invoke_save("Работа".into());
        wait(window, events, "the saved preset", |window| {
            library_names(window.global::<PilotPresets>().get_items()) == ["Работа"]
        });

        // move the device away from the preset
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::NoiseCanceling);
        wait(window, events, "the changed mode", |window| {
            window.global::<PilotMode>().get_current() == PilotModeKind::NoiseCanceling
                && window.global::<PilotMode>().get_outcome() == PilotOutcome::Applied
        });
        window.global::<PilotEq>().invoke_set_band(0, 0);
        wait(window, events, "the changed curve", |window| {
            confirmed_gains(window)[0] == 0 && !window.global::<PilotEq>().get_pending()
        });

        // the equalizer field of the preset is written but never acknowledged; the read-back shows the old curve
        virtual_behavior.drop_equalizer.store(true, SeqCst);
        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        wait(window, events, "the partial preset", |window| {
            window.global::<PilotPresets>().get_outcome() == PilotOutcome::Failed
                && !window.global::<PilotEq>().get_busy()
        });
        assert!(
            window
                .global::<PilotPresets>()
                .get_outcome_code()
                .as_str()
                .contains("PresetMismatch"),
            "the typed result names the mismatching field: {}",
            window.global::<PilotPresets>().get_outcome_code()
        );
        assert_eq!(
            window.global::<PilotMode>().get_current(),
            PilotModeKind::Normal,
            "the confirmed mode field stays applied"
        );
        assert_eq!(
            confirmed_gains(window)[0],
            0,
            "the device's own curve stays confirmed"
        );
        assert!(
            !library_item(window.global::<PilotPresets>().get_items(), 0).applied,
            "a partially applied preset is not marked applied"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

/// A lost link keeps the last confirmed curve and clears the applied mark. The deferred live value is dropped
/// with the connection, no write reaches the old session, and a fresh synchronization makes the card writable
/// again.
#[test]
fn a_lost_link_keeps_the_last_confirmed_curve_and_a_fresh_sync_allows_writes() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    *virtual_behavior
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_millis(200);
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        window.global::<PilotEq>().invoke_set_band(0, 60);
        wait(window, events, "the confirmed curve", |window| {
            confirmed_gains(window)[0] == 60 && !window.global::<PilotEq>().get_pending()
        });
        window.global::<PilotPresets>().invoke_save("Работа".into());
        wait(window, events, "the saved preset", |window| {
            library_names(window.global::<PilotPresets>().get_items()) == ["Работа"]
        });
        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        wait(window, events, "the applied preset", |window| {
            library_item(window.global::<PilotPresets>().get_items(), 0).applied
                && !window.global::<PilotEq>().get_busy()
        });

        // Apply the preset again, keeping its successful result queued until the link is lost.
        window.global::<PilotEq>().invoke_set_band(0, 30);
        wait(window, events, "the changed curve", |window| {
            confirmed_gains(window)[0] == 30 && !window.global::<PilotEq>().get_pending()
        });
        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        let held = wait_for_event(events, "the second applied preset", |event| {
            matches!(
                event,
                Event::AudioFinished {
                    report: Report {
                        area: Area::Presets,
                        end: End::Outcome(outcome),
                        ..
                    },
                    ..
                } if matches!(outcome.as_ref(), CommandOutcome::Applied(_))
            )
        });
        let Event::AudioFinished { report, .. } = &held else {
            unreachable!("the held event is a successful preset report");
        };
        let generation = report.generation;

        virtual_behavior.disconnect();
        let recovering = wait_for_event(
            events,
            "recovery before the next connection opens",
            |event| {
                matches!(event, Event::ViewChanged { view, .. }
                if view.generation == generation
                    && matches!(view.connection, ConnectionState::Reconnecting { .. }))
            },
        );
        super::dispatch(recovering);
        super::dispatch(held);
        {
            let eq = window.global::<PilotEq>();
            assert!(!eq.get_available(), "a recovering session is not writable");
            assert_eq!(
                confirmed_gains(window)[0],
                60,
                "the last confirmed curve stays on screen"
            );
            assert!(
                !library_item(window.global::<PilotPresets>().get_items(), 0).applied,
                "the applied mark clears on disconnect"
            );
        }

        // a slider value while recovering never reaches the old session
        let writes = ledger.equalizer_writes.load(SeqCst);
        window.global::<PilotEq>().invoke_set_band(0, -60);
        settle(events, Duration::from_millis(150));
        assert_eq!(
            ledger.equalizer_writes.load(SeqCst),
            writes,
            "no live write is sent during the recovery"
        );
        assert!(!window.global::<PilotEq>().get_pending());

        // the reconnected session synchronizes fresh state, and only then accepts a write
        wait(window, events, "the reconnected session", |window| {
            window.global::<PilotConnection>().get_ready()
                && window.global::<PilotEq>().get_available()
        });
        window.global::<PilotEq>().invoke_set_band(0, -60);
        wait(
            window,
            events,
            "the curve on the new connection",
            |window| confirmed_gains(window)[0] == -60 && !window.global::<PilotEq>().get_pending(),
        );

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

#[test]
fn the_applied_preset_mark_clears_if_the_next_view_is_already_ready() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        let (epoch, view) = wait_for_confirmed_view(window, events);
        let presets = window.global::<PilotPresets>();
        presets.invoke_save("Работа".into());
        wait(window, events, "the saved preset", |window| {
            library_names(window.global::<PilotPresets>().get_items()) == ["Работа"]
        });

        window.global::<PilotEq>().invoke_set_band(0, 60);
        wait(window, events, "the changed curve", |window| {
            confirmed_gains(window)[0] == 60 && !window.global::<PilotEq>().get_pending()
        });
        presets.invoke_apply("Работа".into());
        wait(window, events, "the applied preset", |window| {
            window.global::<PilotPresets>().get_last_applied() == "Работа"
        });

        // A watch receiver can miss every intermediate reconnect view.
        let mut reconnected = (*view).clone();
        reconnected.generation += 1;
        reconnected.revision += 10;
        super::dispatch(Event::ViewChanged {
            epoch,
            view: Arc::new(reconnected),
        });
        assert!(presets.get_last_applied().is_empty());
        assert_eq!(library_names(presets.get_items()), ["Работа"]);

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

/// A result generated on a previous connection is displayed as its own typed result, but cannot stamp the
/// confirmed curve of the reconnected connection.
#[test]
fn a_late_equalizer_result_cannot_stamp_the_reconnected_connection() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    *virtual_behavior
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_millis(200);
    with_headless_pilot(catalog(Vec::new()), opener, move |window, events| {
        wait_for_ready(window, events);
        window.global::<PilotEq>().invoke_set_band(0, 60);
        wait(window, events, "the confirmed curve", |window| {
            confirmed_gains(window)[0] == 60 && !window.global::<PilotEq>().get_pending()
        });

        // request a discrete write that will be applied on the current connection and hold its result
        window.global::<PilotEq>().invoke_set_band(0, 30);
        window.global::<PilotEq>().invoke_apply();
        let held = wait_for_event(events, "the applied equalizer result", |event| {
            matches!(
                event,
                Event::AudioFinished {
                    report: Report {
                        area: Area::Equalizer,
                        end: End::Outcome(outcome),
                        ..
                    },
                    ..
                } if matches!(outcome.as_ref(), CommandOutcome::Applied(_))
            )
        });

        virtual_behavior.disconnect();
        wait(
            window,
            events,
            "the recovering equalizer session",
            |window| {
                window.global::<PilotConnection>().get_state() == PilotConnectionState::Recovering
            },
        );
        wait(window, events, "the reconnected session", |window| {
            window.global::<PilotConnection>().get_ready()
                && window.global::<PilotEq>().get_available()
        });
        let fresh = confirmed_gains(window);
        assert!(!window.global::<PilotEq>().get_pending());

        super::dispatch(held);
        assert_eq!(
            window.global::<PilotEq>().get_outcome(),
            PilotOutcome::Applied,
            "the delayed result keeps its own typed outcome"
        );
        assert_eq!(
            confirmed_gains(window),
            fresh,
            "a result of the previous connection cannot overwrite the confirmed curve"
        );
        assert!(!window.global::<PilotEq>().get_pending());

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

/// A band moved while a quick preset runs is applied on top of the fields the preset confirms. The preset's
/// other bands must survive the waiting band instead of being written back to their pre-preset values.
#[test]
fn a_band_moved_during_a_preset_keeps_the_presets_other_bands() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        // the preset stores a non-flat band that a whole pre-preset curve would overwrite
        window.global::<PilotEq>().invoke_set_band(1, 30);
        wait(window, events, "the confirmed second band", |window| {
            confirmed_gains(window)[1] == 30 && !window.global::<PilotEq>().get_pending()
        });
        window.global::<PilotPresets>().invoke_save("Работа".into());
        wait(window, events, "the saved preset", |window| {
            library_names(window.global::<PilotPresets>().get_items()) == ["Работа"]
        });
        window.global::<PilotEq>().invoke_set_band(1, 0);
        wait(window, events, "the flat second band", |window| {
            confirmed_gains(window)[1] == 0 && !window.global::<PilotEq>().get_pending()
        });

        // the band controls stay usable while the preset runs; two different bands are moved
        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        assert!(window.global::<PilotEq>().get_busy());
        assert!(
            window.global::<PilotEq>().get_available(),
            "the equalizer is still available during the preset"
        );
        assert!(
            window.global::<PilotEq>().get_bands_enabled(),
            "the band controls are enabled during the preset, so their moves can wait for it"
        );
        window.global::<PilotEq>().invoke_set_band(0, 60);
        window.global::<PilotEq>().invoke_set_band(2, -30);
        assert_eq!(
            shown_gains(window)[0],
            60,
            "the moved band is shown while the preset runs"
        );
        assert_eq!(shown_gains(window)[2], -30);

        wait(
            window,
            events,
            "the preset with the waiting bands",
            |window| {
                let eq = window.global::<PilotEq>();
                let bands = confirmed_gains(window);
                !eq.get_busy()
                    && bands[0] == 60
                    && bands[1] == 30
                    && bands[2] == -30
                    && !eq.get_pending()
            },
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

/// A band that waited for an operation of the previous connection never reaches the new one: it is dropped with
/// the generation it was moved on, and only a fresh synchronization makes the card writable again.
#[test]
fn a_deferred_band_is_not_written_into_a_new_connection() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    *virtual_behavior
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_millis(200);
    with_headless_pilot(catalog(Vec::new()), opener, move |window, events| {
        wait_for_ready(window, events);
        window.global::<PilotPresets>().invoke_save("Работа".into());
        wait(window, events, "the saved preset", |window| {
            library_names(window.global::<PilotPresets>().get_items()) == ["Работа"]
        });
        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        assert!(window.global::<PilotEq>().get_busy());
        window.global::<PilotEq>().invoke_set_band(0, 60);
        // hold the preset result in the window's queue, so the link loss happens while it is still waiting
        let held = wait_for_event(events, "the preset result", |event| {
            matches!(
                event,
                Event::AudioFinished {
                    report: Report {
                        area: Area::Presets,
                        ..
                    },
                    ..
                }
            )
        });

        virtual_behavior.disconnect();
        wait(window, events, "the recovering session", |window| {
            window.global::<PilotConnection>().get_state() == PilotConnectionState::Recovering
        });
        wait(window, events, "the reconnected session", |window| {
            window.global::<PilotConnection>().get_ready()
                && window.global::<PilotEq>().get_available()
        });
        let fresh = confirmed_gains(window);
        assert_ne!(fresh[0], 60, "the new connection starts from its own state");
        let writes = ledger.equalizer_writes.load(SeqCst);

        // the held result belongs to the lost connection; the band waiting for it must not be written now
        super::dispatch(held);
        settle(events, Duration::from_millis(400));
        assert_eq!(
            ledger.equalizer_writes.load(SeqCst),
            writes,
            "the waiting band of the lost connection never reaches the new one"
        );
        assert_eq!(confirmed_gains(window), fresh);
        assert!(!window.global::<PilotEq>().get_pending());

        // a new user action on the freshly synchronized connection still works
        window.global::<PilotEq>().invoke_set_band(0, -60);
        wait(
            window,
            events,
            "the curve on the new connection",
            |window| confirmed_gains(window)[0] == -60 && !window.global::<PilotEq>().get_pending(),
        );

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

/// A late result of an older connection is not allowed to unblock the operation the current connection is
/// waiting for.
#[test]
fn a_late_result_does_not_unblock_the_new_connections_operation() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    *virtual_behavior
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_millis(200);
    with_headless_pilot(catalog(Vec::new()), opener, move |window, events| {
        wait_for_ready(window, events);
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::Normal);
        let first = wait_for_event(events, "the first mode result", |event| {
            matches!(
                event,
                Event::AudioFinished {
                    report: Report {
                        area: Area::Mode,
                        ..
                    },
                    ..
                }
            )
        });
        let (epoch, old_generation) = match &first {
            Event::AudioFinished { epoch, report } => (*epoch, report.generation),
            _ => panic!("the held mode result"),
        };
        super::dispatch(first);
        assert!(!window.global::<PilotMode>().get_busy());

        virtual_behavior.disconnect();
        wait(window, events, "the recovering session", |window| {
            window.global::<PilotConnection>().get_state() == PilotConnectionState::Recovering
        });
        wait(window, events, "the reconnected session", |window| {
            window.global::<PilotConnection>().get_ready()
                && window.global::<PilotEq>().get_available()
        });

        // a new operation on the current connection
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::Normal);
        assert!(window.global::<PilotMode>().get_busy());
        assert_eq!(
            window.global::<PilotMode>().get_outcome(),
            PilotOutcome::Pending
        );

        // a duplicate of the lost connection's result arrives while the new operation runs
        super::dispatch(Event::AudioFinished {
            epoch,
            report: Report {
                area: Area::Mode,
                name: None,
                generation: old_generation,
                revision: 0,
                end: End::Command(CommandError::Disconnected),
            },
        });
        assert!(
            window.global::<PilotMode>().get_busy(),
            "a result of the lost connection cannot unblock the new operation"
        );
        assert_eq!(
            window.global::<PilotMode>().get_outcome(),
            PilotOutcome::Pending
        );

        // the new operation still finishes on its own
        wait(window, events, "the new operation result", |window| {
            let mode = window.global::<PilotMode>();
            mode.get_current() == PilotModeKind::Normal
                && mode.get_outcome() == PilotOutcome::Applied
                && !mode.get_busy()
        });

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

/// A live band moved on a generation the card still shows must not be stamped with the session's newer
/// generation. The card keeps the previous snapshot until it processes the reconnected views, and a move in
/// that window is refused before a frame instead of reaching the new connection.
#[test]
fn a_live_band_of_an_older_generation_never_reaches_the_reconnected_session() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let virtual_behavior = opener.behavior(EntryKey::Virtual);
    *virtual_behavior
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_millis(200);
    with_headless_pilot(catalog(Vec::new()), opener, move |window, events| {
        let (_, view) = wait_for_confirmed_view(window, events);
        let old_generation = view.generation;

        virtual_behavior.disconnect();
        // Let the session reconnect while the card keeps the previous generation: its views stay in the queue.
        let mut queued = Vec::new();
        let reconnected = loop {
            let event = events
                .recv_timeout(Duration::from_secs(15))
                .expect("the reconnected view");
            let newer_ready = matches!(
                &event,
                Event::ViewChanged { view, .. }
                    if view.generation > old_generation
                        && matches!(view.connection, ConnectionState::Ready(_))
            );
            if newer_ready {
                break event;
            }
            queued.push(event);
        };

        // the card still shows the old generation; the session is already ready in the next one
        let before = ledger.commands().len();
        window.global::<PilotEq>().invoke_set_band(0, 60);
        let eq = window.global::<PilotEq>();
        assert_eq!(eq.get_outcome(), PilotOutcome::Rejected);
        assert!(
            eq.get_outcome_code().as_str().contains("StaleGeneration"),
            "the typed refusal names the stale generation: {}",
            eq.get_outcome_code()
        );
        assert!(
            !ledger.commands().contains(&EQUALIZER_COMMAND),
            "a live value of the old generation sends no equalizer frame"
        );
        assert_eq!(ledger.commands().len(), before);

        // once the queued views are applied, the card follows the new generation and accepts writes again
        for event in queued {
            super::dispatch(event);
        }
        super::dispatch(reconnected);
        wait(window, events, "the reconnected session", |window| {
            window.global::<PilotConnection>().get_ready()
                && window.global::<PilotEq>().get_bands_enabled()
        });
        window.global::<PilotEq>().invoke_set_band(0, -60);
        wait(
            window,
            events,
            "the curve on the new generation",
            |window| confirmed_gains(window)[0] == -60 && !window.global::<PilotEq>().get_pending(),
        );

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

/// A command result may arrive after a newer snapshot of the same connection. The confirmed state shown and
/// used as the base of a waiting band comes from that newer snapshot, not from the snapshot the result carries.
#[test]
fn a_late_result_does_not_overwrite_a_newer_confirmed_snapshot() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        let (epoch, view) = wait_for_confirmed_view(window, events);
        window.global::<PilotPresets>().invoke_save("Работа".into());
        wait(window, events, "the saved preset", |window| {
            library_names(window.global::<PilotPresets>().get_items()) == ["Работа"]
        });
        window
            .global::<PilotPresets>()
            .invoke_apply("Работа".into());
        let held = wait_for_event(events, "the preset result", |event| {
            matches!(
                event,
                Event::AudioFinished {
                    report: Report {
                        area: Area::Presets,
                        ..
                    },
                    ..
                }
            )
        });
        let report_revision = match &held {
            Event::AudioFinished { report, .. } => report.revision,
            _ => panic!("the held preset result"),
        };

        // A snapshot the session published after the command had already returned reaches the window first.
        let mut newer = (*view).clone();
        newer.revision = report_revision + 1;
        let mut state = newer.last_confirmed.expect("confirmed state");
        let fresh_curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [55, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        state.equalizer = Some(fresh_curve);
        state.equalizer_left = Some(fresh_curve);
        newer.last_confirmed = Some(state);
        super::dispatch(Event::ViewChanged {
            epoch,
            view: Arc::new(newer),
        });
        assert_eq!(
            confirmed_gains(window)[0],
            55,
            "the newer snapshot is what the card shows"
        );

        super::dispatch(held);
        assert_eq!(
            window.global::<PilotPresets>().get_outcome(),
            PilotOutcome::Applied
        );
        assert_eq!(
            confirmed_gains(window)[0],
            55,
            "the delayed result cannot replace a newer confirmed snapshot"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}
