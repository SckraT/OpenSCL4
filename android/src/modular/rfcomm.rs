//! Android RFCOMM transport for the modular session bridge.
//!
//! Kotlin owns the platform `BluetoothSocket`; this module owns the bounded
//! inbound chunk queue, the typed failures and the `TransportProvider` that
//! splits one opened socket into independent `LinkTx` and `LinkRx` halves.
//! The session's shared streaming decoder receives the raw chunks; no packet
//! parser lives on the Kotlin side.
//!
//! The platform read loop pushes each read chunk with
//! [`AndroidRfcommLink::push_chunk`]. The queue is bounded: when the session
//! falls behind, the platform call waits until a chunk is consumed (natural
//! backpressure) instead of dropping bytes. A chunk refused because the link
//! closed is reported with a typed error, never silently discarded. The read
//! loop reports EOF or a socket failure with [`AndroidRfcommLink::read_ended`];
//! chunks already queued are delivered first and the session then observes the
//! mapped transport error.

#![forbid(unsafe_code)]

use std::{
    collections::VecDeque,
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use tokio::sync::Notify;

use crate::serializable;

/// Maximum number of inbound read chunks buffered for one link.
///
/// The Kotlin connector reads at most one kilobyte per chunk, so the queue
/// bounds the buffered bytes to a few dozen kilobytes.
pub(super) const CHUNK_QUEUE_CAPACITY: usize = 32;

/// The paired device and the RFCOMM service UUID selected for it.
///
/// Two devices of one model have different `mac_address` values and therefore
/// different targets. The service UUID carries the connection metadata the
/// session needs to select the public code of the D1202 family. The caller
/// (#422) picks it from `BluetoothDevice.uuids` (the Soundcore vendor RFCOMM
/// service when present, otherwise the serial-port profile, as the legacy and
/// Windows paths do) and Kotlin passes exactly this UUID to
/// `createRfcommSocketToServiceRecord`; it is the service the platform is asked
/// to open.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModularRfcommTarget {
    /// Bluetooth address of the selected paired device. Never formatted into
    /// logs, errors or snapshots.
    pub mac_address: serializable::MacAddr6,
    /// UUID of the RFCOMM service selected for the device.
    pub service_uuid: serializable::Uuid,
    /// Whether the discovered connection metadata contradicted the D1202 family selection.
    ///
    /// `service_uuid` is still the real discovered service used to open the socket, but a
    /// contradictory D1202/D1202C pair carries no public-code hint for the session. The provider
    /// opens and validates the real socket service while `connect_target` leaves the session's
    /// model hint empty, so the shared Rust identity rule keeps it `ReadOnly(AmbiguousModel)`.
    pub ambiguous_model: bool,
}

impl fmt::Debug for ModularRfcommTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModularRfcommTarget")
            .field("mac_address", &"<redacted-mac>")
            .field("service_uuid", &self.service_uuid.0)
            .field("ambiguous_model", &self.ambiguous_model)
            .finish()
    }
}

/// Metadata reported by the platform after the socket connected.
///
/// `mac_address` is the address of the connected socket's remote device. The
/// Android `BluetoothSocket` API does not expose the UUID it opened, so
/// `service_uuid` is the UUID the connector selected and passed to
/// `createRfcommSocketToServiceRecord`; it is not an independently observed
/// value from Android. The provider compares this record with the requested
/// target before handing the link to the session: the comparison catches a
/// connector that reports or opens another target, but it does not turn the
/// selected service UUID into an independent observation.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModularRfcommService {
    /// Bluetooth address of the connected device.
    pub mac_address: serializable::MacAddr6,
    /// UUID of the RFCOMM service that was opened.
    pub service_uuid: serializable::Uuid,
}

impl fmt::Debug for ModularRfcommService {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModularRfcommService")
            .field("mac_address", &"<redacted-mac>")
            .field("service_uuid", &self.service_uuid.0)
            .finish()
    }
}

impl ModularRfcommTarget {
    pub(super) fn connect_target(&self) -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets(self.mac_address.0.into_array()),
            service: (!self.ambiguous_model).then(|| self.service_uuid.0.into_bytes()),
        }
    }
}

