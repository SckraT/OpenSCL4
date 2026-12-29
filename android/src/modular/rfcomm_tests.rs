//! Bridge-level tests of the real Android RFCOMM transport.
//!
//! The tests drive the exported [`ModularSessionService`] and the real
//! [`AndroidRfcommTransportProvider`] with scripted connectors and with the
//! virtual A3954 behind a connector that reads chunks the way Kotlin's socket
//! read loop does. They cover the shapes of the platform exchange rather than
//! a physical Bluetooth link: fragmentation, several frames in one read, EOF,
//! write errors, permission denial and revocation, open cancellation, target
//! switching, pending receives on close, late chunks and repeated close.

use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{
    IDENTITY_COMMAND, ModelDriver, SOUND_MODE_COMMAND, STATE_COMMAND, SoundModeWrite, registry,
};
use openscl4_protocol::FrameDecoder;
use openscl4_transport::{ConnectTarget, LinkTx, RedactedMac, TransportError, TransportProvider};
use openscl4_transport_mock::{VirtualD1202, VirtualD1202C, VirtualSoundcoreDevice};
use tokio::sync::Notify;

use crate::serializable;

use super::{
    rfcomm::{
        AndroidRfcommConnector, AndroidRfcommError, AndroidRfcommLink, AndroidRfcommLinkError,
        AndroidRfcommTransportProvider, CHUNK_QUEUE_CAPACITY, ModularRfcommService,
        ModularRfcommTarget,
    },
    service::{ModularSessionListener, ModularSessionService},
    types::{
        ModularConnection, ModularIoStage, ModularListenerError, ModularRejection,
        ModularServiceError, ModularSessionFailure, ModularSessionView, ModularSoundMode,
        ModularSoundModeSetting, ModularTransportFailure, ModularWriteResult,
    },
};

const TIMEOUT: Duration = Duration::from_secs(15);
const A3954_IDENTITY_REPLY: &[u8] =
    b"\x09\xff\0\0\x01\x01\x05\x24\x0004.2904.29A3954DEMO0000000\xb8";
const A3954_STATE_REPLY: &[u8] = include_bytes!("../../../core/data/a3954-pilot-state.bin");
/// A Soundcore vendor-prefixed Service UUID used by a test A3954 target.
const TEST_SERVICE_UUID: &str = "0cf12d31-fac3-4553-bd80-d6832e703954";

fn serializable_mac(octets: [u8; 6]) -> serializable::MacAddr6 {
    serializable::MacAddr6(macaddr::MacAddr6::from(octets))
}

fn serializable_uuid(service: &str) -> serializable::Uuid {
    serializable::Uuid(uuid::Uuid::parse_str(service).expect("a test UUID"))
}

fn target(octets: [u8; 6], service: &str) -> ModularRfcommTarget {
    ModularRfcommTarget {
        mac_address: serializable_mac(octets),
        service_uuid: serializable_uuid(service),
        ambiguous_model: false,
    }
}

fn a3954_target(octets: [u8; 6]) -> ModularRfcommTarget {
    target(octets, TEST_SERVICE_UUID)
}

fn connect_target(target: &ModularRfcommTarget) -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets(target.mac_address.0.into_array()),
        service: (!target.ambiguous_model).then(|| target.service_uuid.0.into_bytes()),
    }
}

fn wait_until(what: &str, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if condition() {
            return;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for {what}");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_view(
    service: &ModularSessionService,
    what: &str,
    predicate: impl Fn(&ModularSessionView) -> bool,
) -> ModularSessionView {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let view = service.current_view();
        if predicate(&view) {
            return view;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for {what}; the last view is {view:?}");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_ready(service: &ModularSessionService) -> super::types::ModularSnapshot {
    let view = wait_for_view(service, "a ready session", |view| {
        matches!(view.connection, ModularConnection::Ready { .. })
    });
    let ModularConnection::Ready { snapshot } = view.connection else {
        unreachable!("the predicate only accepts a ready connection");
    };
    snapshot
}

fn wait_for_failure(service: &ModularSessionService) -> ModularSessionFailure {
    let view = wait_for_view(service, "a terminal failure", |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    let ModularConnection::Failed { failure, .. } = view.connection else {
        unreachable!("the predicate only accepts a failed connection");
    };
    failure
}

fn recorder_views() -> (
    Arc<Mutex<Vec<ModularSessionView>>>,
    Arc<dyn ModularSessionListener>,
) {
    let views = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&views);
    let listener: Arc<dyn ModularSessionListener> = Arc::new(RecordingListener(recorded));
    (views, listener)
}

struct RecordingListener(Arc<Mutex<Vec<ModularSessionView>>>);

impl ModularSessionListener for RecordingListener {
    fn on_view(&self, view: ModularSessionView) -> Result<(), ModularListenerError> {
        self.0
            .lock()
            .expect("the test recorder is never poisoned")
            .push(view);
        Ok(())
    }
}

fn command_of(frame: &[u8]) -> Option<[u8; 2]> {
    let bytes = frame.get(5..7)?;
    bytes.try_into().ok()
}

fn body_of(frame: &[u8]) -> &[u8] {
    let end = frame.len().saturating_sub(1);
    if frame.len() < 10 {
        return &[];
    }
    &frame[9..end]
}

fn inbound_frame(command: [u8; 2], body: &[u8]) -> Vec<u8> {
    let length = 9 + body.len() + 1;
    let mut frame = Vec::with_capacity(length);
    frame.extend_from_slice(&[0x09, 0xff, 0x00, 0x00, 0x01]);
    frame.extend_from_slice(&command);
    frame.extend_from_slice(
        &u16::try_from(length)
            .expect("a test frame fits u16")
            .to_le_bytes(),
    );
    frame.extend_from_slice(body);
    let checksum = frame.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    frame.push(checksum);
    frame
}

fn updated_a3954_state(initial: &[u8], write: [u8; 4]) -> Vec<u8> {
    let mut frame = initial.to_vec();
    let end = frame.len() - 1;
    SoundModeWrite::decode(&write)
        .expect("the outbound sound-mode body is the measured layout")
        .apply_to_state(&mut frame[9..end])
        .expect("the fixture carries the measured A3954 layout");
    let checksum = frame[..end]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    frame[end] = checksum;
    frame
}

/// Hands chunks to the Rust link from a blocking thread, like Kotlin's I/O
/// thread does. `blocking_send` must never run on a Tokio worker thread.
async fn push_from_blocking_thread(link: &Arc<AndroidRfcommLink>, chunks: Vec<Vec<u8>>) {
    let link = Arc::clone(link);
    tokio::task::spawn_blocking(move || {
        for chunk in chunks {
            if link.push_chunk(chunk).is_err() {
                break;
            }
        }
    })
    .await
    .expect("the blocking push finishes");
}

/// A scripted A3954 responder in the shape of the Kotlin connector.
///
/// It answers the identity and state reads, applies a sound-mode write to its
/// state and delivers the write acknowledgement together with the read-back
/// state frame in one chunk (two frames in one read).
struct ScriptedA3954Connector {
    link: Mutex<Option<Arc<AndroidRfcommLink>>>,
    writes: Mutex<Vec<Vec<u8>>>,
    state: Mutex<Vec<u8>>,
    pending_ack: Mutex<Option<Vec<u8>>>,
    pushed: Mutex<Vec<Vec<u8>>>,
    open_calls: AtomicUsize,
    close_calls: AtomicUsize,
    open_error: Mutex<Option<AndroidRfcommError>>,
    write_error: Mutex<Option<AndroidRfcommError>>,
    targets: Mutex<Vec<ModularRfcommTarget>>,
    opened_override: Mutex<Option<ModularRfcommService>>,
}

impl ScriptedA3954Connector {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            link: Mutex::new(None),
            writes: Mutex::new(Vec::new()),
            state: Mutex::new(A3954_STATE_REPLY.to_vec()),
            pending_ack: Mutex::new(None),
            pushed: Mutex::new(Vec::new()),
            open_calls: AtomicUsize::new(0),
            close_calls: AtomicUsize::new(0),
            open_error: Mutex::new(None),
            write_error: Mutex::new(None),
            targets: Mutex::new(Vec::new()),
            opened_override: Mutex::new(None),
        })
    }

    fn link(&self) -> Arc<AndroidRfcommLink> {
        self.link
            .lock()
            .expect("the link slot is never poisoned")
            .clone()
            .expect("the connector opened a link")
    }

    fn writes(&self) -> Vec<Vec<u8>> {
        self.writes
            .lock()
            .expect("the write list is never poisoned")
            .clone()
    }

    fn pushed(&self) -> Vec<Vec<u8>> {
        self.pushed
            .lock()
            .expect("the pushed list is never poisoned")
            .clone()
    }

    fn close_calls(&self) -> usize {
        self.close_calls.load(Ordering::SeqCst)
    }

    fn set_write_error(&self, error: AndroidRfcommError) {
        *self
            .write_error
            .lock()
            .expect("the write error slot is never poisoned") = Some(error);
    }

    fn set_opened_override(&self, opened: ModularRfcommService) {
        *self
            .opened_override
            .lock()
            .expect("the opened override slot is never poisoned") = Some(opened);
    }
}

