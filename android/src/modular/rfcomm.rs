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
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use tokio::sync::{mpsc, watch};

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
/// session needs to select the public code of the D1202 family; it is the UUID
/// the platform actually opens, not a placeholder.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModularRfcommTarget {
    /// Bluetooth address of the selected paired device. Never formatted into
    /// logs, errors or snapshots.
    pub mac_address: serializable::MacAddr6,
    /// UUID of the RFCOMM service selected for the device.
    pub service_uuid: serializable::Uuid,
}

impl fmt::Debug for ModularRfcommTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModularRfcommTarget")
            .field("mac_address", &"<redacted-mac>")
            .field("service_uuid", &self.service_uuid.0)
            .finish()
    }
}

/// Metadata of the service the platform actually opened.
///
/// The connector returns this after the socket connected. The provider checks
/// it against the requested target before handing the link to the session, so
/// the model hint can only come from the connection that was really opened.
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
            service: Some(self.service_uuid.0.into_bytes()),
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

struct LinkState {
    /// Sender side of the bounded chunk queue while the platform may still
    /// push chunks. Taken when the read loop ends or the link closes.
    sender: Option<mpsc::Sender<Bytes>>,
    /// Terminal read failure reported by the platform (EOF, revoked
    /// permission, socket I/O). Chunks already queued are drained first.
    ended: Option<TransportError>,
    closed: bool,
}

struct LinkShared {
    state: Mutex<LinkState>,
    /// Flips to `true` exactly once when the session closes the link; a pending
    /// `recv` selects on it and is released immediately.
    closing: watch::Sender<bool>,
}

impl LinkShared {
    fn new(sender: mpsc::Sender<Bytes>) -> Self {
        let (closing, _) = watch::channel(false);
        Self {
            state: Mutex::new(LinkState {
                sender: Some(sender),
                ended: None,
                closed: false,
            }),
            closing,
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
        state.sender = None;
        let _ = self.closing.send_replace(true);
        true
    }

    fn push_chunk(&self, chunk: Vec<u8>) -> Result<(), AndroidRfcommLinkError> {
        let sender = {
            let state = lock(&self.state);
            if state.closed || state.ended.is_some() {
                return Err(AndroidRfcommLinkError::Closed);
            }
            state.sender.clone()
        };
        let sender = sender.ok_or(AndroidRfcommLinkError::Closed)?;
        // `blocking_send` waits while the bounded queue is full: the platform
        // read loop pauses until the session drains a chunk. When the link
        // closes, the receiver is closed or dropped and the chunk is refused
        // with a typed error instead of being silently lost.
        sender
            .blocking_send(Bytes::from(chunk))
            .map_err(|_| AndroidRfcommLinkError::Closed)
    }

    fn read_ended(&self, error: AndroidRfcommError) {
        let mut state = lock(&self.state);
        if state.closed || state.ended.is_some() {
            return;
        }
        state.ended = Some(error.into_transport_error());
        // Keep the receiver open for the queued chunks; dropping the last
        // sender lets the reader drain them and then observe `ended`.
        state.sender = None;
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
/// [`AndroidRfcommLink`] and returns the metadata of the service that was
/// actually opened. Dropping the future of [`Self::open`] cancels the Kotlin
/// coroutine, which closes a socket that is still connecting. [`Self::write`]
/// runs on a worker thread independently of the read loop; [`Self::close`] is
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
    /// Named close_socket rather than close because UniFFI generates an
    /// AutoCloseable wrapper for a foreign trait and its non-suspending
    /// close() would conflict with this suspending call.
    async fn close_socket(&self) -> Result<(), AndroidRfcommError>;
}

/// The real Android RFCOMM [`TransportProvider`] over a Kotlin connector.
pub struct AndroidRfcommTransportProvider {
    connector: Arc<dyn AndroidRfcommConnector>,
}

impl AndroidRfcommTransportProvider {
    /// Builds a provider over one platform connector.
    pub fn new(connector: Arc<dyn AndroidRfcommConnector>) -> Self {
        Self { connector }
    }
}

/// Marks the link closed if the attempt is abandoned before it returns.
struct ConnectGuard {
    shared: Arc<LinkShared>,
    armed: bool,
}

impl Drop for ConnectGuard {
    fn drop(&mut self) {
        if self.armed {
            self.shared.mark_closed();
        }
    }
}

#[async_trait]
impl TransportProvider for AndroidRfcommTransportProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let Some(service) = target.service else {
            // A real Android target always carries the UUID of the service it
            // opens; without it the session cannot use the connection metadata.
            return Err(TransportError::Unavailable);
        };
        let request = ModularRfcommTarget {
            mac_address: serializable::MacAddr6(macaddr::MacAddr6::from(target.mac.octets())),
            service_uuid: serializable::Uuid(uuid::Uuid::from_bytes(service)),
        };
        let (sender, chunks) = mpsc::channel(CHUNK_QUEUE_CAPACITY);
        let shared = Arc::new(LinkShared::new(sender));
        let link = Arc::new(AndroidRfcommLink {
            shared: Arc::clone(&shared),
        });
        let mut guard = ConnectGuard {
            shared: Arc::clone(&shared),
            armed: true,
        };
        let opened = self
            .connector
            .open(request.clone(), link)
            .await
            .map_err(|error| error.into_transport_error())?;
        if opened.mac_address != request.mac_address || opened.service_uuid != request.service_uuid
        {
            // The socket the platform opened is not the target the session
            // was started for. The model hint must not describe another
            // service, so the connection is refused and the platform closed.
            guard.armed = false;
            shared.mark_closed();
            let _ = self.connector.close_socket().await;
            return Err(TransportError::Io);
        }
        guard.armed = false;
        Ok(Box::new(AndroidRfcommTransportLink {
            shared,
            connector: Arc::clone(&self.connector),
            chunks,
        }))
    }
}

struct AndroidRfcommTransportLink {
    shared: Arc<LinkShared>,
    connector: Arc<dyn AndroidRfcommConnector>,
    chunks: mpsc::Receiver<Bytes>,
}

impl TransportLink for AndroidRfcommTransportLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let Self {
            shared,
            connector,
            chunks,
        } = *self;
        let closing = shared.closing.subscribe();
        (
            Box::new(AndroidRfcommTx {
                shared: Arc::clone(&shared),
                connector,
            }),
            Box::new(AndroidRfcommRx {
                shared,
                chunks,
                closing,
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
            // is released and a late chunk is refused even while the platform
            // close is still running.
            let _ = self.connector.close_socket().await;
        }
    }
}

struct AndroidRfcommRx {
    shared: Arc<LinkShared>,
    chunks: mpsc::Receiver<Bytes>,
    closing: watch::Receiver<bool>,
}

#[async_trait]
impl LinkRx for AndroidRfcommRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        if self.shared.is_closed() {
            self.chunks.close();
            return Err(TransportError::Closed);
        }
        tokio::select! {
            biased;
            changed = self.closing.changed() => {
                // The watch sender lives in the shared link; a changed
                // value or a closed watch means the session closed it.
                let _ = changed;
                self.chunks.close();
                Err(TransportError::Closed)
            }
            chunk = self.chunks.recv() => {
                match chunk {
                    Some(chunk) => Ok(chunk),
                    None => {
                        let state = lock(&self.shared.state);
                        if state.closed {
                            Err(TransportError::Closed)
                        } else {
                            // Chunks queued before EOF/failure were drained
                            // above; now report the terminal platform error.
                            Err(state.ended.unwrap_or(TransportError::Closed))
                        }
                    }
                }
            }
        }
    }
}