/// Typed failure of the Android RFCOMM socket on the Kotlin side.
///
/// The variants carry no device address, device name or raw message; Kotlin
/// maps its platform exceptions onto them and Rust maps them onto the shared
/// [`TransportError`] taxonomy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum AndroidRfcommError {
    /// Bluetooth access was denied or its permission was revoked.
    #[error("bluetooth permission denied")]
    PermissionDenied,
    /// The Bluetooth adapter is off or unavailable.
    #[error("bluetooth adapter unavailable")]
    AdapterUnavailable,
    /// The selected paired device is not present.
    #[error("paired device not found")]
    DeviceNotFound,
    /// The selected RFCOMM service is not available on the device.
    #[error("rfcomm service unavailable")]
    ServiceUnavailable,
    /// Another connection holds the RFCOMM service.
    #[error("bluetooth connection busy")]
    Busy,
    /// The socket did not connect in time.
    #[error("rfcomm connection timed out")]
    TimedOut,
    /// The link was closed before the operation could finish.
    #[error("rfcomm link closed")]
    Closed,
    /// The remote side ended the stream.
    #[error("rfcomm stream ended")]
    EndOfStream,
    /// The socket I/O failed.
    #[error("rfcomm io failed")]
    Io,
}

impl AndroidRfcommError {
    /// Maps the platform failure onto the shared transport taxonomy.
    const fn into_transport_error(self) -> TransportError {
        match self {
            Self::PermissionDenied => TransportError::AccessDenied,
            Self::AdapterUnavailable | Self::ServiceUnavailable | Self::TimedOut => {
                TransportError::Unavailable
            }
            Self::DeviceNotFound => TransportError::DeviceNotFound,
            Self::Busy => TransportError::Busy,
            Self::Closed => TransportError::Closed,
            Self::EndOfStream => TransportError::Disconnected,
            Self::Io => TransportError::Io,
        }
    }
}

impl From<uniffi::UnexpectedUniFFICallbackError> for AndroidRfcommError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Io
    }
}

/// Why the platform could not hand a chunk to the Rust link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum AndroidRfcommLinkError {
    /// The link is closed or its read loop already ended. The chunk was not
    /// queued; Kotlin must stop its read loop.
    #[error("rfcomm link is closed")]
    Closed,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

struct QueueState {
    chunks: VecDeque<Bytes>,
    /// Terminal read failure reported by the platform (EOF, revoked
    /// permission, socket I/O). Chunks already queued are drained first.
    ended: Option<TransportError>,
    closed: bool,
}

/// The bounded chunk queue and its synchronization.
///
/// `push_chunk` and `recv` decide under the same state lock that `close` and
/// `read_ended` take. A producer that already saw an open link therefore
/// cannot enqueue a chunk after the link closed: it waits on `space` without
/// holding the lock, and close/EOF wake it to observe the closed state. The
/// blocking wait uses a condition variable rather than a runtime-bound channel
/// API, so a call from a Tokio context blocks or returns a typed error but
/// never panics.
struct LinkShared {
    state: Mutex<QueueState>,
    /// Wakes a producer waiting for room when a chunk is consumed, the read
    /// loop ends or the link closes.
    space: std::sync::Condvar,
    /// Wakes the single async receiver when a chunk arrives, the read loop ends
    /// or the link closes.
    wake: Notify,
}