#[async_trait]
impl AndroidRfcommConnector for ScriptedA3954Connector {
    async fn open(
        &self,
        target: ModularRfcommTarget,
        link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        self.targets
            .lock()
            .expect("the target list is never poisoned")
            .push(target.clone());
        *self.link.lock().expect("the link slot is never poisoned") = Some(link);
        if let Some(error) = *self
            .open_error
            .lock()
            .expect("the open error slot is never poisoned")
        {
            return Err(error);
        }
        if let Some(opened) = self
            .opened_override
            .lock()
            .expect("the opened override slot is never poisoned")
            .clone()
        {
            return Ok(opened);
        }
        Ok(ModularRfcommService {
            mac_address: target.mac_address,
            service_uuid: target.service_uuid,
        })
    }

    async fn write(&self, data: Vec<u8>) -> Result<(), AndroidRfcommError> {
        if let Some(error) = *self
            .write_error
            .lock()
            .expect("the write error slot is never poisoned")
        {
            return Err(error);
        }
        self.writes
            .lock()
            .expect("the write list is never poisoned")
            .push(data.clone());
        let link = self.link();
        let Some(command) = command_of(&data) else {
            return Ok(());
        };
        if command == IDENTITY_COMMAND {
            let chunk = A3954_IDENTITY_REPLY.to_vec();
            self.pushed
                .lock()
                .expect("the pushed list is never poisoned")
                .push(chunk.clone());
            push_from_blocking_thread(&link, vec![chunk]).await;
        } else if command == STATE_COMMAND {
            let ack = self
                .pending_ack
                .lock()
                .expect("the ack slot is never poisoned")
                .take();
            let state = self
                .state
                .lock()
                .expect("the state slot is never poisoned")
                .clone();
            let mut chunks = Vec::new();
            if let Some(ack) = ack {
                chunks.push(ack);
            }
            chunks.push(state);
            self.pushed
                .lock()
                .expect("the pushed list is never poisoned")
                .push(chunks.concat());
            push_from_blocking_thread(&link, chunks).await;
        } else if command == SOUND_MODE_COMMAND {
            let body: [u8; 4] = body_of(&data)
                .try_into()
                .map_err(|_| AndroidRfcommError::Io)?;
            let updated = updated_a3954_state(
                &self.state.lock().expect("the state slot is never poisoned"),
                body,
            );
            *self.state.lock().expect("the state slot is never poisoned") = updated;
            *self
                .pending_ack
                .lock()
                .expect("the ack slot is never poisoned") =
                Some(inbound_frame(SOUND_MODE_COMMAND, &[]));
        }
        Ok(())
    }

    fn close_socket(&self) {
        self.close_calls.fetch_add(1, Ordering::SeqCst);
    }
}

/// A connector that always refuses to open with a typed error.
struct RefusingConnector {
    error: AndroidRfcommError,
    open_calls: AtomicUsize,
}

impl RefusingConnector {
    fn new(error: AndroidRfcommError) -> Arc<Self> {
        Arc::new(Self {
            error,
            open_calls: AtomicUsize::new(0),
        })
    }
}

#[async_trait]
impl AndroidRfcommConnector for RefusingConnector {
    async fn open(
        &self,
        _target: ModularRfcommTarget,
        _link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        Err(self.error)
    }

    async fn write(&self, _data: Vec<u8>) -> Result<(), AndroidRfcommError> {
        Err(AndroidRfcommError::Closed)
    }

    fn close_socket(&self) {}
}

/// A gate that holds the platform read loop before it pushes any chunk.
struct ChunkGate {
    open: Mutex<bool>,
    available: Condvar,
}

impl ChunkGate {
    fn closed() -> Arc<Self> {
        Arc::new(Self {
            open: Mutex::new(false),
            available: Condvar::new(),
        })
    }

    fn open(&self) {
        *self.open.lock().expect("the gate is never poisoned") = true;
        self.available.notify_all();
    }

