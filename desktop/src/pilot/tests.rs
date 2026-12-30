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
    fs,
    path::{Path, PathBuf},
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
    A3909_EQUALIZER_COMMAND, A3949_EQUALIZER_COMMAND, BUTTON_CONFIGURATION_COMMAND,
    BUTTON_RESET_COMMAND, CASE_FEATURES_COMMAND, CASE_LANGUAGE_COMMAND, DUAL_CONNECTIONS_COMMAND,
    DUAL_CONNECTIONS_CONNECT_COMMAND, DUAL_CONNECTIONS_DISCONNECT_COMMAND, EQUALIZER_COMMAND,
    LDAC_COMMAND, ModelDriver, SOUND_MODE_COMMAND,
};
use openscl4_protocol::{FrameDecoder, encode_frame};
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
        PilotButtonRow, PilotCaseLanguage, PilotConnection, PilotConnectionState, PilotDevices,
        PilotDiagnostics, PilotEq, PilotLibraryItem, PilotMode, PilotModeKind, PilotOutcome,
        PilotPresets, PilotProfiles, PilotSettings, PilotSourceRow, PilotWindow,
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
    /// Every outbound frame with its body, so a test can tell which identity a peer action addressed.
    frames: Mutex<Vec<([u8; 2], Vec<u8>)>>,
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

    /// The bodies of the outbound frames that carry this command, in send order.
    fn frame_bodies(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
        self.frames
            .lock()
            .expect("the ledger is not poisoned")
            .iter()
            .filter(|(sent, _)| *sent == command)
            .map(|(_, body)| body.clone())
            .collect()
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
    /// Lets a test inspect the recovering window before the next connection can open.
    reconnect_permit: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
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
    /// The virtual A3062 that serves the captured list once and then its remembered peers reversed.
    A3062Reordered,
    /// The virtual A3954 whose state and peer pages carry the test's control identifiers.
    A3954ControlIdentifiers,
    /// The same A3954 with its TWS-connected flag cleared, so its LDAC write is unavailable.
    A3954OneEarbud,
}

impl TestDevice {
    /// The command the model's equalizer write uses, so the transport can count or swallow it.
    const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3909 => A3909_EQUALIZER_COMMAND,
            Self::A3949 => A3949_EQUALIZER_COMMAND,
            Self::A3062Reordered => EQUALIZER_COMMAND,
            Self::A3954ControlIdentifiers | Self::A3954OneEarbud => EQUALIZER_COMMAND,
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
            let permit = self
                .behavior
                .reconnect_permit
                .lock()
                .expect("the behavior is not poisoned")
                .take();
            if let Some(permit) = permit {
                permit.await.expect("the test releases the reconnect");
            }
            let delay = self.behavior.reconnect_delay();
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
        }
        let inner = {
            let provider: Box<dyn TransportProvider> = match self.behavior.device() {
                Some(TestDevice::A3909) => Box::new(VirtualA3909),
                Some(TestDevice::A3949) => Box::new(VirtualA3949),
                Some(TestDevice::A3062Reordered) => Box::new(VirtualA3062::with_reordered_peers()),
                Some(TestDevice::A3954ControlIdentifiers) => {
                    Box::new(ControlIdentifiers { one_earbud: false })
                }
                Some(TestDevice::A3954OneEarbud) => {
                    Box::new(ControlIdentifiers { one_earbud: true })
                }
                None if self.behavior.different_model.load(SeqCst) => Box::new(VirtualA3062),
                None => Box::new(VirtualSoundcoreDevice),
            };
            provider.connect(target).await?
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
            if let Some(frame) = frame(&data) {
                self.ledger
                    .frames
                    .lock()
                    .expect("the ledger is not poisoned")
                    .push(frame);
            }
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

/// The control device serial that only the virtual device's state may carry.
const CONTROL_DEVICE_SERIAL: &[u8; 16] = b"3954CTRL00000000";
/// The control case serial the virtual A3954 state carries in its identifier block.
const CONTROL_CASE_SERIAL: [u8; 6] = *b"CASER1";
/// The control MAC of the saved device entry that opens the virtual A3954.
const CONTROL_DEVICE_MAC: [u8; 6] = *b"MACDEV";
/// The four control peer addresses the virtual A3954 peer pages carry, one per remembered source.
const CONTROL_PEER_MACS: [[u8; 6]; 4] = [*b"MAC001", *b"MAC002", *b"MAC003", *b"MAC004"];
/// The synthetic addresses of the masked A3954 peer pages, so each record gets a stable control address.
const SYNTHETIC_PEER_ADDRESSES: [[u8; 6]; 4] = [
    [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
    [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
    [0x02, 0x11, 0x22, 0x33, 0x44, 0x77],
    [0x02, 0x11, 0x22, 0x33, 0x44, 0x88],
];

/// The virtual A3954 whose identifier fields carry the test's control values.
///
/// The state and the peer pages are patched on the inbound link before the session parses them, so the
/// session really holds the control serials and addresses while every published value must stay free of them.
struct ControlIdentifiers {
    /// Clears the TWS-connected byte, so the LDAC write cannot be confirmed in that state.
    one_earbud: bool,
}

#[async_trait]
impl TransportProvider for ControlIdentifiers {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let inner = VirtualSoundcoreDevice.connect(target).await?;
        Ok(Box::new(ControlLink {
            inner,
            one_earbud: self.one_earbud,
        }))
    }
}

struct ControlLink {
    inner: Box<dyn TransportLink>,
    one_earbud: bool,
}

impl TransportLink for ControlLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(ControlTx(tx)),
            Box::new(ControlRx {
                inner: rx,
                decoder: FrameDecoder::default(),
                one_earbud: self.one_earbud,
            }),
        )
    }
}

/// Rewrites the control peer addresses of the outbound peer actions back to the virtual device's synthetic
/// addresses, so the virtual responder applies and confirms the action.
///
/// The session captures every outbound frame before it reaches this link, so the archive still contains the
/// control address in the frame body; the diagnostics tap clears those six bytes before it retains the frame,
/// which is exactly what the archive assertion checks.
struct ControlTx(Box<dyn LinkTx>);

#[async_trait]
impl LinkTx for ControlTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        let translated = translated_peer_frame(&data).unwrap_or_else(|| data.clone());
        self.0.send(translated).await
    }

    async fn close(&mut self) {
        self.0.close().await;
    }
}

/// Replaces a control peer address in an outbound peer action with the virtual device's synthetic address.
fn translated_peer_frame(data: &[u8]) -> Option<Bytes> {
    let mut decoder = FrameDecoder::default();
    decoder.push(data);
    let frame = decoder.next_frame().ok().flatten()?;
    if !matches!(frame.command, [0x0B, 0x81..=0x83]) || frame.body.len() != 6 {
        return None;
    }
    let index = CONTROL_PEER_MACS
        .iter()
        .position(|address| frame.body.as_ref() == address)?;
    encode_frame(
        frame.direction,
        frame.command,
        &SYNTHETIC_PEER_ADDRESSES[index],
    )
    .ok()
}

struct ControlRx {
    inner: Box<dyn LinkRx>,
    /// Inbound frames may span reads, so one decoder follows the link for its whole life.
    decoder: FrameDecoder,
    one_earbud: bool,
}

#[async_trait]
impl LinkRx for ControlRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        let data = self.inner.recv().await?;
        self.decoder.push(&data);
        let mut patched = Vec::with_capacity(data.len());
        loop {
            match self.decoder.next_frame() {
                Ok(Some(frame)) => {
                    let body = control_body(frame.command, &frame.body, self.one_earbud)
                        .unwrap_or_else(|| frame.body.to_vec());
                    let encoded = encode_frame(frame.direction, frame.command, &body)
                        .expect("an inbound virtual frame re-encodes");
                    patched.extend_from_slice(&encoded);
                }
                Ok(None) => break,
                // The virtual device only sends complete frames; a decode failure is forwarded unchanged so
                // the session reports it instead of the test hiding it.
                Err(_) => {
                    patched.extend_from_slice(&data);
                    break;
                }
            }
        }
        Ok(Bytes::from(patched))
    }
}

