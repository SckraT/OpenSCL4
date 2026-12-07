//! The pilot's serialized session lifecycle.
//!
//! One background worker owns the open session. Every request goes through it: opening a device (including a
//! device switch and a repeated connect) first closes the previous session and waits until its transport has
//! been released, and only then starts the next one. Leaving the pilot closes the session the same way and
//! waits for the worker to confirm it. No two opens overlap and no socket, receiver subscription or session
//! task outlives the session it belongs to.
//!
//! The platform transport resolves the saved device before the session exists, so that wait is bounded by
//! [`OPEN_ATTEMPT_TIMEOUT`] and stays cancellable: a newer open replaces a hung discovery and the final close
//! abandons it, so neither a retry nor leaving the pilot waits for a platform that never answers.
//!
//! The worker publishes each session's snapshot and its typed end to the window through [`Dispatch`]. Every
//! event carries the open attempt it belongs to, so events from a session that was already closed cannot
//! overwrite a newer one.
//!
//! The opener is a seam: the window always talks to this worker, while tests substitute a virtual provider
//! with injected disconnects instead of the platform transport.

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use openscl4_session::{
    ModelDriver, ReconnectPolicy, SessionError, SessionHandle, SessionRunner, UnidentifiedReason,
};
use openscl4_transport::{ConnectTarget, RedactedMac, TransportError};
use openscl4_transport_mock::VirtualSoundcoreDevice;
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

use super::devices::{DeviceEntry, DeviceSource};
use super::{Dispatch, Event};

/// How long a transport open may take before the worker gives up on it.
///
/// Windows and BlueZ resolve the saved device and its Soundcore service inside [`SessionOpener::open`],
/// before a [`SessionRunner`] with the session's own deadlines exists. A hung discovery would otherwise
/// block every later request and the final close, so the attempt has a deadline of its own.
pub(super) const OPEN_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(15);

/// How long a session may take to close before the worker gives up on it and moves on.
const SESSION_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

/// How long the window waits for the worker to confirm the final close when the pilot is left.
const WORKER_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(6);

/// The typed result of opening a transport for a selected device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OpenError {
    /// This build has no modular transport for the selected saved device.
    #[expect(
        dead_code,
        reason = "only the non-Windows/non-Linux fallback constructs it; the desktop ships Windows and Linux"
    )]
    PlatformUnsupported,
    /// The platform transport could not resolve or open the selected saved device.
    Transport(TransportError),
    /// The session ended before it could confirm the selected profile.
    Session(SessionError),
    /// The session identified a different model at the selected address.
    ProfileMismatch {
        expected: ModelDriver,
        actual: ModelDriver,
    },
    /// The session could not confirm a usable state for the selected profile.
    ProfileUnconfirmed(UnidentifiedReason),
    /// The transport discovery or the session start exceeded [`OPEN_ATTEMPT_TIMEOUT`].
    Timeout,
}

/// Opens the transport described by an entry and starts its modular session.
///
/// The returned future resolves once the session exists, not once the device is confirmed: failures after
/// this point are the session's typed connection states.
pub(super) trait SessionOpener: Send + Sync + 'static {
    fn open(&self, entry: &DeviceEntry) -> OpenFuture;
}

/// The future [`SessionOpener::open`] returns. Boxed so the trait stays usable with the worker's `dyn`.
pub(super) type OpenFuture = Pin<Box<dyn Future<Output = Result<SessionHandle, OpenError>> + Send>>;

/// The production opener: the virtual responder, or the saved device through the platform's RFCOMM transport.
pub(super) struct PlatformOpener;

impl SessionOpener for PlatformOpener {
    fn open(&self, entry: &DeviceEntry) -> OpenFuture {
        let entry = entry.clone();
        Box::pin(async move { open_platform(&entry).await })
    }
}

/// The debug-only test opener: every entry, virtual or saved, answers as the virtual Liberty 4 Pro.
///
/// The UI Automation scenario selects a saved record through the window's existing catalog and must open it without
/// Bluetooth; this opener is that substitution. A release build never selects it, so a real saved record still goes
/// through the platform transport.
pub(super) struct VirtualOpener;

impl SessionOpener for VirtualOpener {
    fn open(&self, _entry: &DeviceEntry) -> OpenFuture {
        Box::pin(async { Ok(start_virtual()) })
    }
}

/// Lets the window pass a shared opener to the worker as a trait object.
impl<T: SessionOpener + ?Sized> SessionOpener for std::sync::Arc<T> {
    fn open(&self, entry: &DeviceEntry) -> OpenFuture {
        (**self).open(entry)
    }
}

async fn open_platform(entry: &DeviceEntry) -> Result<SessionHandle, OpenError> {
    match entry.source {
        DeviceSource::Virtual => Ok(start_virtual()),
        DeviceSource::Saved(mac) => open_saved(mac).await,
    }
}