impl LinkShared {
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueState {
                chunks: VecDeque::with_capacity(CHUNK_QUEUE_CAPACITY),
                ended: None,
                closed: false,
            }),
            space: std::sync::Condvar::new(),
            wake: Notify::new(),
        }
    }

    fn is_closed(&self) -> bool {
        lock(&self.state).closed
    }

    /// Marks the link closed. Returns true only for the first caller so the
    /// platform close is issued once even if close is requested repeatedly.
    fn mark_closed(&self) -> bool {
        let mut state = lock(&self.state);
        if state.closed {
            return false;
        }
        state.closed = true;
        drop(state);
        // A full queue may have parked the platform read loop; it must observe
        // the closed state and stop instead of waiting for room forever.
        self.space.notify_all();
        self.wake.notify_waiters();
        true
    }

    fn push_chunk(&self, chunk: Vec<u8>) -> Result<(), AndroidRfcommLinkError> {
        let mut state = lock(&self.state);
        loop {
            // The state is re-checked after every wait under the same lock that
            // close/EOF take, so an already closed link never accepts a chunk.
            if state.closed || state.ended.is_some() {
                return Err(AndroidRfcommLinkError::Closed);
            }
            if state.chunks.len() < CHUNK_QUEUE_CAPACITY {
                state.chunks.push_back(Bytes::from(chunk));
                drop(state);
                self.wake.notify_one();
                return Ok(());
            }
            // A bounded queue applies backpressure: the platform read loop
            // waits for the session to consume a chunk. No chunk is dropped.
            state = self
                .space
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn read_ended(&self, error: AndroidRfcommError) {
        let mut state = lock(&self.state);
        if state.closed || state.ended.is_some() {
            return;
        }
        state.ended = Some(error.into_transport_error());
        drop(state);
        // Producers parked on a full queue and the async receiver both observe
        // the ended state; queued chunks stay available for the receiver.
        self.space.notify_all();
        self.wake.notify_waiters();
    }

    async fn recv(&self) -> Result<Bytes, TransportError> {
        loop {
            // Register the wake-up before checking the queue so a concurrent
            // push/end/close cannot be missed between the check and the await.
            let notified = self.wake.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            {
                let mut state = lock(&self.state);
                if state.closed {
                    return Err(TransportError::Closed);
                }
                if let Some(chunk) = state.chunks.pop_front() {
                    drop(state);
                    self.space.notify_one();
                    return Ok(chunk);
                }
                if let Some(error) = state.ended {
                    // Chunks queued before EOF/failure were drained above.
                    return Err(error);
                }
            }
            notified.await;
        }
    }
}

/// The Rust half of one Android RFCOMM link.
///
/// Kotlin's read loop pushes the chunks its socket returned into this object.
/// The bounded queue and the closing signal live here; the session receives
/// the chunks through [`LinkRx`] and its shared streaming decoder.
#[derive(uniffi::Object)]
pub struct AndroidRfcommLink {
    shared: Arc<LinkShared>,
}

#[uniffi::export]
impl AndroidRfcommLink {
    /// Queues one chunk read from the socket for the session decoder.
    ///
    /// The queue is bounded. When it is full this call waits until the session
    /// consumes a chunk (backpressure), so data is never dropped silently. It
    /// returns [`AndroidRfcommLinkError::Closed`] when the link is closed or
    /// its read loop already ended; Kotlin then stops reading.
    ///
    /// The call is made by the platform's read loop on an I/O thread, never on
    /// the main thread and never from the write path.
    pub fn push_chunk(&self, chunk: Vec<u8>) -> Result<(), AndroidRfcommLinkError> {
        self.shared.push_chunk(chunk)
    }

    /// Reports the end of the platform read loop.
    ///
    /// `EndOfStream` is a clean EOF; the other errors classify a socket
    /// failure or a permission revocation. Chunks queued before the end are
    /// still delivered to the session, after which it observes the mapped
    /// transport error. The call is ignored after the link was closed.
    pub fn read_ended(&self, error: AndroidRfcommError) {
        self.shared.read_ended(error);
    }
}

/// The platform side of an Android RFCOMM connection.
///
/// Kotlin implements this over `BluetoothSocket`: [`Self::open`] connects on a
/// worker thread, starts the read loop feeding the supplied
/// [`AndroidRfcommLink`] and returns the metadata the platform reports for the
/// connected socket. Dropping the future of [`Self::open`] cancels the Kotlin
/// coroutine, which closes a socket that is still connecting; if the connector
/// already completed, the Rust provider's drop guard calls
/// [`Self::close_socket`]. [`Self::write`] runs on a worker thread
/// independently of the read loop; [`Self::close_socket`] is synchronous,
/// idempotent and releases the socket and the read loop.
#[uniffi::export(with_foreign)]
#[async_trait]
pub trait AndroidRfcommConnector: Send + Sync {
    /// Opens the socket for `target` and starts the read loop feeding `link`.
    async fn open(
        &self,
        target: ModularRfcommTarget,
        link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError>;

    /// Writes one encoded request chunk to the connected socket.
    async fn write(&self, data: Vec<u8>) -> Result<(), AndroidRfcommError>;

    /// Closes the socket and stops the read loop. Idempotent.
    ///
    /// Synchronous so the Rust drop guards can release the socket from `Drop`
    /// without a runtime, as the legacy Android RFCOMM writer does. Named
    /// `close_socket` rather than `close` because UniFFI generates an
    /// `AutoCloseable` wrapper for a foreign trait.
    fn close_socket(&self);
}

/// The real Android RFCOMM [`TransportProvider`] over a Kotlin connector.
pub struct AndroidRfcommTransportProvider {
    connector: Arc<dyn AndroidRfcommConnector>,
    /// The real discovered service UUID when an ambiguous target suppresses the model hint.
    ///
    /// `None` uses the target's own service UUID for both the platform socket and the session
    /// hint. `Some` is used only by a contradictory D1202-family target: the connector still
    /// opens and validates this real service, while the session receives no hint.
    pinned_service: Option<[u8; 16]>,
}

impl AndroidRfcommTransportProvider {
    /// Builds a provider over one platform connector.
    pub fn new(connector: Arc<dyn AndroidRfcommConnector>) -> Self {
        Self {
            connector,
            pinned_service: None,
        }
    }

    /// Builds a provider that opens a pinned service while the session carries no model hint.
    pub fn with_pinned_service(
        connector: Arc<dyn AndroidRfcommConnector>,
        service: [u8; 16],
    ) -> Self {
        Self {
            connector,
            pinned_service: Some(service),
        }
    }
}

/// Marks the link closed and releases the platform socket if the attempt is
/// abandoned before it returns (cancelled open, dropped result or dropped link).
struct ConnectGuard {
    shared: Arc<LinkShared>,
    connector: Arc<dyn AndroidRfcommConnector>,
    armed: bool,
}

impl Drop for ConnectGuard {
    fn drop(&mut self) {
        if self.armed && self.shared.mark_closed() {
            self.connector.close_socket();
        }
    }
}

/// Closes the link and releases the platform socket when a link half is
/// dropped without an explicit close (for example the runner drops the
/// `Ok(link)` result because a concurrent close won its biased select).
fn close_on_drop(shared: &LinkShared, connector: &dyn AndroidRfcommConnector) {
    if shared.mark_closed() {
        connector.close_socket();
    }
}

#[async_trait]
impl TransportProvider for AndroidRfcommTransportProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let Some(service) = self.pinned_service.or(target.service) else {
            // A real Android target always carries the UUID of the service it
            // opens; without it the session cannot use the connection metadata.
            return Err(TransportError::Unavailable);
        };
        let request = ModularRfcommTarget {
            mac_address: serializable::MacAddr6(macaddr::MacAddr6::from(target.mac.octets())),
            service_uuid: serializable::Uuid(uuid::Uuid::from_bytes(service)),
            ambiguous_model: false,
        };
        let shared = Arc::new(LinkShared::new());
        let link = Arc::new(AndroidRfcommLink {
            shared: Arc::clone(&shared),
        });
        let mut guard = ConnectGuard {
            shared: Arc::clone(&shared),
            connector: Arc::clone(&self.connector),
            armed: true,
        };
        let opened = self
            .connector
            .open(request.clone(), link)
            .await
            .map_err(|error| error.into_transport_error())?;
        if opened.mac_address != request.mac_address || opened.service_uuid != request.service_uuid
        {
            // The metadata the platform reported is not the target the session
            // was started for. The model hint must not describe another
            // service, so the connection is refused and the platform closed by
            // the guard's drop.
            return Err(TransportError::Io);
        }
        guard.armed = false;
        Ok(Box::new(AndroidRfcommTransportLink {
            // A pinned socket resolves the transport only. Contradictory discovery
            // must still leave a shared D1202 family response ambiguous.
            service_uuid: self
                .pinned_service
                .is_none()
                .then(|| opened.service_uuid.0.into_bytes()),
            parts: Some(AndroidRfcommLinkParts {
                shared,
                connector: Arc::clone(&self.connector),
            }),
        }))
    }
}