/// Replaces the measured identifier fields of an inbound virtual frame with the control values.
fn control_body(command: [u8; 2], body: &[u8], one_earbud: bool) -> Option<Vec<u8>> {
    match command {
        [0x01, 0x01] if body.len() == 165 => {
            let mut body = body.to_vec();
            body[16..32].copy_from_slice(CONTROL_DEVICE_SERIAL);
            body[38..44].copy_from_slice(&CONTROL_CASE_SERIAL);
            if one_earbud {
                // The A3954 state's TWS-connected byte.
                body[1] = 0;
            }
            Some(body)
        }
        [0x0B, 0x01] => {
            let mut body = body.to_vec();
            let mut position = 2;
            while position + 8 <= body.len() {
                let length = usize::from(body[position]);
                if length < 8 || position + length > body.len() {
                    break;
                }
                let address = &body[position + 2..position + 8];
                if let Some(index) = SYNTHETIC_PEER_ADDRESSES
                    .iter()
                    .position(|synthetic| synthetic == address)
                {
                    body[position + 2..position + 8].copy_from_slice(&CONTROL_PEER_MACS[index]);
                }
                position += length;
            }
            Some(body)
        }
        _ => None,
    }
}

/// The raw and hexadecimal forms of a marker, as a log, a window or an archive could contain them.
fn marker_forms(marker: &[u8]) -> Vec<String> {
    let raw = std::str::from_utf8(marker)
        .expect("the control marker is ASCII")
        .to_ascii_lowercase();
    let hex = marker
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    vec![raw, hex]
}

/// Fails when a control identifier appears in the text in any raw or hexadecimal form.
fn assert_markers_absent(text: &str, context: &str) {
    let text = text.to_ascii_lowercase();
    for marker in [
        CONTROL_DEVICE_SERIAL.as_slice(),
        &CONTROL_CASE_SERIAL,
        &CONTROL_DEVICE_MAC,
    ]
    .into_iter()
    .chain(CONTROL_PEER_MACS.iter().map(<[u8; 6]>::as_slice))
    {
        for form in marker_forms(marker) {
            assert!(
                !text.contains(&form),
                "{context} contains the control identifier {form}"
            );
        }
    }
}

/// Every string the pilot publishes to the window, as one text.
fn window_text(window: &PilotWindow) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    let connection = window.global::<PilotConnection>();
    writeln!(
        text,
        "{}|{}|{}",
        connection.get_model(),
        connection.get_firmware(),
        connection.get_outcome_code()
    )
    .expect("format the connection card");
    let devices = window.global::<PilotDevices>();
    writeln!(
        text,
        "{}|{}|{}",
        devices.get_profile(),
        devices.get_open_result(),
        devices.get_catalog_code()
    )
    .expect("format the device selector");
    let labels = devices.get_devices();
    for row in 0..labels.row_count() {
        writeln!(
            text,
            "{}",
            labels.row_data(row).expect("the selector row exists").label
        )
        .expect("format a selector label");
    }
    for code in [
        window.global::<PilotMode>().get_outcome_code(),
        window.global::<PilotEq>().get_outcome_code(),
        window.global::<PilotProfiles>().get_outcome_code(),
        window.global::<PilotPresets>().get_outcome_code(),
        window.global::<PilotSettings>().get_outcome_code(),
        window.global::<PilotDiagnostics>().get_outcome_code(),
        window.global::<PilotDiagnostics>().get_saved_path(),
        window.global::<PilotPresets>().get_last_applied(),
    ] {
        writeln!(text, "{code}").expect("format a published code");
    }
    text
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
    frame(data).map(|(command, _)| command)
}

/// The command and body of a complete outbound frame, as the session encodes it.
fn frame(data: &[u8]) -> Option<([u8; 2], Vec<u8>)> {
    let mut decoder = FrameDecoder::default();
    decoder.push(data);
    decoder
        .next_frame()
        .ok()
        .flatten()
        .map(|frame| (frame.command, frame.body.to_vec()))
}

/// A made-up saved address. The tests only need it to tell two records apart.
const SAVED_ADDRESS: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x55];
/// A second made-up saved address, for a switch away from the virtual device.
const SAVED_ADDRESS_B: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x65];
/// A third made-up saved address, for a switch whose open fails before a session exists.
const SAVED_ADDRESS_C: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x66];

fn saved_entry(address: [u8; 6]) -> DeviceEntry {
    DeviceEntry::saved_a3954(
        "Liberty 4 Pro".to_owned(),
        RedactedMac::from_octets(address),
    )
}

/// A saved record of another pilot model. The production selector only offers the Liberty 4 Pro; the tests
/// build the entry directly so the A3949 and A3909 contract scenarios run through the same window and worker.
fn model_entry(model: ModelDriver) -> DeviceEntry {
    let label = format!("Test {}", model.code());
    DeviceEntry {
        id: 0,
        base_label: label.clone(),
        label,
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
    // Every test opens its own store in a temporary directory, so no test reads or writes the user's profiles.
    let directory = tempfile::tempdir().expect("temporary profile directory");
    let library = Store::open(openscl4_profiles::ProfileStore::new(
        directory.path().join("profiles.json"),
    ));
    with_headless_pilot_and_library_with(catalog, opener, open_timeout, library, test);
}

/// Runs `test` against a headless pilot window that can write its diagnostic archive to a temporary path.
///
/// The chooser seam always returns the same file in the test's temporary directory, so the test can inspect
/// the written archive without a save dialog.
fn with_headless_pilot_exporting(
    catalog: Catalog,
    opener: TestOpener,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>, &Path),
) {
    let directory = tempfile::tempdir().expect("temporary export directory");
    let export = directory.path().join("diagnostics.zip");
    let chosen = export.clone();
    let store_directory = tempfile::tempdir().expect("temporary profile directory");
    let library = Store::open(openscl4_profiles::ProfileStore::new(
        store_directory.path().join("profiles.json"),
    ));
    run_headless_pilot(
        catalog,
        opener,
        OPEN_ATTEMPT_TIMEOUT,
        TrayBinding::presence(false, false, true),
        super::diagnostics::Setup {
            chooser: Arc::new(move || Some(chosen.clone())),
        },
        library,
        |window, events| test(window, events, &export),
    );
}