/// The virtual Liberty 4 Pro: no transport and no Bluetooth. The session reads its identity from the state
/// response, so the target carries only the placeholder address.
pub(super) fn start_virtual() -> SessionHandle {
    SessionRunner::start_with_policy(
        VirtualSoundcoreDevice,
        virtual_target(),
        ReconnectPolicy::Internal,
    )
}

/// The virtual target. Its identity comes from the state response; the session publishes no device id.
fn virtual_target() -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: None,
    }
}

/// Opens a saved device through the Windows RFCOMM transport.
///
/// The saved record is only the selection: the discovered Soundcore service UUID, when there is one, selects
/// the public code inside the session, exactly as `cli/src/session.rs` does. The transport re-resolves the
/// device on every connect, so a recovered session opens a new socket for the same selection.
#[cfg(windows)]
async fn open_saved(mac: RedactedMac) -> Result<SessionHandle, OpenError> {
    use openscl4_transport_windows::{WindowsRfcommTransport, connected_target_by_address};

    let target = connected_target_by_address(mac)
        .await
        .map_err(OpenError::Transport)?;
    Ok(SessionRunner::start_with_policy(
        WindowsRfcommTransport,
        target,
        ReconnectPolicy::Internal,
    ))
}

/// Opens a saved device through the Linux BlueZ transport.
///
/// BlueZ resolves the paired, connected device by its saved address on any adapter and reports the Soundcore
/// service UUID for the session hint, mirroring the Windows path and `cli/src/session.rs`.
#[cfg(target_os = "linux")]
async fn open_saved(mac: RedactedMac) -> Result<SessionHandle, OpenError> {
    use openscl4_transport_bluez::BluezRfcommTransport;

    let (provider, target) = BluezRfcommTransport::for_connected_address(mac)
        .await
        .map_err(OpenError::Transport)?;
    Ok(SessionRunner::start_with_policy(
        provider,
        target,
        ReconnectPolicy::Internal,
    ))
}

#[cfg(not(any(windows, target_os = "linux")))]
async fn open_saved(_mac: RedactedMac) -> Result<SessionHandle, OpenError> {
    Err(OpenError::PlatformUnsupported)
}

/// One request handled by the worker, in the order the window sent them.
enum Request {
    /// Close the open session, then open the selected entry.
    Open { epoch: u64, entry: DeviceEntry },
    /// Close the open session and confirm when the transport is released.
    Shutdown(oneshot::Sender<()>),
}

/// The window's handle on the worker. Dropping it does not cancel a close in progress; [`Self::shutdown`]
/// does the final wait.
pub(super) struct Lifecycle {
    requests: mpsc::UnboundedSender<Request>,
    task: JoinHandle<()>,
}

impl Lifecycle {
    pub(super) fn spawn(
        runtime: &tokio::runtime::Handle,
        opener: impl SessionOpener,
        dispatch: Dispatch,
        open_timeout: Duration,
    ) -> Self {
        let (requests, receiver) = mpsc::unbounded_channel();
        let task = runtime.spawn(run(receiver, Arc::new(opener), dispatch, open_timeout));
        Self { requests, task }
    }

    /// Queues an open. The worker processes the queue in order, so a repeated connect or a device switch
    /// waits for everything before it.
    pub(super) fn open(&self, epoch: u64, entry: DeviceEntry) {
        if self.requests.send(Request::Open { epoch, entry }).is_err() {
            tracing::debug!("the pilot session worker is gone");
        }
    }

    /// Closes the open session and waits for the worker to confirm the transport was released. Called once,
    /// when the pilot window is gone.
    pub(super) fn shutdown(self, runtime: &tokio::runtime::Runtime) {
        let (done, finished) = oneshot::channel();
        if self.requests.send(Request::Shutdown(done)).is_err() {
            self.task.abort();
            return;
        }
        let closed = runtime
            .block_on(async { tokio::time::timeout(WORKER_SHUTDOWN_TIMEOUT, finished).await });
        match closed {
            Ok(Ok(())) => tracing::debug!("the pilot session worker closed the session"),
            Ok(Err(_)) => {
                tracing::warn!("the pilot session worker stopped without confirming the close");
            }
            Err(_) => {
                tracing::warn!("the pilot session worker did not close in time");
                self.task.abort();
            }
        }
    }
}