    fn wait(&self) {
        let mut open = self.open.lock().expect("the gate is never poisoned");
        while !*open {
            open = self
                .available
                .wait(open)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

/// A connector over a virtual transport whose pump re-chunks the stream the
/// way a Kotlin socket read loop delivers chunks on an I/O thread.
struct VirtualConnector {
    provider: Arc<dyn TransportProvider>,
    link: Mutex<Option<Arc<AndroidRfcommLink>>>,
    targets: Mutex<Vec<ModularRfcommTarget>>,
    writes: Mutex<Vec<Vec<u8>>>,
    tx: Mutex<Option<Box<dyn LinkTx>>>,
    open_calls: AtomicUsize,
    close_calls: AtomicUsize,
    pump_finished: Arc<AtomicBool>,
    piece_size: Option<usize>,
    gate: Option<Arc<ChunkGate>>,
    write_error: Mutex<Option<AndroidRfcommError>>,
    closed: AtomicBool,
}

impl VirtualConnector {
    fn new(provider: Arc<dyn TransportProvider>) -> Arc<Self> {
        Arc::new(Self {
            provider,
            link: Mutex::new(None),
            targets: Mutex::new(Vec::new()),
            writes: Mutex::new(Vec::new()),
            tx: Mutex::new(None),
            open_calls: AtomicUsize::new(0),
            close_calls: AtomicUsize::new(0),
            pump_finished: Arc::new(AtomicBool::new(false)),
            piece_size: None,
            gate: None,
            write_error: Mutex::new(None),
            closed: AtomicBool::new(false),
        })
    }

    fn a3954() -> Arc<Self> {
        Self::new(Arc::new(VirtualSoundcoreDevice))
    }

    fn with_piece_size(mut self: Arc<Self>, piece_size: usize) -> Arc<Self> {
        Arc::get_mut(&mut self)
            .expect("no other reference exists while configuring the connector")
            .piece_size = Some(piece_size);
        self
    }

    fn with_gate(mut self: Arc<Self>, gate: Arc<ChunkGate>) -> Arc<Self> {
        Arc::get_mut(&mut self)
            .expect("no other reference exists while configuring the connector")
            .gate = Some(gate);
        self
    }

    fn link(&self) -> Arc<AndroidRfcommLink> {
        self.link
            .lock()
            .expect("the link slot is never poisoned")
            .clone()
            .expect("the connector opened a link")
    }

    fn targets(&self) -> Vec<ModularRfcommTarget> {
        self.targets
            .lock()
            .expect("the target list is never poisoned")
            .clone()
    }

    fn writes(&self) -> Vec<Vec<u8>> {
        self.writes
            .lock()
            .expect("the write list is never poisoned")
            .clone()
    }

    fn close_calls(&self) -> usize {
        self.close_calls.load(Ordering::SeqCst)
    }

    fn pump_finished(&self) -> bool {
        self.pump_finished.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl AndroidRfcommConnector for VirtualConnector {
    async fn open(
        &self,
        target: ModularRfcommTarget,
        link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError> {
        self.open_calls.fetch_add(1, Ordering::SeqCst);
        self.closed.store(false, Ordering::SeqCst);
        self.targets
            .lock()
            .expect("the target list is never poisoned")
            .push(target.clone());
        let transport = self
            .provider
            .connect(&connect_target(&target))
            .await
            .map_err(|_| AndroidRfcommError::ServiceUnavailable)?;
        let (tx, mut rx) = transport.split();
        *self.tx.lock().expect("the tx slot is never poisoned") = Some(tx);
        *self.link.lock().expect("the link slot is never poisoned") = Some(Arc::clone(&link));
        let handle = tokio::runtime::Handle::current();
        let finished = Arc::clone(&self.pump_finished);
        let piece_size = self.piece_size;
        let gate = self.gate.clone();
        thread::spawn(move || {
            while let Ok(bytes) = handle.block_on(rx.recv()) {
                if let Some(gate) = &gate {
                    gate.wait();
                }
                let pieces: Vec<Vec<u8>> = match piece_size {
                    Some(size) => bytes.chunks(size).map(<[u8]>::to_vec).collect(),
                    None => vec![bytes.to_vec()],
                };
                for piece in pieces {
                    if link.push_chunk(piece).is_err() {
                        finished.store(true, Ordering::SeqCst);
                        return;
                    }
                }
            }
            finished.store(true, Ordering::SeqCst);
        });
        Ok(ModularRfcommService {
            mac_address: target.mac_address,
            service_uuid: target.service_uuid,
        })
    }

    async fn write(&self, data: Vec<u8>) -> Result<(), AndroidRfcommError> {
        if let Some(error) = *self
            .write_error
            .lock()
            .expect("the write error slot is never poisoned")
        {
            return Err(error);
        }
        self.writes
            .lock()
            .expect("the write list is never poisoned")
            .push(data.clone());
        let mut tx = self
            .tx
            .lock()
            .expect("the tx slot is never poisoned")
            .take()
            .ok_or(AndroidRfcommError::Closed)?;
        let result = tx
            .send(Bytes::from(data))
            .await
            .map_err(|_| AndroidRfcommError::Io);
        if result.is_ok() && !self.closed.load(Ordering::SeqCst) {
            *self.tx.lock().expect("the tx slot is never poisoned") = Some(tx);
        }
        result
    }

    fn close_socket(&self) {
        self.close_calls.fetch_add(1, Ordering::SeqCst);
        self.closed.store(true, Ordering::SeqCst);
        // Dropping the virtual transmitter ends the pump's read loop; the
        // synchronous platform close cannot await the async trait close.
        let _ = self
            .tx
            .lock()
            .expect("the tx slot is never poisoned")
            .take();
    }
}

/// A connector whose write parks until the test releases it, while chunks can
/// still be delivered through the link.
struct GatedWriteConnector {
    link: Mutex<Option<Arc<AndroidRfcommLink>>>,
    write_started: Notify,
    release_write: Notify,
    write_completed: AtomicBool,
}

impl GatedWriteConnector {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            link: Mutex::new(None),
            write_started: Notify::new(),
            release_write: Notify::new(),
            write_completed: AtomicBool::new(false),
        })
    }

    fn link(&self) -> Arc<AndroidRfcommLink> {
        self.link
            .lock()
            .expect("the link slot is never poisoned")
            .clone()
            .expect("the connector opened a link")
    }
}

#[async_trait]
impl AndroidRfcommConnector for GatedWriteConnector {
    async fn open(
        &self,
        target: ModularRfcommTarget,
        link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError> {
        *self.link.lock().expect("the link slot is never poisoned") = Some(link);
        Ok(ModularRfcommService {
            mac_address: target.mac_address,
            service_uuid: target.service_uuid,
        })
    }

    async fn write(&self, _data: Vec<u8>) -> Result<(), AndroidRfcommError> {
        self.write_started.notify_one();
        self.release_write.notified().await;
        self.write_completed.store(true, Ordering::SeqCst);
        Ok(())
    }

    fn close_socket(&self) {}
}

/// A connector whose open future never resolves; dropping the session's
/// connect attempt must drop it (UniFFI then cancels Kotlin's coroutine).
struct BlockingOpenConnector {
    entered: AtomicBool,
    cancelled: AtomicUsize,
    close_calls: AtomicUsize,
    link: Mutex<Option<Arc<AndroidRfcommLink>>>,
}

impl BlockingOpenConnector {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            entered: AtomicBool::new(false),
            cancelled: AtomicUsize::new(0),
            close_calls: AtomicUsize::new(0),
            link: Mutex::new(None),
        })
    }

    fn link(&self) -> Arc<AndroidRfcommLink> {
        self.link
            .lock()
            .expect("the link slot is never poisoned")
            .clone()
            .expect("the connector opened a link")
    }
}

/// Counts the drop of the pending foreign call, which is where UniFFI invokes
/// the dropped-callback and cancels the Kotlin coroutine.
struct DropCounter<'a>(&'a BlockingOpenConnector);