/// Runs `test` against a headless pilot window whose save dialog is `chooser`.
///
/// A chooser the caller controls lets a test hold one export open while the selection changes.
fn with_headless_pilot_and_chooser(
    catalog: Catalog,
    opener: TestOpener,
    open_timeout: Duration,
    chooser: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    let directory = tempfile::tempdir().expect("temporary profile directory");
    let library = Store::open(openscl4_profiles::ProfileStore::new(
        directory.path().join("profiles.json"),
    ));
    run_headless_pilot(
        catalog,
        opener,
        open_timeout,
        TrayBinding::presence(false, false, true),
        super::diagnostics::Setup { chooser },
        library,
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
    let directory = tempfile::tempdir().expect("temporary profile directory");
    let library = Store::open(openscl4_profiles::ProfileStore::new(
        directory.path().join("profiles.json"),
    ));
    run_headless_pilot(
        catalog,
        opener,
        OPEN_ATTEMPT_TIMEOUT,
        tray,
        super::diagnostics::Setup {
            chooser: Arc::new(|| None),
        },
        library,
        test,
    );
}

/// Runs `test` against a headless pilot window with the given profile and preset library.
///
/// A test that starts from data written before the window exists (the first-start import of the 1.x profiles
/// and presets) uses this instead of the empty store of [`with_headless_pilot`].
fn with_headless_pilot_and_library(
    catalog: Catalog,
    opener: TestOpener,
    library: Store,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    with_headless_pilot_and_library_with(catalog, opener, OPEN_ATTEMPT_TIMEOUT, library, test);
}

fn with_headless_pilot_and_library_with(
    catalog: Catalog,
    opener: TestOpener,
    open_timeout: Duration,
    library: Store,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    run_headless_pilot(
        catalog,
        opener,
        open_timeout,
        TrayBinding::presence(false, false, true),
        super::diagnostics::Setup {
            chooser: Arc::new(|| None),
        },
        library,
        test,
    );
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
    crate::test_window::hold_window();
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
    diagnostics: super::diagnostics::Setup,
    library: Store,
    test: impl FnOnce(&PilotWindow, &Receiver<Event>),
) {
    let HeadlessWindow {
        window,
        events,
        dispatch,
    } = headless_window();
    PRESENTATIONS.with(|count| count.set(0));
    let runtime = super::build_runtime().expect("the pilot runtime starts");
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
        diagnostics,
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

    fn tray(&self, settings: &Settings, make_handlers: fn() -> TrayHandlers) -> TrayBinding {
        *self.tray_settings.borrow_mut() = Some(settings.clone());
        *self.tray_handlers.borrow_mut() = Some(make_handlers());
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
        super::launch(
            &window,
            directory.path(),
            dispatch,
            opener,
            environment,
            super::diagnostics::Setup {
                chooser: Arc::new(|| None),
            },
        )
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
    super::launch(
        &window,
        directory.path(),
        dispatch,
        opener,
        environment,
        super::diagnostics::Setup {
            chooser: Arc::new(|| None),
        },
    )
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

/// The button gesture rows the settings binding publishes.
fn button_rows(window: &PilotWindow) -> Vec<PilotButtonRow> {
    let rows = window.global::<PilotSettings>().get_buttons();
    (0..rows.row_count())
        .map(|row| rows.row_data(row).expect("the button row exists"))
        .collect()
}

/// The remembered source rows the settings binding publishes.
fn source_rows(window: &PilotWindow) -> Vec<PilotSourceRow> {
    let rows = window.global::<PilotSettings>().get_sources();
    (0..rows.row_count())
        .map(|row| rows.row_data(row).expect("the source row exists"))
        .collect()
}

/// Waits for the settings binding to finish the action it is running.
fn wait_for_settings(window: &PilotWindow, events: &Receiver<Event>, description: &str) {
    wait(window, events, description, |window| {
        !window.global::<PilotSettings>().get_busy()
            && window.global::<PilotSettings>().get_outcome() != PilotOutcome::Pending
    });
}

/// Asserts the diagnostics panel shows no export result: a result of a replaced selection must not change it.
fn assert_no_export_result(window: &PilotWindow) {
    let diagnostics = window.global::<PilotDiagnostics>();
    assert!(
        !diagnostics.get_busy(),
        "the replaced selection has no export in progress"
    );
    assert_eq!(
        diagnostics.get_outcome(),
        PilotOutcome::None,
        "the previous selection's export result is not published"
    );
    assert_eq!(
        diagnostics.get_saved_path().as_str(),
        "",
        "the previous selection's export path is not shown"
    );
    assert!(
        !diagnostics.get_available(),
        "the opening or failed selection has no session to export"
    );
}

/// Waits for a source action to complete and for the refreshed list to publish the source's new flag.
///
/// A peer action drops the published list while it re-reads it, so the row can be briefly absent even after
/// the typed result arrived.
fn wait_for_source(
    window: &PilotWindow,
    events: &Receiver<Event>,
    description: &str,
    id: i32,
    connected: bool,
) {
    wait(window, events, description, |window| {
        let settings = window.global::<PilotSettings>();
        !settings.get_busy()
            && settings.get_outcome() != PilotOutcome::Pending
            && source_rows(window)
                .iter()
                .any(|row| row.id == id && row.connected == connected)
    });
}

/// Makes a test entry answer as one of the virtual devices.
fn respond_as(opener: &TestOpener, key: EntryKey, device: TestDevice) {
    *opener
        .behavior(key)
        .device
        .lock()
        .expect("the behavior is not poisoned") = Some(device);
}

/// Reads a written diagnostic archive into its entry names and a printable rendering of its contents.
fn archive_text(path: &Path) -> (Vec<String>, String) {
    let file = std::fs::File::open(path).expect("the exported archive exists");
    let mut archive = zip::ZipArchive::new(file).expect("the export is a ZIP archive");
    let mut names = Vec::new();
    let mut text = String::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).expect("the archive entry reads");
        names.push(
            entry
                .name()
                .expect("the archive entry has a name")
                .into_owned(),
        );
        let mut contents = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut contents)
            .expect("the archive entry content reads");
        text.push_str(&String::from_utf8_lossy(&contents));
        text.push('\n');
    }
    (names, text)
}

/// The parsed JSONL records of a written diagnostic archive, one per captured frame.
fn archive_records(path: &Path) -> Vec<serde_json::Value> {
    let file = std::fs::File::open(path).expect("the exported archive exists");
    let mut archive = zip::ZipArchive::new(file).expect("the export is a ZIP archive");
    let mut entry = archive
        .by_name("frames.jsonl")
        .expect("the archive has its frame records");
    let mut text = String::new();
    std::io::Read::read_to_string(&mut entry, &mut text).expect("the frame records read");
    text.lines()
        .map(|line| serde_json::from_str(line).expect("a frame record is JSON"))
        .collect()
}

/// The decoded bytes of a hexadecimal string.
fn unhex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            u8::from_str_radix(std::str::from_utf8(pair).expect("an ASCII hex pair"), 16)
                .expect("a valid hex pair")
        })
        .collect()
}

/// Decodes a published sanitized frame and returns its body.
fn published_frame_body(text: &str) -> Vec<u8> {
    let bytes = unhex(text);
    let mut decoder = FrameDecoder::default();
    decoder.push(&bytes);
    let frame = decoder
        .next_frame()
        .expect("the published frame decodes")
        .expect("the published frame is complete");
    frame.body.to_vec()
}

/// Installs the process-wide log capture once and returns the shared buffer.
///
/// The pilot logs through `tracing`; the buffer lets a test check that no control identifier reaches the
/// logs. Other tests may write to the same buffer, so a test only checks for its own unique markers.
fn captured_logs() -> Arc<Mutex<Vec<u8>>> {
    use std::sync::OnceLock;
    static LOGS: OnceLock<Arc<Mutex<Vec<u8>>>> = OnceLock::new();
    struct Buffer(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("the log buffer is not poisoned")
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    LOGS.get_or_init(|| {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        let writer = buffer.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || Buffer(Arc::clone(&writer)))
            .with_max_level(tracing::Level::TRACE)
            .finish();
        let _ = tracing::subscriber::set_global_default(subscriber);
        buffer
    })
    .clone()
}