struct AndroidRfcommTransportLink {
    service_uuid: Option<[u8; 16]>,
    /// Taken by `split`; a link that is dropped before or after a split is
    /// still closed by the halves or by this type's `Drop`.
    parts: Option<AndroidRfcommLinkParts>,
}

struct AndroidRfcommLinkParts {
    shared: Arc<LinkShared>,
    connector: Arc<dyn AndroidRfcommConnector>,
}

impl Drop for AndroidRfcommTransportLink {
    fn drop(&mut self) {
        if let Some(parts) = &self.parts {
            close_on_drop(&parts.shared, parts.connector.as_ref());
        }
    }
}

impl TransportLink for AndroidRfcommTransportLink {
    fn service_uuid(&self) -> Option<[u8; 16]> {
        self.service_uuid
    }

    fn split(mut self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let parts = self
            .parts
            .take()
            .expect("a transport link is split exactly once");
        let AndroidRfcommLinkParts { shared, connector } = parts;
        let rx_connector = Arc::clone(&connector);
        (
            Box::new(AndroidRfcommTx {
                shared: Arc::clone(&shared),
                connector,
            }),
            Box::new(AndroidRfcommRx {
                shared,
                connector: rx_connector,
            }),
        )
    }
}

struct AndroidRfcommTx {
    shared: Arc<LinkShared>,
    connector: Arc<dyn AndroidRfcommConnector>,
}

#[async_trait]
impl LinkTx for AndroidRfcommTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        if self.shared.is_closed() {
            return Err(TransportError::Closed);
        }
        self.connector
            .write(data.to_vec())
            .await
            .map_err(AndroidRfcommError::into_transport_error)
    }

    async fn close(&mut self) {
        if self.shared.mark_closed() {
            // The link is already closed for the session, so a pending `recv`
            // is released and a late chunk is refused while the platform
            // close runs.
            self.connector.close_socket();
        }
    }
}

impl Drop for AndroidRfcommTx {
    fn drop(&mut self) {
        close_on_drop(&self.shared, self.connector.as_ref());
    }
}

struct AndroidRfcommRx {
    shared: Arc<LinkShared>,
    connector: Arc<dyn AndroidRfcommConnector>,
}

#[async_trait]
impl LinkRx for AndroidRfcommRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.shared.recv().await
    }
}

impl Drop for AndroidRfcommRx {
    fn drop(&mut self) {
        close_on_drop(&self.shared, self.connector.as_ref());
    }
}