impl Drop for DropCounter<'_> {
    fn drop(&mut self) {
        self.0.cancelled.fetch_add(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl AndroidRfcommConnector for BlockingOpenConnector {
    async fn open(
        &self,
        _target: ModularRfcommTarget,
        link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError> {
        *self.link.lock().expect("the link slot is never poisoned") = Some(link);
        self.entered.store(true, Ordering::SeqCst);
        let _drop = DropCounter(self);
        std::future::pending::<Result<ModularRfcommService, AndroidRfcommError>>().await
    }

    async fn write(&self, _data: Vec<u8>) -> Result<(), AndroidRfcommError> {
        Err(AndroidRfcommError::Closed)
    }

    fn close_socket(&self) {
        self.close_calls.fetch_add(1, Ordering::SeqCst);
    }
}

/// A connector whose `open` returns a link immediately and counts the calls.
struct LinkOnlyConnector {
    link: Mutex<Option<Arc<AndroidRfcommLink>>>,
    close_calls: AtomicUsize,
    write_calls: AtomicUsize,
}

impl LinkOnlyConnector {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            link: Mutex::new(None),
            close_calls: AtomicUsize::new(0),
            write_calls: AtomicUsize::new(0),
        })
    }

    fn link(&self) -> Arc<AndroidRfcommLink> {
        self.link
            .lock()
            .expect("the link slot is never poisoned")
            .clone()
            .expect("the connector opened a link")
    }
}

#[async_trait]
impl AndroidRfcommConnector for LinkOnlyConnector {
    async fn open(
        &self,
        target: ModularRfcommTarget,
        link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError> {
        *self.link.lock().expect("the link slot is never poisoned") = Some(link);
        Ok(ModularRfcommService {
            mac_address: target.mac_address,
            service_uuid: target.service_uuid,
        })
    }

    async fn write(&self, _data: Vec<u8>) -> Result<(), AndroidRfcommError> {
        self.write_calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    fn close_socket(&self) {
        self.close_calls.fetch_add(1, Ordering::SeqCst);
    }
}

/// A connector whose writes fail with the configured typed error.
struct WriteFailingConnector {
    link: Mutex<Option<Arc<AndroidRfcommLink>>>,
    write_error: AndroidRfcommError,
}

impl WriteFailingConnector {
    fn new(write_error: AndroidRfcommError) -> Arc<Self> {
        Arc::new(Self {
            link: Mutex::new(None),
            write_error,
        })
    }
}

#[async_trait]
impl AndroidRfcommConnector for WriteFailingConnector {
    async fn open(
        &self,
        target: ModularRfcommTarget,
        link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError> {
        *self.link.lock().expect("the link slot is never poisoned") = Some(link);
        Ok(ModularRfcommService {
            mac_address: target.mac_address,
            service_uuid: target.service_uuid,
        })
    }

    async fn write(&self, _data: Vec<u8>) -> Result<(), AndroidRfcommError> {
        Err(self.write_error)
    }

    fn close_socket(&self) {}
}

#[test]
fn real_rfcomm_provider_reaches_ready_and_confirms_a_mode_cycle() {
    let service = ModularSessionService::new();
    let connector = VirtualConnector::a3954();
    let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x01]);
    service
        .open_real(target.clone(), connector.clone())
        .expect("the real RFCOMM session opens");

    let snapshot = wait_for_ready(&service);
    assert_eq!(snapshot.model, "A3954");
    assert_eq!(connector.targets(), vec![target]);
    assert!(
        connector.writes().len() >= 2,
        "the session sent its identity and state reads through the connector"
    );

    let cycle = service
        .cycle_sound_mode()
        .expect("the confirmed session writes its sound mode");
    assert!(
        matches!(cycle.changed, ModularWriteResult::Applied { .. }),
        "the changed mode is confirmed: {:?}",
        cycle.changed
    );
    assert!(
        matches!(cycle.restored, ModularWriteResult::Applied { .. }),
        "the restored mode is confirmed: {:?}",
        cycle.restored
    );

    service.close_session().expect("close");
    assert_eq!(connector.close_calls(), 1);
    wait_until("the read pump to finish after close", || {
        connector.pump_finished()
    });
    assert!(!service.is_open());
}

#[test]
fn two_devices_of_one_model_are_distinct_targets_and_late_chunks_stay_with_the_old_link() {
    let first = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x01]);
    let second = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x02]);
    assert_ne!(
        first, second,
        "two devices of one model with the same service UUID are different targets"
    );
    assert!(first.service_uuid == second.service_uuid);

    let service = ModularSessionService::new();
    let first_connector = VirtualConnector::a3954();
    service
        .open_real(first.clone(), first_connector.clone())
        .expect("the first target opens");
    wait_for_ready(&service);
    assert_eq!(first_connector.targets(), vec![first.clone()]);
    let old_link = first_connector.link();
    service.close_session().expect("close the first target");
    wait_until("the first read pump to finish", || {
        first_connector.pump_finished()
    });

    let second_connector = VirtualConnector::a3954();
    service
        .open_real(second.clone(), second_connector.clone())
        .expect("the second target opens");
    wait_for_ready(&service);
    assert_eq!(second_connector.targets(), vec![second.clone()]);
    assert!(
        second_connector.targets()[0].mac_address
            == serializable_mac([0x10, 0x20, 0x30, 0x40, 0x50, 0x02])
    );

    // A chunk read from the old socket after its link closed must not reach
    // the new session: the old link refuses it with a typed error.
    assert_eq!(
        old_link.push_chunk(vec![0x09, 0xff, 0x00]),
        Err(AndroidRfcommLinkError::Closed)
    );
    // The new session is still only fed by the new connector's link.
    assert!(matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    ));
    service.close_session().expect("close the second target");
}