/// The captured log text, so a test can check what the pilot wrote.
fn log_text() -> String {
    let bytes = captured_logs()
        .lock()
        .expect("the log buffer is not poisoned")
        .clone();
    String::from_utf8_lossy(&bytes).into_owned()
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
fn a_missed_confirmation_keeps_the_last_confirmed_mode_and_settings_with_a_typed_result() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    opener
        .behavior(EntryKey::Virtual)
        .silent_next_write
        .store(true, SeqCst);
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        wait(window, events, "the remembered sources", |window| {
            source_rows(window).len() == 4
        });
        // confirmed non-default settings, so a refused request could not pass for the confirmed value
        window
            .global::<PilotSettings>()
            .invoke_set_atmospheric(true);
        wait_for_settings(window, events, "the original atmospheric toggle");
        assert!(window.global::<PilotSettings>().get_atmospheric());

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

        // the failed connection keeps the confirmed settings on screen and disables their inputs with the typed
        // reason instead of emptying or hiding the sections
        let settings = window.global::<PilotSettings>();
        assert!(!settings.get_writable(), "a failed link accepts no write");
        assert_eq!(
            settings.get_blocked_code().as_str(),
            "Connection::Disconnected",
            "the card names why the settings are read-only"
        );
        assert_eq!(
            button_rows(window).len(),
            12,
            "the confirmed gestures stay visible after the failure"
        );
        assert!(
            settings.get_case_available() && settings.get_atmospheric(),
            "the confirmed case value stays visible after the failure"
        );
        assert!(
            settings.get_case_language_available()
                && settings.get_case_language() == PilotCaseLanguage::English,
            "the confirmed case language stays visible after the failure"
        );
        assert!(
            !settings.get_case_language_writable(),
            "the failed link offers no case-language change"
        );
        assert!(
            settings.get_connections_available() && settings.get_dual_connections(),
            "the confirmed multipoint flag stays visible after the failure"
        );
        assert_eq!(
            source_rows(window).len(),
            4,
            "the remembered sources stay visible after the failure"
        );
        assert!(
            source_rows(window)
                .iter()
                .all(|row| !row.connectable && !row.disconnectable && !row.forgettable),
            "no source action is offered after the failure"
        );
        let case_frames = ledger.frame_bodies(CASE_FEATURES_COMMAND).len();
        window
            .global::<PilotSettings>()
            .invoke_set_atmospheric(false);
        assert_eq!(
            settings.get_outcome(),
            PilotOutcome::Rejected,
            "a submission on the failed card is answered, not dropped"
        );
        assert_eq!(
            settings.get_outcome_code().as_str(),
            "Rejected(Connection::Disconnected)",
            "the refusal carries the typed failure reason"
        );
        assert!(
            settings.get_atmospheric(),
            "the requested value is never shown as the confirmed one"
        );
        assert_eq!(
            ledger.frame_bodies(CASE_FEATURES_COMMAND).len(),
            case_frames,
            "a blocked submission sends no frame"
        );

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

/// The accepted 1.x upgrade scenario: the first closed-pilot start imports the previous version's equalizer
/// profiles and quick presets through the production library path, keeps the source and the platform data,
/// and the migrated quick preset is applied to the virtual Liberty 4 Pro through `SessionHandle` — including
/// after a user change, which the re-applied preset supersedes with a fresh read-back confirmation.
#[test]
fn a_migrated_1_x_preset_is_applied_on_the_virtual_a3954() {
    use super::migration::fixture::{PRESET, PRESET_GAINS, PROFILE, legacy_database};

    /// The platform settings the release client owns; the upgrade path never rewrites the file.
    const SAVED_SETTINGS: &str = "theme = \"dark\"\n\
         contentScale = \"125\"\n\
         overviewLayout = \"equalizer,soundMode,!quickPresets\"\n";

    let directory = tempfile::tempdir().expect("temporary configuration directory");
    let source = directory.path().join(super::migration::DATABASE_FILE);
    drop(legacy_database(&source));
    let saved_source = fs::read(&source).expect("read the 1.x database before the import");
    let settings_path = directory.path().join("openscl4-config.toml");
    fs::write(&settings_path, SAVED_SETTINGS).expect("write the platform settings");
    // the production first-start path: the import runs before the window opens the store
    let library = super::open_library(directory.path());
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_library(catalog(Vec::new()), opener, library, |window, events| {
        wait_for_ready(window, events);
        let profiles = window.global::<PilotProfiles>();
        let presets = window.global::<PilotPresets>();
        assert_eq!(
            library_names(profiles.get_items()),
            [PROFILE],
            "the imported equalizer profile is listed for the confirmed model"
        );
        assert_eq!(
            library_names(presets.get_items()),
            [PRESET],
            "the imported quick preset is listed for the confirmed model"
        );
        assert!(profiles.get_available() && presets.get_available());

        // the measured virtual device starts in noise canceling; the migrated preset's stored mode differs,
        // so its mode field has to reach the device and come back confirmed, not only its curve
        assert_eq!(
            window.global::<PilotMode>().get_current(),
            PilotModeKind::NoiseCanceling
        );
        presets.invoke_apply(PRESET.into());
        wait(window, events, "the migrated preset applied", |window| {
            let presets = window.global::<PilotPresets>();
            presets.get_outcome() == PilotOutcome::Applied
                && window.global::<PilotMode>().get_current() == PilotModeKind::Normal
                && confirmed_gains(window) == PRESET_GAINS.map(i32::from).to_vec()
        });
        let presets = window.global::<PilotPresets>();
        assert!(
            library_item(presets.get_items(), 0).applied,
            "the confirmed state carries the applied mark of the migrated preset"
        );
        assert_eq!(presets.get_last_applied().as_str(), PRESET);
        assert_eq!(presets.get_outcome_code().as_str(), "Applied");

        // a change the user makes after the update is superseded by re-applying the migrated preset; the
        // session confirms the restored mode and curve from a fresh read-back
        window
            .global::<PilotMode>()
            .invoke_choose(PilotModeKind::NoiseCanceling);
        wait(window, events, "the changed mode", |window| {
            window.global::<PilotMode>().get_current() == PilotModeKind::NoiseCanceling
                && window.global::<PilotMode>().get_outcome() == PilotOutcome::Applied
        });
        window.global::<PilotPresets>().invoke_apply(PRESET.into());
        wait(
            window,
            events,
            "the migrated preset applied again",
            |window| {
                let presets = window.global::<PilotPresets>();
                presets.get_outcome() == PilotOutcome::Applied
                    && window.global::<PilotMode>().get_current() == PilotModeKind::Normal
                    && confirmed_gains(window) == PRESET_GAINS.map(i32::from).to_vec()
            },
        );
        let presets = window.global::<PilotPresets>();
        assert!(
            library_item(presets.get_items(), 0).applied,
            "the applied mark is set again after the user change"
        );
        assert_eq!(presets.get_outcome_code().as_str(), "Applied");
        assert!(
            ledger.mode_writes.load(SeqCst) >= 3,
            "the migrated preset's mode reached the device, was changed and was written back"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });

    // the update keeps the 1.x source and the release client's platform settings available for recovery
    assert_eq!(
        fs::read(&source).expect("the 1.x database is still there"),
        saved_source,
        "the whole upgrade path never rewrites the 1.x source"
    );
    assert_eq!(
        fs::read_to_string(&settings_path).expect("the platform settings are still there"),
        SAVED_SETTINGS,
        "the upgrade path never rewrites the release client's platform settings"
    );
}

/// An import whose completion marker could not be written is an incomplete typed state, not an imported
/// library: the card shows the reason, the library stays read-only, and the next start records the mark and
/// opens the already published store.
#[test]
fn an_incomplete_1_x_import_is_reported_on_the_card_and_completes_on_the_next_start() {
    let directory = tempfile::tempdir().expect("temporary configuration directory");
    drop(super::migration::fixture::legacy_database(
        &directory.path().join(super::migration::DATABASE_FILE),
    ));

    // the production library path with the marker publication failing after the store was published
    let store = super::open_library_with(directory.path(), |config_dir| {
        super::migration::run_with(config_dir, |_| {
            Err(std::io::Error::other(
                "the completion marker cannot be written",
            ))
        })
    });
    assert_eq!(
        store
            .error
            .as_ref()
            .expect("the incomplete import is reported")
            .code(),
        "ProfileMigration(Incomplete)",
        "a marker write failure is its own typed state, not a completed import"
    );
    assert!(
        super::migration::destination(directory.path()).exists(),
        "the store is published before the completion marker"
    );

    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_library(catalog(Vec::new()), opener, store, |window, events| {
        let profiles = window.global::<PilotProfiles>();
        let presets = window.global::<PilotPresets>();
        assert_eq!(
            profiles.get_outcome(),
            PilotOutcome::Failed,
            "the library is not opened as completed"
        );
        assert_eq!(
            profiles.get_outcome_code().as_str(),
            "ProfileMigration(Incomplete)"
        );
        assert_eq!(
            presets.get_outcome_code().as_str(),
            "ProfileMigration(Incomplete)"
        );
        assert!(!profiles.get_available() && !presets.get_available());
        assert!(library_names(profiles.get_items()).is_empty());
        assert!(library_names(presets.get_items()).is_empty());

        wait_for_ready(window, events);
        assert_eq!(
            profiles.get_outcome_code().as_str(),
            "ProfileMigration(Incomplete)",
            "the reason stays published after the first confirmed view"
        );
        assert!(!profiles.get_available());

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });

    // the next start completes the import: the marker is recorded and the store opens as active
    let library = super::open_library(directory.path());
    assert!(
        library.error.is_none(),
        "the next start records the completion and opens the imported library"
    );
    let snapshot =
        openscl4_profiles::ProfileStore::new(super::migration::destination(directory.path()))
            .load()
            .expect("read the imported store")
            .expect("the imported store is active");
    assert_eq!(
        (
            snapshot.equalizer_profiles.len(),
            snapshot.quick_presets.len()
        ),
        (2, 1)
    );
    assert!(
        directory
            .path()
            .join(super::migration::MARKER_FILE)
            .exists()
    );
}

/// A failed first-start import reaches the card through the production library path: `open_library` maps the
/// shared cause to the library's stable code, and the card publishes it as the first library result of the
/// startup open, before the first confirmed view, so a closed tester can report the cause instead of an empty
/// library.
#[test]
fn a_failed_1_x_import_is_reported_on_the_card_through_the_production_library_path() {
    let directory = tempfile::tempdir().expect("temporary configuration directory");
    fs::write(
        directory.path().join(super::migration::DATABASE_FILE),
        b"this is not a sqlite database",
    )
    .expect("corrupt the 1.x database");

    // the production mapping from the shared cause to the library code
    let Store { error, .. } = super::open_library(directory.path());
    assert_eq!(
        error.expect("the failed import is reported").code(),
        "ProfileMigration(Sqlite)"
    );
    assert!(
        !super::migration::destination(directory.path()).exists(),
        "the failed import must not activate a store"
    );

    // and the card shows it before any confirmed session view was applied
    let library = super::open_library(directory.path());
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot_and_library(catalog(Vec::new()), opener, library, |window, events| {
        let profiles = window.global::<PilotProfiles>();
        let presets = window.global::<PilotPresets>();
        assert_eq!(
            profiles.get_outcome(),
            PilotOutcome::Failed,
            "the startup open publishes the library failure before a view arrives"
        );
        assert_eq!(
            profiles.get_outcome_code().as_str(),
            "ProfileMigration(Sqlite)"
        );
        assert!(!profiles.get_available() && !presets.get_available());
        assert!(library_names(profiles.get_items()).is_empty());
        assert!(library_names(presets.get_items()).is_empty());

        wait_for_ready(window, events);
        assert_eq!(
            profiles.get_outcome_code().as_str(),
            "ProfileMigration(Sqlite)",
            "the reason stays published after the first confirmed view"
        );
        assert_eq!(
            presets.get_outcome_code().as_str(),
            "ProfileMigration(Sqlite)"
        );
        assert!(!profiles.get_available() && !presets.get_available());

        super::stop();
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
                snapshot_revision: 0,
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
            Event::AudioFinished { report, .. } => report.snapshot_revision,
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

/// The A3954 acceptance scenario for the settings that were left to the modular session: LDAC, a charging-case
/// toggle, a button gesture, the multipoint flag and the remembered sources. Every write goes through the
/// session, the card follows the confirmed state, and a refused source action shows the session's typed error
/// without sending its frame.
#[test]
fn a_virtual_a3954_changes_ldac_case_features_a_button_and_the_remembered_sources() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        wait(window, events, "the remembered sources", |window| {
            source_rows(window).len() == 4
        });
        let settings = window.global::<PilotSettings>();
        assert!(
            settings.get_writable(),
            "the confirmed device accepts writes"
        );
        assert_eq!(
            button_rows(window).len(),
            12,
            "the measured A3954 reports twelve button gestures"
        );
        assert_eq!(
            source_rows(window)
                .iter()
                .map(|row| row.connected)
                .collect::<Vec<_>>(),
            [true, true, false, false],
            "the captured list has two connected and two disconnected sources"
        );
        assert!(
            settings.get_ldac(),
            "the measured state starts with LDAC enabled"
        );

        // a submission while another command is in flight is refused with its typed reason, not dropped
        window.global::<PilotSettings>().invoke_set_ldac(false);
        assert!(
            window.global::<PilotSettings>().get_busy(),
            "the first command is in flight"
        );
        window
            .global::<PilotSettings>()
            .invoke_set_atmospheric(true);
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Rejected,
            "the busy refusal is published"
        );
        assert_eq!(
            window.global::<PilotSettings>().get_outcome_code().as_str(),
            "Rejected(Busy)"
        );
        assert!(
            ledger.frame_bodies(CASE_FEATURES_COMMAND).is_empty(),
            "a refused busy submission sends no frame"
        );
        wait_for_settings(window, events, "the accepted LDAC");
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        assert!(!window.global::<PilotSettings>().get_ldac());
        assert_eq!(ledger.frame_bodies(LDAC_COMMAND), vec![vec![0]]);

        // a charging-case toggle keeps the other reported toggles and is confirmed by a fresh read
        window
            .global::<PilotSettings>()
            .invoke_set_atmospheric(true);
        wait_for_settings(window, events, "the enabled atmospheric toggle");
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        assert!(window.global::<PilotSettings>().get_atmospheric());
        let case = ledger.frame_bodies(CASE_FEATURES_COMMAND);
        assert_eq!(case.len(), 1, "one case-feature write reached the device");
        assert_eq!(
            case[0].as_slice(),
            &[0, 1, 0, 1],
            "the write carries the confirmed remote/find/spatial toggles and the new atmospheric one"
        );

        // a button gesture cycles through the model's own action table, including the disabled marker
        let first = button_rows(window)
            .into_iter()
            .find(|row| row.id == 0)
            .expect("the left single press row exists");
        assert_eq!(first.action, 6, "the measured left single press action");
        window
            .global::<PilotSettings>()
            .invoke_cycle_button(first.id, 1);
        wait_for_settings(window, events, "the disabled gesture");
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        assert_eq!(
            button_rows(window)
                .into_iter()
                .find(|row| row.id == 0)
                .expect("the left single press row exists")
                .action,
            15,
            "the disabled marker is part of the legacy action table"
        );
        assert_eq!(
            ledger
                .frame_bodies(BUTTON_CONFIGURATION_COMMAND)
                .first()
                .map(|body| body[2] & 0x0f),
            Some(15)
        );
        window
            .global::<PilotSettings>()
            .invoke_cycle_button(first.id, 1);
        wait_for_settings(window, events, "the wrapped gesture");
        assert_eq!(
            button_rows(window)
                .into_iter()
                .find(|row| row.id == 0)
                .expect("the left single press row exists")
                .action,
            0,
            "the cycle wraps to the first legacy action"
        );

        // the reset is accepted by a device acknowledgement, which is not a confirmed value
        assert!(window.global::<PilotSettings>().get_reset_available());
        window.global::<PilotSettings>().invoke_reset_buttons();
        wait(window, events, "the accepted button reset", |window| {
            let settings = window.global::<PilotSettings>();
            !settings.get_busy() && settings.get_outcome() == PilotOutcome::Accepted
        });
        assert_eq!(
            window.global::<PilotSettings>().get_outcome_code().as_str(),
            "Accepted",
            "an acknowledgement is reported as accepted, never as a confirmed value"
        );
        assert_eq!(
            ledger.frame_bodies(BUTTON_RESET_COMMAND),
            vec![Vec::<u8>::new()],
            "the reset reaches the device once"
        );

        // multipoint is a session write; disabling it drops the published list, enabling it reads it again
        window
            .global::<PilotSettings>()
            .invoke_set_dual_connections(false);
        wait_for_settings(window, events, "the disabled multipoint");
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        assert!(!window.global::<PilotSettings>().get_dual_connections());
        assert_eq!(
            ledger.frame_bodies(DUAL_CONNECTIONS_COMMAND),
            vec![vec![0]],
            "the multipoint disable is one confirmed write"
        );
        wait(window, events, "the dropped source list", |window| {
            source_rows(window).is_empty()
        });
        window
            .global::<PilotSettings>()
            .invoke_set_dual_connections(true);
        wait_for_settings(window, events, "the enabled multipoint");
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        assert!(window.global::<PilotSettings>().get_dual_connections());
        assert_eq!(
            ledger.frame_bodies(DUAL_CONNECTIONS_COMMAND),
            vec![vec![0], vec![1]],
            "the multipoint enable is one confirmed write"
        );
        wait(window, events, "the reread source list", |window| {
            source_rows(window).len() == 4
        });

        // a connect beyond the two-source limit is refused by the session before its frame
        let disconnected = source_rows(window)
            .into_iter()
            .find(|row| !row.connected)
            .expect("a disconnected remembered source");
        let before = ledger.frame_bodies(DUAL_CONNECTIONS_CONNECT_COMMAND).len();
        window
            .global::<PilotSettings>()
            .invoke_source_connect(disconnected.id);
        wait(window, events, "the refused connect", |window| {
            let settings = window.global::<PilotSettings>();
            !settings.get_busy() && settings.get_outcome() == PilotOutcome::Failed
        });
        assert!(
            window
                .global::<PilotSettings>()
                .get_outcome_code()
                .as_str()
                .contains("TooManyConnectedPeers"),
            "the typed refusal names the two-source limit: {}",
            window.global::<PilotSettings>().get_outcome_code()
        );
        assert_eq!(
            ledger.frame_bodies(DUAL_CONNECTIONS_CONNECT_COMMAND).len(),
            before,
            "a refused connect sends no action frame"
        );
        wait(
            window,
            events,
            "the source list after the refusal",
            |window| source_rows(window).len() == 4,
        );
        assert!(
            source_rows(window)
                .into_iter()
                .find(|row| row.id == disconnected.id)
                .expect("the source row stays published")
                .connectable
        );

        // disconnecting one source frees the limit, and the next connect is applied
        let connected = source_rows(window)
            .into_iter()
            .find(|row| row.connected)
            .expect("a connected remembered source");
        window
            .global::<PilotSettings>()
            .invoke_source_disconnect(connected.id);
        wait_for_source(
            window,
            events,
            "the confirmed disconnect",
            connected.id,
            false,
        );
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        window
            .global::<PilotSettings>()
            .invoke_source_connect(disconnected.id);
        wait_for_source(
            window,
            events,
            "the confirmed connect",
            disconnected.id,
            true,
        );
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        assert_eq!(
            ledger
                .frame_bodies(DUAL_CONNECTIONS_CONNECT_COMMAND)
                .first()
                .map(Vec::len),
            Some(6),
            "the connect addresses one remembered source"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

/// The A3954's case language is a confirmed state value written through the session's own
/// `SessionCommand::SetCaseLanguage`: the card shows the confirmed language, a submitted change is not shown as
/// confirmed before a fresh state read reports it, and the session builds the wire frame.
#[test]
fn a_virtual_a3954_reads_and_changes_its_case_language_through_the_session() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        let settings = window.global::<PilotSettings>();
        assert!(
            settings.get_case_language_available(),
            "the measured A3954 state reports its case language"
        );
        assert!(
            settings.get_case_language_writable(),
            "a confirmed case language of a writable model is admitted"
        );
        assert_eq!(
            settings.get_case_language(),
            PilotCaseLanguage::English,
            "the card shows the confirmed case language"
        );

        // read -> change: the requested language is never shown as confirmed, only a fresh read is
        window
            .global::<PilotSettings>()
            .invoke_cycle_case_language(1);
        assert_eq!(
            settings.get_case_language(),
            PilotCaseLanguage::English,
            "the requested language is not substituted for the confirmed one"
        );
        wait(window, events, "the applied case language", |window| {
            let settings = window.global::<PilotSettings>();
            !settings.get_busy() && settings.get_outcome() == PilotOutcome::Applied
        });
        assert_eq!(
            settings.get_case_language(),
            PilotCaseLanguage::Chinese,
            "the fresh read confirms the requested language"
        );
        assert_eq!(
            ledger.frame_bodies(CASE_LANGUAGE_COMMAND),
            vec![vec![2]],
            "the session writes the measured wire byte of the requested language"
        );

        // the next step wraps to the first measured language
        window
            .global::<PilotSettings>()
            .invoke_cycle_case_language(1);
        wait(window, events, "the wrapped case language", |window| {
            let settings = window.global::<PilotSettings>();
            !settings.get_busy() && settings.get_outcome() == PilotOutcome::Applied
        });
        assert_eq!(
            settings.get_case_language(),
            PilotCaseLanguage::Japanese,
            "the cycle wraps through the measured language order"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

/// The A3062 acceptance scenario: an extra button control, LDAC, the multipoint flag and the source actions.
/// The source list keeps a session-local ordinal with the peer identity across a device-side reorder, and the
/// action frame addresses the remembered source rather than whatever moved into its position.
#[test]
fn an_a3062_keeps_its_source_identity_across_a_reorder_and_changes_its_extra_settings() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    respond_as(
        &opener,
        EntryKey::Saved(SAVED_ADDRESS[5]),
        TestDevice::A3062Reordered,
    );
    with_headless_pilot(
        catalog(vec![model_entry(ModelDriver::A3062)]),
        opener,
        |window, events| {
            wait_for_ready(window, events);
            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(window, events, "the A3062 session", |window| {
                window.global::<PilotConnection>().get_ready()
                    && window.global::<PilotConnection>().get_model().as_str() == "A3062"
            });
            assert_eq!(
                window.global::<PilotConnection>().get_firmware().as_str(),
                "04.39",
                "the card keeps the confirmed firmware version"
            );
            wait(window, events, "the A3062 remembered sources", |window| {
                source_rows(window).len() == 2
            });
            assert_eq!(
                source_rows(window)
                    .iter()
                    .map(|row| row.connected)
                    .collect::<Vec<_>>(),
                [true, false],
                "the captured list has one connected and one disconnected source"
            );

            // the model's single double-press configuration is the A3062 button control
            let buttons = button_rows(window);
            assert_eq!(buttons.len(), 1, "one double-press row");
            assert_eq!(
                buttons[0].side, -1,
                "the configuration names no earbud side"
            );
            assert_eq!(buttons[0].gesture, 1, "the row is the double press");
            assert!(
                !window.global::<PilotSettings>().get_reset_available(),
                "the A3062 registers no reset action"
            );
            // the A3062 reports no case language: no control and no command the session could not confirm
            assert!(
                !window
                    .global::<PilotSettings>()
                    .get_case_language_available(),
                "the A3062 state reports no case language"
            );
            let language_frames = ledger.frame_bodies(CASE_LANGUAGE_COMMAND).len();
            window
                .global::<PilotSettings>()
                .invoke_cycle_case_language(1);
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Rejected,
                "a case-language change on a model without one is answered, not dropped"
            );
            assert_eq!(
                window.global::<PilotSettings>().get_outcome_code().as_str(),
                "Rejected(CaseLanguageUnavailable)",
                "the refusal names the missing confirmed value"
            );
            assert_eq!(
                ledger.frame_bodies(CASE_LANGUAGE_COMMAND).len(),
                language_frames,
                "an unavailable case language sends no frame"
            );
            let initial = buttons[0].action;
            window
                .global::<PilotSettings>()
                .invoke_cycle_button(buttons[0].id, 1);
            wait_for_settings(window, events, "the changed double press");
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            assert_ne!(
                button_rows(window)[0].action,
                initial,
                "the confirmed action follows the session"
            );

            // LDAC is confirmed by a fresh state read
            assert!(window.global::<PilotSettings>().get_ldac_available());
            let ldac = window.global::<PilotSettings>().get_ldac();
            window.global::<PilotSettings>().invoke_set_ldac(!ldac);
            wait_for_settings(window, events, "the toggled A3062 LDAC");
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            assert_ne!(
                window.global::<PilotSettings>().get_ldac(),
                ldac,
                "the confirmed LDAC flag follows the session"
            );

            // the remembered source keeps its session-local ordinal when the device reorders the list
            let rows = source_rows(window);
            let first = rows[0].clone();
            let second = rows[1].clone();
            assert!(first.connected);
            assert!(!second.connected);
            window
                .global::<PilotSettings>()
                .invoke_source_disconnect(first.id);
            wait_for_source(
                window,
                events,
                "the confirmed reordered disconnect",
                first.id,
                false,
            );
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            assert_eq!(
                ledger
                    .frame_bodies(DUAL_CONNECTIONS_DISCONNECT_COMMAND)
                    .first()
                    .map(Vec::as_slice),
                Some(&[0x02, 0x00, 0x00, 0x00, 0x00, 0x01][..]),
                "the frame addresses the remembered source the window selected"
            );

            window
                .global::<PilotSettings>()
                .invoke_source_connect(first.id);
            wait_for_source(
                window,
                events,
                "the confirmed reordered connect",
                first.id,
                true,
            );
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            assert_eq!(
                ledger
                    .frame_bodies(DUAL_CONNECTIONS_CONNECT_COMMAND)
                    .first()
                    .map(Vec::as_slice),
                Some(&[0x02, 0x00, 0x00, 0x00, 0x00, 0x01][..]),
                "the connect addresses the same remembered source"
            );

            // forgetting the other source is confirmed by a fresh list that no longer holds it
            window
                .global::<PilotSettings>()
                .invoke_source_forget(second.id);
            wait_for_settings(window, events, "the confirmed forget");
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            wait(window, events, "the shortened source list", |window| {
                source_rows(window).len() == 1
            });
            assert_eq!(source_rows(window)[0].id, first.id);

            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

/// With one earbud LDAC stays readable but cannot be written: the shared client rule reports it read-only with
/// the reason, the card shows the confirmed value, and a programmatic submission still ends with the session's
/// typed refusal before any frame.
#[test]
fn an_a3954_with_one_earbud_refuses_an_ldac_write_before_a_frame() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    respond_as(&opener, EntryKey::Virtual, TestDevice::A3954OneEarbud);
    with_headless_pilot(catalog(Vec::new()), opener, |window, events| {
        wait_for_ready(window, events);
        let settings = window.global::<PilotSettings>();
        assert!(
            settings.get_ldac_available(),
            "the confirmed LDAC value stays visible read-only"
        );
        assert!(
            !settings.get_ldac_writable(),
            "the shared client rule makes LDAC read-only with one earbud"
        );
        assert_eq!(
            settings.get_ldac_read_only_reason().as_str(),
            "RequiresBothEarbuds",
            "the card shows why the write is unavailable"
        );
        window.global::<PilotSettings>().invoke_set_ldac(true);
        wait(window, events, "the refused LDAC", |window| {
            let settings = window.global::<PilotSettings>();
            !settings.get_busy() && settings.get_outcome() == PilotOutcome::Rejected
        });
        assert!(
            window
                .global::<PilotSettings>()
                .get_outcome_code()
                .as_str()
                .contains("LdacUnavailable"),
            "the refusal names the unavailable write: {}",
            window.global::<PilotSettings>().get_outcome_code()
        );
        assert!(
            ledger.frame_bodies(LDAC_COMMAND).is_empty(),
            "a refused LDAC write sends no frame"
        );

        super::stop();
        ledger.assert_released(1);
        assert_dispatch_stopped(events);
    });
}

/// A lost link blocks the settings section for a typed reason without emptying it: the last confirmed gestures,
/// case values, prompt language, multipoint flag and remembered sources stay visible, every input is disabled, a
/// submission made meanwhile is refused with the reason and never replaces a confirmed value, and a fresh
/// synchronization admits writes again.
#[test]
fn a_lost_link_keeps_the_confirmed_settings_visible_and_disables_their_inputs() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    let behavior = opener.behavior(EntryKey::Virtual);
    let (resume, permit) = tokio::sync::oneshot::channel();
    *behavior
        .reconnect_permit
        .lock()
        .expect("the behavior is not poisoned") = Some(permit);
    with_headless_pilot(catalog(Vec::new()), opener, move |window, events| {
        wait_for_ready(window, events);
        wait(window, events, "the remembered sources", |window| {
            source_rows(window).len() == 4
        });
        // confirmed non-default settings, so a refused request could not pass for the confirmed value
        window
            .global::<PilotSettings>()
            .invoke_set_atmospheric(true);
        wait_for_settings(window, events, "the original atmospheric toggle");
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        assert!(window.global::<PilotSettings>().get_atmospheric());
        assert_eq!(
            window.global::<PilotSettings>().get_blocked_code().as_str(),
            "",
            "a confirmed session has no blocked reason"
        );

        behavior.disconnect();
        wait(window, events, "the recovering settings reason", |window| {
            window.global::<PilotSettings>().get_blocked_code().as_str() == "Connection::Recovering"
        });
        {
            let settings = window.global::<PilotSettings>();
            assert!(
                !settings.get_writable(),
                "a recovering link accepts no write"
            );
            assert!(
                !settings.get_ldac_writable(),
                "the read-only LDAC value cannot be changed while recovering"
            );
            // the confirmed values stay visible; only the inputs are disabled
            assert_eq!(
                button_rows(window).len(),
                12,
                "the confirmed gestures stay visible through the loss"
            );
            assert!(
                settings.get_case_available() && settings.get_atmospheric(),
                "the confirmed case value stays visible through the loss"
            );
            assert!(
                settings.get_case_language_available()
                    && settings.get_case_language() == PilotCaseLanguage::English,
                "the confirmed case language stays visible through the loss"
            );
            assert!(
                !settings.get_case_language_writable(),
                "the recovering link offers no case-language change"
            );
            assert!(
                settings.get_connections_available() && settings.get_dual_connections(),
                "the confirmed multipoint flag stays visible through the loss"
            );
            assert_eq!(
                source_rows(window).len(),
                4,
                "the remembered sources stay visible through the loss"
            );
            assert!(
                source_rows(window)
                    .iter()
                    .all(|row| !row.connectable && !row.disconnectable && !row.forgettable),
                "no source action is offered while the link is lost"
            );
            assert!(
                settings.get_ldac(),
                "the confirmed LDAC value is the captured initial one"
            );
        }

        // a submission on a disabled input is refused with the typed reason and never becomes the shown value
        let case_frames = ledger.frame_bodies(CASE_FEATURES_COMMAND).len();
        let ldac_frames = ledger.frame_bodies(LDAC_COMMAND).len();
        window.global::<PilotSettings>().invoke_set_ldac(false);
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Rejected,
            "a submission on a blocked card is answered, not dropped"
        );
        assert_eq!(
            window.global::<PilotSettings>().get_outcome_code().as_str(),
            "Rejected(Connection::Recovering)",
            "the refusal carries the typed blocked reason"
        );
        assert!(
            window.global::<PilotSettings>().get_ldac(),
            "the requested LDAC value is not shown as the confirmed one"
        );
        window
            .global::<PilotSettings>()
            .invoke_set_atmospheric(false);
        assert_eq!(
            window.global::<PilotSettings>().get_outcome_code().as_str(),
            "Rejected(Connection::Recovering)"
        );
        assert!(
            window.global::<PilotSettings>().get_atmospheric(),
            "the requested case value is not shown as the confirmed one"
        );
        assert_eq!(
            ledger.frame_bodies(CASE_FEATURES_COMMAND).len(),
            case_frames,
            "a blocked case submission sends no frame"
        );
        assert_eq!(
            ledger.frame_bodies(LDAC_COMMAND).len(),
            ldac_frames,
            "a blocked LDAC submission sends no frame"
        );

        // the session reconnects, synchronizes fresh state and only then offers writes again
        resume.send(()).expect("the reconnect has not timed out");
        wait(window, events, "the recovered writable session", |window| {
            window.global::<PilotConnection>().get_ready()
                && window.global::<PilotSettings>().get_writable()
        });
        wait(
            window,
            events,
            "the source actions after the recovery",
            |window| {
                source_rows(window)
                    .iter()
                    .any(|row| row.connectable || row.disconnectable)
            },
        );
        {
            let settings = window.global::<PilotSettings>();
            assert_eq!(
                settings.get_blocked_code().as_str(),
                "",
                "a freshly synchronized session has no blocked reason"
            );
            assert_eq!(
                button_rows(window).len(),
                12,
                "the gestures stay visible after the recovery"
            );
            assert!(
                settings.get_case_available(),
                "the case toggles stay visible after the recovery"
            );
            assert!(
                settings.get_case_language_available() && settings.get_case_language_writable(),
                "a freshly synchronized case language accepts changes again"
            );
            assert!(
                settings.get_connections_available(),
                "the multipoint flag stays visible after the recovery"
            );
            assert_eq!(
                source_rows(window).len(),
                4,
                "the remembered sources are shown again after the recovery"
            );
        }
        // and a change submitted now is applied
        window.global::<PilotSettings>().invoke_set_ldac(false);
        wait_for_settings(window, events, "the LDAC after the recovery");
        assert_eq!(
            window.global::<PilotSettings>().get_outcome(),
            PilotOutcome::Applied
        );
        assert!(!window.global::<PilotSettings>().get_ldac());

        super::stop();
        ledger.assert_released(2);
        assert_dispatch_stopped(events);
    });
}

/// The local diagnostic export: the user enables capture explicitly, the archive is written to the chosen
/// path, and it still contains the capture after the link was lost. No control identifier of the device, the
/// case or a remembered source reaches the window, the logs or the archive's names and contents.
#[test]
fn the_pilot_exports_a_redacted_archive_after_a_link_loss() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    respond_as(
        &opener,
        EntryKey::Saved(CONTROL_DEVICE_MAC[5]),
        TestDevice::A3954ControlIdentifiers,
    );
    *opener
        .behavior(EntryKey::Saved(CONTROL_DEVICE_MAC[5]))
        .reconnect_delay
        .lock()
        .expect("the behavior is not poisoned") = Duration::from_secs(5);
    let behavior = opener.behavior(EntryKey::Saved(CONTROL_DEVICE_MAC[5]));
    // installs the process-wide log capture; the assertion reads the buffer through `log_text`
    let _logs = captured_logs();
    with_headless_pilot_exporting(
        catalog(vec![saved_entry(CONTROL_DEVICE_MAC)]),
        opener,
        move |window, events, export| {
            wait_for_ready(window, events);
            window.global::<PilotDevices>().invoke_choose(SAVED);
            wait(
                window,
                events,
                "the control-identifier A3954 session",
                |window| {
                    window.global::<PilotConnection>().get_ready()
                        && window.global::<PilotConnection>().get_model().as_str() == "A3954"
                },
            );
            assert_eq!(
                window.global::<PilotConnection>().get_firmware().as_str(),
                "04.29 / 04.29 / 01.58",
                "the card keeps the confirmed model and firmware"
            );
            assert!(window.global::<PilotDiagnostics>().get_available());
            assert!(
                !window.global::<PilotDiagnostics>().get_capturing(),
                "capture is opt-in and starts paused"
            );

            // capture starts only on the explicit request, then the peer list is read and a remembered source
            // is acted on, so both the inbound peer pages and the outbound peer command are captured
            window
                .global::<PilotDiagnostics>()
                .invoke_set_capturing(true);
            assert!(window.global::<PilotDiagnostics>().get_capturing());
            window
                .global::<PilotSettings>()
                .invoke_set_dual_connections(false);
            wait_for_settings(window, events, "the captured multipoint disable");
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            window
                .global::<PilotSettings>()
                .invoke_set_dual_connections(true);
            wait_for_settings(window, events, "the captured multipoint enable");
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            wait(window, events, "the reread source list", |window| {
                source_rows(window).len() == 4
            });
            let connected = source_rows(window)
                .into_iter()
                .find(|row| row.connected)
                .expect("a connected remembered source");
            window
                .global::<PilotSettings>()
                .invoke_source_disconnect(connected.id);
            wait_for_source(
                window,
                events,
                "the captured source disconnect",
                connected.id,
                false,
            );
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            let forgotten = source_rows(window)
                .into_iter()
                .find(|row| !row.connected)
                .expect("a disconnected remembered source");
            window
                .global::<PilotSettings>()
                .invoke_source_forget(forgotten.id);
            wait_for_settings(window, events, "the captured source forget");
            assert_eq!(
                window.global::<PilotSettings>().get_outcome(),
                PilotOutcome::Applied
            );
            wait(window, events, "the shortened source list", |window| {
                source_rows(window).len() == 3
            });

            // the link is lost before the export; the archive still contains the captured exchange
            behavior.disconnect();
            wait(window, events, "the lost link", |window| {
                window.global::<PilotConnection>().get_state() != PilotConnectionState::Ready
            });
            window.global::<PilotDiagnostics>().invoke_export();
            wait(window, events, "the written archive", |window| {
                let diagnostics = window.global::<PilotDiagnostics>();
                !diagnostics.get_busy() && diagnostics.get_outcome() == PilotOutcome::Saved
            });
            assert!(
                export.exists(),
                "the export wrote the archive the chooser selected"
            );

            let (names, contents) = archive_text(export);
            assert!(names.iter().any(|name| name == "manifest.json"));
            assert!(names.iter().any(|name| name == "frames.jsonl"));
            for name in &names {
                assert_markers_absent(name, "an archive entry name");
            }
            let records = archive_records(export);
            assert!(
                !records.is_empty(),
                "the archive keeps the captured records"
            );

            // the peer pages are metadata-only: no payload and no address reached the archive
            let peer_list = records
                .iter()
                .find(|record| {
                    record["direction"] == serde_json::json!("inbound")
                        && record["command"] == serde_json::json!([11, 1])
                })
                .expect("the captured peer-list read");
            assert_eq!(peer_list["outcome"], serde_json::json!("metadata_only"));
            assert!(
                peer_list.get("frame_hex").is_none(),
                "a peer page keeps no payload in the archive"
            );

            // the outbound peer action is captured sanitized: its six address bytes are cleared in the
            // retained frame, so the source identifiers cannot be recovered from the archive
            let peer_action = records
                .iter()
                .find(|record| {
                    let command = &record["command"];
                    record["direction"] == serde_json::json!("outbound")
                        && (command == &serde_json::json!([11, 129])
                            || command == &serde_json::json!([11, 130])
                            || command == &serde_json::json!([11, 131]))
                        && record["outcome"] == serde_json::json!("sanitized")
                })
                .expect("the captured peer action");
            let frame_hex = peer_action["frame_hex"]
                .as_str()
                .expect("a sanitized peer action keeps its frame");
            assert_eq!(
                published_frame_body(frame_hex),
                vec![0; 6],
                "the outbound peer body is cleared before it reaches the archive"
            );

            assert_markers_absent(&contents, "the archive contents");
            assert_markers_absent(&window_text(window), "the window");
            assert_markers_absent(&log_text(), "the logs");

            // leaving the pilot while the link is still lost closes the session without waiting for the
            // pending recovery, and both links opened before the loss are released
            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}

/// An export in flight belongs to the selection and session it was started for: a device switch — while the
/// next profile opens or after it failed to open — never publishes the previous selection's result or path,
/// while an export of the same connection after its link was lost still belongs to it. No control identifier
/// of the device, the case or a remembered source reaches the window or the logs.
#[test]
fn an_export_of_the_previous_selection_never_changes_the_new_one() {
    let ledger = Arc::new(Ledger::default());
    let opener = TestOpener::new(Arc::clone(&ledger));
    respond_as(
        &opener,
        EntryKey::Virtual,
        TestDevice::A3954ControlIdentifiers,
    );
    // B never answers its discovery, so the window stays in the opening state while the export finishes.
    opener
        .behavior(EntryKey::Saved(SAVED_ADDRESS_B[5]))
        .hang_open
        .store(true, SeqCst);
    // C fails before a session exists, the other state a stale result must not change.
    *opener
        .behavior(EntryKey::Saved(SAVED_ADDRESS_C[5]))
        .fail_open
        .lock()
        .expect("the behavior is not poisoned") = Some(TransportError::Busy);
    // installs the process-wide log capture; the assertion reads the buffer through `log_text`
    let _logs = captured_logs();
    let directory = tempfile::tempdir().expect("temporary export directory");
    let export = directory.path().join("diagnostics.zip");
    let (release, release_rx) = mpsc::channel::<()>();
    let release_rx = Arc::new(Mutex::new(release_rx));
    let chosen = export.clone();
    let chooser = Arc::new(move || {
        release_rx
            .lock()
            .expect("the chooser is not poisoned")
            .recv_timeout(Duration::from_secs(10))
            .expect("the test releases the chooser");
        Some(chosen.clone())
    });
    with_headless_pilot_and_chooser(
        catalog(vec![
            saved_entry(SAVED_ADDRESS_B),
            saved_entry(SAVED_ADDRESS_C),
        ]),
        opener,
        OPEN_ATTEMPT_TIMEOUT,
        chooser,
        move |window, events| {
            wait_for_ready(window, events);
            assert!(window.global::<PilotDiagnostics>().get_available());

            // an export on the virtual device is held open in the save dialog, then the selection moves to a
            // profile that is still opening
            window.global::<PilotDiagnostics>().invoke_export();
            assert!(window.global::<PilotDiagnostics>().get_busy());
            window.global::<PilotDevices>().invoke_choose(1);
            assert!(window.global::<PilotDevices>().get_opening());
            release.send(()).expect("the chooser waits for the release");
            let stale = wait_for_event(events, "the stale export result", |event| {
                matches!(event, Event::DiagnosticsFinished { .. })
            });
            super::dispatch(stale);
            assert_no_export_result(window);

            // the profile fails to open: a queued open replaces the hung discovery
            window.global::<PilotDevices>().invoke_choose(2);
            wait(window, events, "the failed open", |window| {
                window.global::<PilotDevices>().get_open_failed()
            });
            assert_no_export_result(window);

            // a second export runs on the virtual device until C fails to open
            window.global::<PilotDevices>().invoke_choose(0);
            wait_for_ready(window, events);
            window.global::<PilotDiagnostics>().invoke_export();
            assert!(window.global::<PilotDiagnostics>().get_busy());
            window.global::<PilotDevices>().invoke_choose(2);
            wait(window, events, "the second failed open", |window| {
                window.global::<PilotDevices>().get_open_failed()
            });
            release.send(()).expect("the chooser waits for the release");
            let stale = wait_for_event(events, "the second stale export result", |event| {
                matches!(event, Event::DiagnosticsFinished { .. })
            });
            super::dispatch(stale);
            assert_no_export_result(window);

            // the opening and failed selections never published a device, case or peer identifier
            assert_markers_absent(&window_text(window), "the window");
            assert_markers_absent(&log_text(), "the logs");

            // both virtual links were released; the hung and the failed opens never opened one
            super::stop();
            ledger.assert_released(2);
            assert_dispatch_stopped(events);
        },
    );
}