/// The worker: opens and closes sessions strictly one after another.
async fn run(
    mut requests: mpsc::UnboundedReceiver<Request>,
    opener: Arc<dyn SessionOpener>,
    dispatch: Dispatch,
    open_timeout: Duration,
) {
    let mut active: Option<Active> = None;
    // A request that arrived while an open attempt was pending. It replaces that attempt instead of
    // waiting for a discovery that may never finish.
    let mut superseding = None;
    loop {
        let request = match superseding.take() {
            Some(request) => request,
            None => match requests.recv().await {
                Some(request) => request,
                None => break,
            },
        };
        match request {
            Request::Open { epoch, entry } => {
                let entry = Arc::new(entry);
                dispatch(Event::Opening {
                    epoch,
                    entry: Arc::clone(&entry),
                });
                close_session(&mut active).await;
                match open_attempt(&mut requests, &opener, &entry, open_timeout).await {
                    OpenAttempt::Finished(Ok(handle)) => {
                        // The log line is the observable proof the UI Automation scenario uses: one open at a time
                        // and every opened session closed before the process leaves (see `scripts/pilot-app-check.ps1`).
                        tracing::info!("the pilot session opened");
                        let initial = Arc::clone(&*handle.subscribe().borrow());
                        dispatch(Event::Opened {
                            epoch,
                            entry,
                            handle: handle.clone(),
                        });
                        // The initial snapshot goes out before the subscription starts, so the window shows
                        // the session stage in order and never sees an older snapshot of it.
                        dispatch(Event::ViewChanged {
                            epoch,
                            view: initial,
                        });
                        let subscription = subscribe(&handle, epoch, &dispatch);
                        active = Some(Active {
                            handle,
                            subscription,
                        });
                    }
                    OpenAttempt::Finished(Err(error)) => dispatch(Event::OpenFailed {
                        epoch,
                        entry,
                        error,
                    }),
                    OpenAttempt::Superseded(request) => superseding = Some(request),
                    OpenAttempt::Shutdown(done) => {
                        let _ = done.send(());
                        return;
                    }
                    OpenAttempt::Abandoned => return,
                }
            }
            Request::Shutdown(done) => {
                close_session(&mut active).await;
                let _ = done.send(());
                return;
            }
        }
    }
    close_session(&mut active).await;
}

/// One transport-open attempt: the opener may finish, be replaced by a newer request, or be cancelled
/// by the pilot closing.
enum OpenAttempt {
    /// The opener returned a session or its typed failure.
    Finished(Result<SessionHandle, OpenError>),
    /// A newer open request arrived while discovery was still running; it replaces this attempt.
    Superseded(Request),
    /// The window left the pilot; the open is abandoned and the close is confirmed.
    Shutdown(oneshot::Sender<()>),
    /// The window's handle is gone without a final wait; nothing confirms the abandon.
    Abandoned,
}

/// Waits for one opener attempt while staying responsive to the requests behind it.
///
/// The attempt is bounded by `open_timeout`. A `Shutdown` cancels a hung discovery and confirms the
/// close, and a newer open replaces it, so an unreachable platform discovery cannot block a retry or
/// leaving the pilot. The parked future is dropped, which releases whatever the platform transport
/// holds for an unfinished discovery.
async fn open_attempt(
    requests: &mut mpsc::UnboundedReceiver<Request>,
    opener: &Arc<dyn SessionOpener>,
    entry: &DeviceEntry,
    open_timeout: Duration,
) -> OpenAttempt {
    let mut opening = opener.open(entry);
    let deadline = tokio::time::sleep(open_timeout);
    tokio::pin!(deadline);
    tokio::select! {
        biased;
        result = &mut opening => OpenAttempt::Finished(result),
        () = &mut deadline => OpenAttempt::Finished(Err(OpenError::Timeout)),
        request = requests.recv() => match request {
            Some(request @ Request::Open { .. }) => OpenAttempt::Superseded(request),
            Some(Request::Shutdown(done)) => OpenAttempt::Shutdown(done),
            None => OpenAttempt::Abandoned,
        },
    }
}

/// The open session and the task that forwards its snapshots.
struct Active {
    handle: SessionHandle,
    subscription: JoinHandle<()>,
}

/// Closes the open session: stops forwarding snapshots, closes the session, and waits until its transport has
/// been released before returning.
async fn close_session(active: &mut Option<Active>) {
    let Some(Active {
        handle,
        subscription,
    }) = active.take()
    else {
        return;
    };
    subscription.abort();
    let _ = subscription.await;
    match tokio::time::timeout(SESSION_CLOSE_TIMEOUT, handle.close()).await {
        Ok(Ok(())) => {
            // The matching line for the opened log above: the UI Automation scenario asserts that every session the
            // worker opened is closed before the window process exits.
            tracing::info!("the pilot session closed");
        }
        Ok(Err(error)) => tracing::debug!("the pilot session ended with {error:?}"),
        Err(_) => tracing::warn!("the pilot session did not close before its deadline"),
    }
}

/// Forwards every published snapshot of one session, tagged with the attempt that opened it.
fn subscribe(handle: &SessionHandle, epoch: u64, dispatch: &Dispatch) -> JoinHandle<()> {
    let mut view = handle.subscribe();
    let dispatch = Arc::clone(dispatch);
    tokio::spawn(async move {
        while view.changed().await.is_ok() {
            let snapshot = Arc::clone(&view.borrow_and_update());
            dispatch(Event::ViewChanged {
                epoch,
                view: snapshot,
            });
        }
    })
}