#[test]
fn a_failed_real_connection_is_typed_and_never_falls_back_to_the_demo_session() {
    let service = ModularSessionService::new();
    let (views, listener) = recorder_views();
    let _subscription = service.subscribe(listener);
    let connector = RefusingConnector::new(AndroidRfcommError::PermissionDenied);
    let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x03]);

    service
        .open_real(target, connector.clone())
        .expect("open returns before the platform failure");
    assert_eq!(
        wait_for_failure(&service),
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Connect,
            failure: ModularTransportFailure::AccessDenied,
        }
    );
    assert_eq!(connector.open_calls.load(Ordering::SeqCst), 1);
    let seen = views
        .lock()
        .expect("the recorder is never poisoned")
        .clone();
    assert!(
        !seen.iter().any(|view| matches!(
            &view.connection,
            ModularConnection::Ready { snapshot } if snapshot.model == "A3954"
        )),
        "a refused real target must never open the virtual A3954 instead: {seen:?}"
    );
    assert!(
        !seen.iter().any(|view| matches!(
            view.connection,
            ModularConnection::Ready { .. } | ModularConnection::ReadOnly { .. }
        )),
        "no session state may be confirmed after the refusal: {seen:?}"
    );
}

#[test]
fn the_service_uuid_metadata_selects_the_d1202_family_code() {
    let d1202 = registry::service_id(ModelDriver::D1202).expect("the D1202 service UUID");
    let d1202c = registry::service_id(ModelDriver::D1202C).expect("the D1202C service UUID");
    let service_uuid = |octets: [u8; 16]| serializable::Uuid(uuid::Uuid::from_bytes(octets));

    let service = ModularSessionService::new();
    let connector = VirtualConnector::new(Arc::new(VirtualD1202));
    let target = ModularRfcommTarget {
        mac_address: serializable_mac([0x10, 0x20, 0x30, 0x40, 0x50, 0x04]),
        service_uuid: service_uuid(d1202),
        ambiguous_model: false,
    };
    service
        .open_real(target.clone(), connector.clone())
        .expect("the D1202 target opens");
    let snapshot = wait_for_ready(&service);
    assert_eq!(
        snapshot.model, "D1202",
        "the selected service UUID selected the public code"
    );
    assert_eq!(connector.targets(), std::slice::from_ref(&target));
    service.close_session().expect("close D1202");

    // The same paired address can select a different service on the next open.
    let connector = VirtualConnector::new(Arc::new(VirtualD1202C));
    let target = ModularRfcommTarget {
        mac_address: target.mac_address,
        service_uuid: service_uuid(d1202c),
        ambiguous_model: false,
    };
    service
        .open_real(target.clone(), connector.clone())
        .expect("the D1202C target opens");
    let snapshot = wait_for_ready(&service);
    assert_eq!(snapshot.model, "D1202C");
    assert_eq!(connector.targets(), vec![target]);
    service.close_session().expect("close D1202C");
}

#[test]
fn a_contradictory_family_target_opens_read_only_through_its_real_service_without_spp() {
    let d1202 = registry::service_id(ModelDriver::D1202).expect("the D1202 service UUID");
    let service = ModularSessionService::new();
    let connector = VirtualConnector::new(Arc::new(VirtualD1202));
    // No SPP or unrelated vendor service is present: the contradictory pair
    // opens the real D1202 service but suppresses the model hint.
    let ambiguous = ModularRfcommTarget {
        mac_address: serializable_mac([0x10, 0x20, 0x30, 0x40, 0x50, 0x07]),
        service_uuid: serializable::Uuid(uuid::Uuid::from_bytes(d1202)),
        ambiguous_model: true,
    };
    service
        .open_real(ambiguous, connector.clone())
        .expect("the contradictory family target opens its read-only session");
    let view = wait_for_view(
        &service,
        "the contradictory family read-only view",
        |view| matches!(view.connection, ModularConnection::ReadOnly { .. }),
    );
    let ModularConnection::ReadOnly {
        reason,
        last_confirmed,
        ..
    } = &view.connection
    else {
        unreachable!("the predicate only accepts a read-only connection");
    };
    assert_eq!(
        *reason,
        super::types::ModularReadOnlyReason::AmbiguousModel,
        "the shared identity rule refuses to select D1202 or D1202C without its UUID"
    );
    assert!(
        last_confirmed.is_none(),
        "the read-only view does not publish a writable snapshot"
    );
    let targets = connector.targets();
    assert_eq!(targets.len(), 1);
    assert_eq!(
        targets[0].service_uuid.0,
        uuid::Uuid::from_bytes(d1202),
        "the platform connector still opens the real discovered service without SPP"
    );
    let before = connector.writes().len();
    let result = service
        .write_setting(
            view.session_token,
            view.revision,
            "dualConnections".to_owned(),
            "{\"type\":\"bool\",\"value\":true}".to_owned(),
        )
        .expect("a typed read-only refusal");
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::ReadOnly,
        }
    );
    assert_eq!(
        connector.writes().len(),
        before,
        "the contradictory family connection sends no write frame"
    );
    service
        .close_session()
        .expect("close the ambiguous session");
}

#[test]
fn a_non_discriminating_family_service_stays_read_only_without_any_write() {
    let service = ModularSessionService::new();
    let connector = VirtualConnector::new(Arc::new(VirtualD1202));
    // A caller that opens a service with no recorded D1202-family hint (for
    // example the serial-port profile) also stays read-only.
    let ambiguous = target(
        [0x10, 0x20, 0x30, 0x40, 0x50, 0x06],
        "00001101-0000-1000-8000-00805f9b34fb",
    );
    service
        .open_real(ambiguous, connector.clone())
        .expect("the ambiguous target opens its read-only session");
    let view = wait_for_view(&service, "the ambiguous family read-only view", |view| {
        matches!(view.connection, ModularConnection::ReadOnly { .. })
    });
    let ModularConnection::ReadOnly {
        reason,
        last_confirmed,
        ..
    } = &view.connection
    else {
        unreachable!("the predicate only accepts a read-only connection");
    };
    assert_eq!(
        *reason,
        super::types::ModularReadOnlyReason::AmbiguousModel,
        "the shared identity rule refuses to select D1202 or D1202C without its UUID"
    );
    assert!(
        last_confirmed.is_none(),
        "the read-only view does not publish a writable snapshot"
    );

    let before = connector.writes().len();
    let result = service
        .write_setting(
            view.session_token,
            view.revision,
            "dualConnections".to_owned(),
            "{\"type\":\"bool\",\"value\":true}".to_owned(),
        )
        .expect("a typed read-only refusal");
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::ReadOnly,
        }
    );
    assert_eq!(
        connector.writes().len(),
        before,
        "the ambiguous family connection sends no write frame"
    );
    service
        .close_session()
        .expect("close the ambiguous session");
}

#[test]
fn permission_denial_and_revocation_are_typed() {
    let service = ModularSessionService::new();
    let connector = ScriptedA3954Connector::new();
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x06]),
            connector.clone(),
        )
        .expect("open");
    wait_for_ready(&service);

    // A permission revoked while writing arrives as the typed send failure.
    connector.set_write_error(AndroidRfcommError::PermissionDenied);
    let _ = service.set_sound_mode(ModularSoundModeSetting {
        mode: ModularSoundMode::Normal,
        position: 6,
    });
    assert_eq!(
        wait_for_failure(&service),
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Send,
            failure: ModularTransportFailure::AccessDenied,
        }
    );
    let _ = service.close_session();

    // A permission revoked while reading is the typed receive failure.
    let connector = ScriptedA3954Connector::new();
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x07]),
            connector.clone(),
        )
        .expect("open");
    wait_for_ready(&service);
    connector
        .link()
        .read_ended(AndroidRfcommError::PermissionDenied);
    assert_eq!(
        wait_for_failure(&service),
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Receive,
            failure: ModularTransportFailure::AccessDenied,
        }
    );
    let _ = service.close_session();
}

#[test]
fn eof_and_write_failure_are_typed() {
    let service = ModularSessionService::new();
    let connector = ScriptedA3954Connector::new();
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x08]),
            connector.clone(),
        )
        .expect("open");
    wait_for_ready(&service);
    connector.link().read_ended(AndroidRfcommError::EndOfStream);
    assert_eq!(
        wait_for_failure(&service),
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Receive,
            failure: ModularTransportFailure::Disconnected,
        }
    );
    let _ = service.close_session();

    let connector = ScriptedA3954Connector::new();
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x09]),
            connector.clone(),
        )
        .expect("open");
    wait_for_ready(&service);
    connector.set_write_error(AndroidRfcommError::Io);
    let result = service
        .set_sound_mode(ModularSoundModeSetting {
            mode: ModularSoundMode::Normal,
            position: 6,
        })
        .expect("the service is still open while the send fails");
    assert!(
        !matches!(result, ModularWriteResult::Applied { .. }),
        "a failed write cannot be reported as applied: {result:?}"
    );
    assert_eq!(
        wait_for_failure(&service),
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Send,
            failure: ModularTransportFailure::Io,
        }
    );
    let _ = service.close_session();
}

#[test]
fn fragmented_chunks_are_decoded_by_the_shared_decoder() {
    let service = ModularSessionService::new();
    let connector = VirtualConnector::a3954().with_piece_size(3);
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x0a]),
            connector.clone(),
        )
        .expect("open");
    let snapshot = wait_for_ready(&service);
    assert_eq!(
        snapshot.model, "A3954",
        "the session's shared streaming decoder reassembles a read split into three-byte chunks"
    );
    let cycle = service.cycle_sound_mode().expect("cycle");
    assert!(matches!(cycle.changed, ModularWriteResult::Applied { .. }));
    assert!(matches!(cycle.restored, ModularWriteResult::Applied { .. }));
    let _ = service.close_session();
}

#[test]
fn several_frames_in_one_chunk_are_decoded() {
    let service = ModularSessionService::new();
    let connector = ScriptedA3954Connector::new();
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x0b]),
            connector.clone(),
        )
        .expect("open");
    let snapshot = wait_for_ready(&service);
    assert_eq!(snapshot.mode, Some(ModularSoundMode::NoiseCanceling));

    let before = connector.pushed().len();
    let result = service
        .set_sound_mode(ModularSoundModeSetting {
            mode: ModularSoundMode::Normal,
            position: 6,
        })
        .expect("the write is accepted");
    let ModularWriteResult::Applied { snapshot } = result else {
        panic!("a fresh read-back must confirm the mode: {result:?}");
    };
    assert_eq!(snapshot.mode, Some(ModularSoundMode::Normal));
    assert_eq!(snapshot.mode_position, Some(6));

    let pushed = connector.pushed();
    let combined = pushed[before..]
        .iter()
        .map(|chunk| {
            let mut decoder = FrameDecoder::default();
            decoder.push(chunk);
            let mut commands = Vec::new();
            while let Ok(Some(frame)) = decoder.next_frame() {
                commands.push(frame.command);
            }
            commands
        })
        .any(|commands| commands == vec![SOUND_MODE_COMMAND, STATE_COMMAND]);
    assert!(
        combined,
        "the acknowledgement and the state frame arrived in one read and both were decoded"
    );
    assert_eq!(
        connector
            .writes()
            .iter()
            .filter(|frame| command_of(frame) == Some(SOUND_MODE_COMMAND))
            .count(),
        1,
        "one sound-mode frame reached the platform"
    );
    service.close_session().expect("close");
}

#[test]
fn parallel_exchange_reads_while_a_write_is_pending() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    runtime.block_on(async {
        let connector = GatedWriteConnector::new();
        let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x0c]);
        let link = AndroidRfcommTransportProvider::new(connector.clone())
            .connect(&connect_target(&target))
            .await
            .expect("the provider opens the link");
        assert_eq!(
            link.service_uuid(),
            Some(target.service_uuid.0.into_bytes())
        );
        let (mut tx, mut rx) = link.split();
        let sending = tokio::spawn(async move { tx.send(Bytes::from_static(b"request")).await });
        connector.write_started.notified().await;

        // The write is parked inside the platform connector. A chunk pushed
        // from the read side is still delivered, so the two directions do not
        // serialize on each other.
        let link_handle = connector.link();
        let pushing =
            tokio::task::spawn_blocking(move || link_handle.push_chunk(b"reply".to_vec()));
        pushing
            .await
            .expect("the pusher joins")
            .expect("the chunk is queued");
        let chunk = tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("recv completes while the write is still pending")
            .expect("the chunk arrives");
        assert_eq!(&chunk[..], b"reply");
        assert!(!connector.write_completed.load(Ordering::SeqCst));

        connector.release_write.notify_one();
        sending
            .await
            .expect("the sending task joins")
            .expect("the write completes after its gate opens");
        assert!(connector.write_completed.load(Ordering::SeqCst));
    });
}

#[test]
fn closing_releases_a_pending_recv_refuses_late_chunks_and_is_idempotent() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    runtime.block_on(async {
        let connector = LinkOnlyConnector::new();
        let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x0d]);
        let link = AndroidRfcommTransportProvider::new(connector.clone())
            .connect(&connect_target(&target))
            .await
            .expect("the provider opens the link");
        let link_handle = connector.link();
        let (mut tx, mut rx) = link.split();
        let receiving = tokio::spawn(async move { rx.recv().await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(
            !receiving.is_finished(),
            "the receive is pending before the close"
        );

        tx.close().await;
        let received = tokio::time::timeout(Duration::from_secs(2), receiving)
            .await
            .expect("close releases the pending recv")
            .expect("the receiver task joins");
        assert_eq!(received, Err(TransportError::Closed));
        assert_eq!(connector.close_calls.load(Ordering::SeqCst), 1);

        // A late chunk from the closed socket is refused with a typed error
        // and the second close does not call the platform again.
        assert_eq!(
            link_handle.push_chunk(vec![0x09, 0xff]),
            Err(AndroidRfcommLinkError::Closed)
        );
        tx.close().await;
        assert_eq!(connector.close_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            tx.send(Bytes::from_static(b"late")).await,
            Err(TransportError::Closed)
        );
    });
}

#[test]
fn the_bounded_chunk_queue_applies_backpressure_without_losing_chunks() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    runtime.block_on(async {
        let connector = LinkOnlyConnector::new();
        let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x15]);
        let link = AndroidRfcommTransportProvider::new(connector.clone())
            .connect(&connect_target(&target))
            .await
            .expect("the provider opens the link");
        let link_handle = connector.link();
        let (mut tx, mut rx) = link.split();
        let filling_handle = Arc::clone(&link_handle);
        tokio::task::spawn_blocking(move || {
            for index in 0..CHUNK_QUEUE_CAPACITY {
                let byte = u8::try_from(index).expect("the test capacity fits u8");
                filling_handle
                    .push_chunk(vec![byte])
                    .expect("a chunk within the queue capacity is queued");
            }
        })
        .await
        .expect("the filling task joins");

        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let pushing_handle = Arc::clone(&link_handle);
        let pushing = thread::spawn(move || {
            let result = pushing_handle.push_chunk(vec![0xee]);
            let _ = done_tx.send(result);
        });
        thread::sleep(Duration::from_millis(50));
        assert!(
            done_rx.try_recv().is_err(),
            "a full bounded queue suspends the producer instead of dropping the chunk"
        );

        let first = rx.recv().await.expect("the first queued chunk");
        assert_eq!(&first[..], &[0]);
        done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("the blocked producer completes after capacity is released")
            .expect("the extra chunk is queued, not lost");
        pushing.join().expect("the producer thread joins");

        let mut received = vec![first[0]];
        while received.len() < CHUNK_QUEUE_CAPACITY + 1 {
            let chunk = rx.recv().await.expect("a queued chunk arrives");
            received.push(chunk[0]);
        }
        let mut expected: Vec<u8> = (0..CHUNK_QUEUE_CAPACITY)
            .map(|index| u8::try_from(index).expect("the test capacity fits u8"))
            .collect();
        expected.push(0xee);
        assert_eq!(
            received, expected,
            "all queued chunks and the backpressured chunk arrive in order"
        );

        tx.close().await;
        assert_eq!(
            link_handle.push_chunk(vec![0xef]),
            Err(AndroidRfcommLinkError::Closed)
        );
        assert_eq!(connector.close_calls.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn closing_releases_a_producer_blocked_on_the_full_queue() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    runtime.block_on(async {
        let connector = LinkOnlyConnector::new();
        let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x16]);
        let link = AndroidRfcommTransportProvider::new(connector.clone())
            .connect(&connect_target(&target))
            .await
            .expect("the provider opens the link");
        let link_handle = connector.link();
        let (mut tx, mut rx) = link.split();
        let filling_handle = Arc::clone(&link_handle);
        tokio::task::spawn_blocking(move || {
            for index in 0..CHUNK_QUEUE_CAPACITY {
                let byte = u8::try_from(index).expect("the test capacity fits u8");
                filling_handle
                    .push_chunk(vec![byte])
                    .expect("a chunk within the queue capacity is queued");
            }
        })
        .await
        .expect("the filling task joins");

        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let pushing_handle = Arc::clone(&link_handle);
        let pushing = thread::spawn(move || {
            let _ = done_tx.send(pushing_handle.push_chunk(vec![0xab]));
        });
        thread::sleep(Duration::from_millis(50));
        assert!(done_rx.try_recv().is_err(), "the producer is parked");

        tx.close().await;
        let refused = done_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("closing the link releases the blocked producer");
        assert_eq!(refused, Err(AndroidRfcommLinkError::Closed));
        assert_eq!(rx.recv().await, Err(TransportError::Closed));
        pushing.join().expect("the producer thread joins");
    });
}

#[test]
fn queued_chunks_are_delivered_before_the_reported_end() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    runtime.block_on(async {
        let connector = LinkOnlyConnector::new();
        let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x17]);
        let link = AndroidRfcommTransportProvider::new(connector.clone())
            .connect(&connect_target(&target))
            .await
            .expect("the provider opens the link");
        let link_handle = connector.link();
        let (_tx, mut rx) = link.split();
        let pushing_handle = Arc::clone(&link_handle);
        tokio::task::spawn_blocking(move || {
            pushing_handle
                .push_chunk(vec![0x01, 0x02])
                .expect("the chunk is queued");
        })
        .await
        .expect("the pushing task joins");
        link_handle.read_ended(AndroidRfcommError::EndOfStream);
        assert_eq!(
            rx.recv().await.expect("the queued chunk arrives")[..],
            [0x01, 0x02]
        );
        assert_eq!(rx.recv().await, Err(TransportError::Disconnected));
        assert_eq!(rx.recv().await, Err(TransportError::Disconnected));
    });
}

#[test]
fn dropping_a_link_closes_the_platform_socket() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    runtime.block_on(async {
        let connector = LinkOnlyConnector::new();
        let provider = AndroidRfcommTransportProvider::new(connector.clone());
        let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x18]);
        let link = provider
            .connect(&connect_target(&target))
            .await
            .expect("the provider opens the link");
        assert_eq!(connector.close_calls.load(Ordering::SeqCst), 0);
        // The runner's biased select can drop the `Ok(link)` result when a close
        // was requested in the same poll; the link's Drop must release the socket.
        drop(link);
        assert_eq!(
            connector.close_calls.load(Ordering::SeqCst),
            1,
            "dropping the connected link closes the platform socket"
        );
        assert_eq!(
            connector.link().push_chunk(vec![0x01]),
            Err(AndroidRfcommLinkError::Closed)
        );

        let link = provider
            .connect(&connect_target(&target))
            .await
            .expect("the provider opens a fresh link");
        let (tx, rx) = link.split();
        drop(tx);
        assert_eq!(connector.close_calls.load(Ordering::SeqCst), 2);
        drop(rx);
        assert_eq!(
            connector.close_calls.load(Ordering::SeqCst),
            2,
            "the second half's drop does not close the platform twice"
        );
    });
}

#[test]
fn pushing_from_a_tokio_context_is_a_typed_result_not_a_panic() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    runtime.block_on(async {
        let connector = LinkOnlyConnector::new();
        let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x19]);
        let link = AndroidRfcommTransportProvider::new(connector.clone())
            .connect(&connect_target(&target))
            .await
            .expect("the provider opens the link");
        let link_handle = connector.link();
        let (mut tx, mut rx) = link.split();
        link_handle
            .push_chunk(vec![0x42])
            .expect("the bounded queue accepts a chunk from an async context without panicking");
        assert_eq!(rx.recv().await.expect("the chunk arrives")[..], [0x42]);
        tx.close().await;
        assert_eq!(
            link_handle.push_chunk(vec![0x43]),
            Err(AndroidRfcommLinkError::Closed),
            "a late chunk after close is a typed refusal"
        );
    });
}

#[test]
fn cancelling_an_open_attempt_drops_the_connect_future() {
    let service = ModularSessionService::new();
    let connector = BlockingOpenConnector::new();
    let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x0e]);
    service
        .open_real(target, connector.clone())
        .expect("open returns while the platform connect is pending");
    wait_until("the connector's open call to start", || {
        connector.entered.load(Ordering::SeqCst)
    });

    let started = Instant::now();
    service
        .close_session()
        .expect("the cancelled opening closes cleanly");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the cancelled opening does not wait for a platform timeout"
    );
    assert_eq!(
        connector.cancelled.load(Ordering::SeqCst),
        1,
        "the pending open future was dropped, so UniFFI cancels the Kotlin coroutine"
    );
    assert_eq!(
        connector.close_calls.load(Ordering::SeqCst),
        1,
        "the abandoned attempt's drop guard closes the platform socket"
    );
    assert!(!service.is_open());
    assert!(matches!(
        service.current_view().connection,
        ModularConnection::Closed
    ));
    assert_eq!(
        connector.link().push_chunk(vec![0x09, 0xff]),
        Err(AndroidRfcommLinkError::Closed),
        "a chunk of the abandoned attempt cannot be queued"
    );
    service
        .close_session()
        .expect("closing an already closed service is a no-op");
}

#[test]
fn writes_are_refused_until_a_fresh_state_sync() {
    let service = ModularSessionService::new();
    let gate = ChunkGate::closed();
    let connector = VirtualConnector::a3954().with_gate(Arc::clone(&gate));
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x0f]),
            connector.clone(),
        )
        .expect("open");
    wait_until("the session to send its identity read", || {
        !connector.writes().is_empty()
    });
    assert!(matches!(
        service.current_view().connection,
        ModularConnection::Connecting
    ));
    let writes_before = connector.writes().len();

    let refused = service
        .set_sound_mode(ModularSoundModeSetting {
            mode: ModularSoundMode::Normal,
            position: 6,
        })
        .expect("an admission rejection is a typed value");
    assert_eq!(
        refused,
        ModularWriteResult::Rejected {
            reason: ModularRejection::NotReady,
        },
        "the Rust session refuses a write before the fresh state sync"
    );
    assert_eq!(
        connector.writes().len(),
        writes_before,
        "the refused write sent no frame through the transport"
    );

    gate.open();
    let snapshot = wait_for_ready(&service);
    let target_mode = snapshot
        .mode_options
        .iter()
        .copied()
        .find(|option| Some(option.mode) != snapshot.mode)
        .expect("the A3954 reports a writable alternative mode");
    let applied = service
        .set_sound_mode(ModularSoundModeSetting {
            mode: target_mode.mode,
            position: target_mode.position,
        })
        .expect("the fresh session accepts the write");
    assert!(
        matches!(applied, ModularWriteResult::Applied { .. }),
        "the write is confirmed after the fresh sync: {applied:?}"
    );
    assert!(connector.writes().len() > writes_before);
    service.close_session().expect("close");
}

#[test]
fn dropping_the_service_closes_the_socket() {
    let service = ModularSessionService::new();
    let connector = VirtualConnector::a3954();
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x10]),
            connector.clone(),
        )
        .expect("open");
    wait_for_ready(&service);
    drop(service);
    wait_until("the dropped service to close its platform socket", || {
        connector.close_calls() >= 1
    });
    wait_until("the read pump to finish", || connector.pump_finished());
}

#[test]
fn mismatched_opened_service_metadata_is_refused() {
    let service = ModularSessionService::new();
    let connector = ScriptedA3954Connector::new();
    let target = a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x11]);
    connector.set_opened_override(ModularRfcommService {
        mac_address: target.mac_address,
        service_uuid: serializable_uuid("0cf12d31-fac3-4553-bd80-d6832e707777"),
    });
    service
        .open_real(target, connector.clone())
        .expect("open returns before the provider validates the opened metadata");
    assert_eq!(
        wait_for_failure(&service),
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Connect,
            failure: ModularTransportFailure::Io,
        },
        "the connection is refused when the platform opened another service than the target"
    );
    assert_eq!(connector.close_calls(), 1);
    assert!(
        connector.writes().is_empty(),
        "no session frame was sent over a link for another service"
    );
}

#[test]
fn missing_service_uuid_is_refused_before_opening() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime starts");
    runtime.block_on(async {
        let connector = LinkOnlyConnector::new();
        let provider = AndroidRfcommTransportProvider::new(connector.clone());
        let result = provider
            .connect(&ConnectTarget::from_mac(RedactedMac::from_octets([
                0x10, 0x20, 0x30, 0x40, 0x50, 0x12,
            ])))
            .await;
        assert!(result.is_err(), "a real target needs the service metadata");
        assert_eq!(connector.close_calls.load(Ordering::SeqCst), 0);
        assert!(
            connector
                .link
                .lock()
                .expect("the link slot is never poisoned")
                .is_none(),
            "the connector was never asked to open a socket"
        );
    });
}

#[test]
fn a_real_service_exposes_a_typed_open_error_without_switching_modes() {
    let service = ModularSessionService::new();
    let connector = RefusingConnector::new(AndroidRfcommError::AdapterUnavailable);
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x13]),
            connector,
        )
        .expect("open");
    assert_eq!(
        wait_for_failure(&service),
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Connect,
            failure: ModularTransportFailure::Unavailable,
        }
    );
    assert_eq!(
        service.close_session(),
        Err(ModularServiceError::CloseFailed {
            failure: ModularSessionFailure::Transport {
                stage: ModularIoStage::Connect,
                failure: ModularTransportFailure::Unavailable,
            },
        })
    );
}

#[test]
fn write_failing_connector_maps_to_the_send_stage() {
    let service = ModularSessionService::new();
    let connector = WriteFailingConnector::new(AndroidRfcommError::Io);
    service
        .open_real(
            a3954_target([0x10, 0x20, 0x30, 0x40, 0x50, 0x14]),
            connector,
        )
        .expect("open");
    assert_eq!(
        wait_for_failure(&service),
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Send,
            failure: ModularTransportFailure::Io,
        }
    );
    let _ = service.close_session();
}
