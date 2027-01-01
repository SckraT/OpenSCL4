//! The window's serialized session lifecycle.
//!
//! One background worker owns the open session. Every request goes through it: opening a device (including a
//! device switch and a repeated connect) first closes the previous session and waits until its transport has
//! been released, and only then starts the next one. Leaving the window closes the session the same way and
//! waits for the worker to confirm it. A session the window abandons (the record answered as another model) is
//! closed by the same worker: the window queues the close and never closes a session it only observes. No two
//! opens overlap and no socket, receiver subscription or session task outlives the session it belongs to.
//!
//! The platform transport resolves the saved device before the session exists, so that wait is bounded by
//! [`OPEN_ATTEMPT_TIMEOUT`] and stays cancellable: a newer open replaces a hung discovery and the final close
//! abandons it, so neither a retry nor leaving the window waits for a platform that never answers.
//!
//! The worker publishes each session's snapshot and its typed end to the window through [`Dispatch`]. Every
//! event carries the open attempt it belongs to, so events from a session that was already closed cannot
//! overwrite a newer one.
//!
//! The opener is a seam: the window always talks to this worker, while tests substitute a virtual provider
//! with injected disconnects instead of the platform transport.

use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

#[cfg(any(debug_assertions, test))]
use openscl4_transport_mock::ControllableVirtualSoundcoreDevice;
#[cfg(any(debug_assertions, test))]
use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use openscl4_models::{D1202_SERVICE_ID, D1202C_SERVICE_ID, ModelDriver};
use openscl4_session::{
    ConnectionState, ReconnectPolicy, SessionHandle, SessionRunner, SessionView,
};
use openscl4_transport::{ConnectTarget, RedactedMac, TransportError};
use openscl4_transport_mock::{
    VirtualA3062, VirtualA3116, VirtualA3330, VirtualA3876, VirtualA3949, VirtualA3949OneEarbud,
    VirtualA3953, VirtualA3955, VirtualD1202, VirtualD1202C, VirtualD1301, VirtualSoundcoreDevice,
};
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

/// How long the window waits for the worker to confirm the final close when the window is left.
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
    /// This debug-only seam has no virtual responder for the selected entry's model.
    NoVirtualResponder(ModelDriver),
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

/// The debug-only test opener: every entry answers as the virtual responder of its own model.
///
/// The UI Automation scenario selects a saved record through the window's existing catalog and must open it without
/// Bluetooth; this opener is that substitution. Only the models the window's tests replay have a virtual responder (the
/// device-settings pages cover the D1301, A3876, A3953, A3955 and A3116 families too), and a saved record of any other
/// model is refused with [`OpenError::NoVirtualResponder`] instead of being answered as a different device, so the
/// saved-record path cannot claim a confirmation the record's model did not get. A release build never selects this
/// opener, so a real saved record still goes through the platform transport.
pub(super) struct VirtualOpener;

impl SessionOpener for VirtualOpener {
    fn open(&self, entry: &DeviceEntry) -> OpenFuture {
        let result = start_virtual_session(entry.model);
        Box::pin(async move { result })
    }
}

/// The debug-only one-earbud opener: an A3949 record answers as the one-earbud virtual responder; other models
/// keep the ordinary virtual responder of their own model. This is for the Windows UI Automation acceptance of a
/// single earbud only and is never selected by a release build.
pub(super) struct VirtualOneEarbudOpener;

impl SessionOpener for VirtualOneEarbudOpener {
    fn open(&self, entry: &DeviceEntry) -> OpenFuture {
        let result = start_virtual_one_earbud_session(entry.model);
        Box::pin(async move { result })
    }
}

/// Starts the one-earbud responder for an A3949 record; any other model follows the ordinary virtual set.
pub(super) fn start_virtual_one_earbud_session(
    model: ModelDriver,
) -> Result<SessionHandle, OpenError> {
    if model != ModelDriver::A3949 {
        return start_virtual_session(model);
    }
    let target = virtual_target(virtual_service(model));
    Ok(SessionRunner::start_with_policy(
        VirtualA3949OneEarbud,
        target,
        ReconnectPolicy::Internal,
    ))
}

#[cfg(any(debug_assertions, test))]
/// The debug-only controllable fault opener for the UI Automation link-loss scenario.
///
/// A3954 records open [`ControllableVirtualSoundcoreDevice`]; other models answer through the ordinary virtual
/// responder. While the fault directory contains `drop`, the watcher disconnects the current link and refuses new
/// connects; while it has no `recover` file the session stays in its recovering state. Writing `recover` lets the
/// next retry confirm a new link on the same session. The directory comes from
/// `OPENSCL4_TEST_FAULT_DIR`, or the system temp directory's `openscl4-test-fault` folder when unset.
pub(super) struct VirtualFaultOpener {
    control: ControllableVirtualSoundcoreDevice,
    directory: PathBuf,
    watcher_started: AtomicBool,
}

#[cfg(any(debug_assertions, test))]
impl VirtualFaultOpener {
    pub(super) fn new(control: ControllableVirtualSoundcoreDevice, directory: PathBuf) -> Self {
        Self {
            control,
            directory,
            watcher_started: AtomicBool::new(false),
        }
    }

    pub(super) fn from_env() -> Self {
        let directory = std::env::var_os("OPENSCL4_TEST_FAULT_DIR").map_or_else(
            || std::env::temp_dir().join("openscl4-test-fault"),
            PathBuf::from,
        );
        Self::new(ControllableVirtualSoundcoreDevice::default(), directory)
    }
}

#[cfg(any(debug_assertions, test))]
impl SessionOpener for VirtualFaultOpener {
    fn open(&self, entry: &DeviceEntry) -> OpenFuture {
        let model = entry.model;
        let control = self.control.clone();
        let directory = self.directory.clone();
        let start_watcher = !self.watcher_started.swap(true, Ordering::SeqCst);
        Box::pin(async move {
            if start_watcher {
                tokio::spawn(watch_fault_files(control.clone(), directory));
            }
            if model == ModelDriver::A3954 {
                let target = virtual_target(virtual_service(model));
                Ok(SessionRunner::start_with_policy(
                    control,
                    target,
                    ReconnectPolicy::Internal,
                ))
            } else {
                start_virtual_session(model)
            }
        })
    }
}

#[cfg(any(debug_assertions, test))]
/// Watches the debug fault directory. `drop` is consumed once to disconnect the current link and fail connects;
/// creating `recover` clears that failure so the session's own retry opens a new link. No release code selects
/// this opener.
async fn watch_fault_files(control: ControllableVirtualSoundcoreDevice, directory: PathBuf) {
    let _ = tokio::fs::create_dir_all(&directory).await;
    let drop_file = directory.join("drop");
    let recover_file = directory.join("recover");
    let mut drop_handled = false;
    loop {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let drop_exists = tokio::fs::metadata(&drop_file).await.is_ok();
        if drop_exists && !drop_handled {
            control.set_connect_failure(true);
            let disconnected = control.disconnect_current_link();
            let _ = tokio::fs::remove_file(&drop_file).await;
            drop_handled = true;
            tracing::info!(
                target: "openscl4_desktop::test_fault",
                disconnected,
                "the fault scenario requested a link drop"
            );
        } else if !drop_exists {
            drop_handled = false;
        }
        if tokio::fs::metadata(&recover_file).await.is_ok() {
            control.set_connect_failure(false);
            let _ = tokio::fs::remove_file(&recover_file).await;
            tracing::info!(
                target: "openscl4_desktop::test_fault",
                "the fault scenario allows reconnect"
            );
        }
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
        DeviceSource::Virtual => start_virtual_session(entry.model),
        DeviceSource::Saved(mac) => open_saved(mac).await,
    }
}

/// Starts the virtual responder that answers as `model`, or the typed refusal when this seam has none.
///
/// The responder set is the one the window's own tests replay: the Liberty 4 Pro, the Space One Pro, the
/// P20i/P25i/R50i, the P31i/R60i family codes whose public code comes from the discovered service, and the model
/// families the device-settings pages cover (the D1301 sleep earbuds, the A3876 lights, the A3953 and A3955 Liberty
/// 4 generations and the A3116 speaker). A registered model without a responder is a real saved device only; the
/// seam refuses it instead of answering as another model.
pub(super) fn start_virtual_session(model: ModelDriver) -> Result<SessionHandle, OpenError> {
    let target = virtual_target(virtual_service(model));
    let handle = match model {
        ModelDriver::A3954 => SessionRunner::start_with_policy(
            VirtualSoundcoreDevice,
            target,
            ReconnectPolicy::Internal,
        ),
        ModelDriver::A3062 => {
            SessionRunner::start_with_policy(VirtualA3062, target, ReconnectPolicy::Internal)
        }
        ModelDriver::A3949 => {
            SessionRunner::start_with_policy(VirtualA3949, target, ReconnectPolicy::Internal)
        }
        ModelDriver::D1202 => {
            SessionRunner::start_with_policy(VirtualD1202, target, ReconnectPolicy::Internal)
        }
        ModelDriver::D1202C => {
            SessionRunner::start_with_policy(VirtualD1202C, target, ReconnectPolicy::Internal)
        }
        // The device-settings pages cover these families too: the sleep earbuds (alarms, timer and prompts), the
        // colorful-light speaker, the Liberty 4 with its press sensitivity and prompt flags, the Space One Pro's
        // acknowledgement-only experience choice and the Motion+ volume and power-off action.
        ModelDriver::D1301 => {
            SessionRunner::start_with_policy(VirtualD1301, target, ReconnectPolicy::Internal)
        }
        ModelDriver::A3876 => {
            SessionRunner::start_with_policy(VirtualA3876, target, ReconnectPolicy::Internal)
        }
        ModelDriver::A3953 => {
            SessionRunner::start_with_policy(VirtualA3953, target, ReconnectPolicy::Internal)
        }
        ModelDriver::A3955 => {
            SessionRunner::start_with_policy(VirtualA3955, target, ReconnectPolicy::Internal)
        }
        ModelDriver::A3116 => {
            SessionRunner::start_with_policy(VirtualA3116, target, ReconnectPolicy::Internal)
        }
        // The disable-all-buttons family of the button page: the acknowledged call-button table and the inverted
        // enabled flag the matrix lists for it.
        ModelDriver::A3330 => {
            SessionRunner::start_with_policy(VirtualA3330, target, ReconnectPolicy::Internal)
        }
        other => return Err(OpenError::NoVirtualResponder(other)),
    };
    Ok(handle)
}

/// The virtual target. Its identity comes from the state response; the session publishes no device id.
fn virtual_target(service: Option<[u8; 16]>) -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service,
    }
}

/// The recorded connection metadata a virtual responder needs to select the P31i/R60i public code.
fn virtual_service(model: ModelDriver) -> Option<[u8; 16]> {
    match model {
        ModelDriver::D1202 => Some(D1202_SERVICE_ID),
        ModelDriver::D1202C => Some(D1202C_SERVICE_ID),
        _ => None,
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
    /// Close the open session and wait until its transport is released.
    ///
    /// The window sends this when the attempt it shows must be abandoned (the session answered as another model).
    /// Closing stays with the worker that opened the session, so the window never closes a session it only
    /// observes, and any transport the session holds is released before the worker handles the next request.
    Close,
    /// Abandon the attempt the window shows and close the session it opened, without starting another one.
    ///
    /// This is the window's Cancel/Disconnect: the worker drops a discovery that is still running, so no session is
    /// opened for it, and closes a session that already exists and waits for its transport release. The window has
    /// already stopped showing the attempt, so no event follows; the worker's queue keeps one owner of the session.
    Cancel { epoch: u64 },
    /// Release the session of a record the user is forgetting, then tell the window that the record may be removed.
    ///
    /// A pending discovery is dropped and a live session is closed and released before the event, so the catalog
    /// write that follows never runs while a transport for that record is still open.
    Forget,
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
            tracing::debug!("the device session worker is gone");
        }
    }

    /// Queues the close of the open session. The worker handles it in order, closes the session and waits for its
    /// transport release; the window only observes the session, so it never closes the worker's handle itself.
    pub(super) fn close(&self) {
        if self.requests.send(Request::Close).is_err() {
            tracing::debug!("the device session worker is gone");
        }
    }

    /// Abandons the attempt the window shows: the worker drops a running discovery and closes and releases a
    /// session that already exists. The window has stopped showing the attempt already, so no event follows.
    pub(super) fn cancel(&self, epoch: u64) {
        if self.requests.send(Request::Cancel { epoch }).is_err() {
            tracing::debug!("the device session worker is gone");
        }
    }

    /// Releases the session of the record being forgotten and reports back once its transport is released, so the
    /// catalog write that follows it cannot run beside a live transport.
    pub(super) fn forget(&self) {
        if self.requests.send(Request::Forget).is_err() {
            tracing::debug!("the device session worker is gone");
        }
    }

    /// Closes the open session and waits for the worker to confirm the transport was released. Called once,
    /// when the window is gone.
    pub(super) fn shutdown(self, runtime: &tokio::runtime::Runtime) {
        let (done, finished) = oneshot::channel();
        if self.requests.send(Request::Shutdown(done)).is_err() {
            self.task.abort();
            return;
        }
        let closed = runtime
            .block_on(async { tokio::time::timeout(WORKER_SHUTDOWN_TIMEOUT, finished).await });
        match closed {
            Ok(Ok(())) => tracing::debug!("the device session worker closed the session"),
            Ok(Err(_)) => {
                tracing::warn!("the device session worker stopped without confirming the close");
            }
            Err(_) => {
                tracing::warn!("the device session worker did not close in time");
                self.task.abort();
            }
        }
    }
}

// Stable log target and event fields for both UI Automation scenarios. Message text may change.
const SESSION_LOG: &str = "openscl4_desktop::session";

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
                        tracing::info!(target: SESSION_LOG, event = "opened", "device session started");
                        let handle = Arc::new(handle);
                        dispatch(Event::Opened {
                            epoch,
                            entry,
                            handle: Arc::clone(&handle),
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
                    // The window cancelled the attempt or is forgetting its record. The discovery future was
                    // dropped with the attempt, so nothing was opened; a forget reports that its record may be
                    // removed, and a cancel reports the release so the window (and the tests) can observe it.
                    OpenAttempt::Cancelled => dispatch(Event::Cancelled),
                    OpenAttempt::Forgotten => dispatch(Event::ForgottenForCatalog),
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
            // The window abandoned the attempt it shows (a session that answered as another model). The worker
            // closes the session it opened and waits for its transport release, exactly as it does for a switch
            // or the final shutdown; nothing else closes a session the worker owns.
            Request::Close => close_session(&mut active).await,
            // Cancel and Forget are handled inside the open attempt when one is running; here they only have to
            // release an opened session. The window already stopped showing it, and a forget must report the
            // release before its catalog write starts.
            Request::Cancel { epoch } => {
                tracing::debug!("the window cancelled the attempt of epoch {epoch}");
                close_session(&mut active).await;
                dispatch(Event::Cancelled);
            }
            Request::Forget => {
                close_session(&mut active).await;
                dispatch(Event::ForgottenForCatalog);
            }
        }
    }
    close_session(&mut active).await;
}

/// One transport-open attempt: the opener may finish, be replaced by a newer request, or be cancelled
/// by the window closing.
enum OpenAttempt {
    /// The opener returned a session or its typed failure.
    Finished(Result<SessionHandle, OpenError>),
    /// A newer open request arrived while discovery was still running; it replaces this attempt.
    Superseded(Request),
    /// The window cancelled the attempt; the discovery future is dropped and no session is opened.
    Cancelled,
    /// The window is forgetting the attempt's record: the discovery future is dropped and the window is told the
    /// record may be removed.
    Forgotten,
    /// On shutdown the worker abandons the open and confirms the close.
    Shutdown(oneshot::Sender<()>),
    /// The window's handle is gone without a final wait; nothing confirms the abandon.
    Abandoned,
}

/// Waits for one opener attempt while staying responsive to the requests behind it.
///
/// The attempt is bounded by `open_timeout`. A `Shutdown` cancels a hung discovery and confirms the
/// close, and a newer open replaces it, so an unreachable platform discovery cannot block a retry or
/// leaving the window. The parked future is dropped, which releases whatever the platform transport
/// holds for an unfinished discovery.
async fn open_attempt(
    requests: &mut mpsc::UnboundedReceiver<Request>,
    opener: &Arc<dyn SessionOpener>,
    entry: &DeviceEntry,
    open_timeout: Duration,
) -> OpenAttempt {
    let opening = opener.open(entry);
    let deadline = tokio::time::sleep(open_timeout);
    tokio::pin!(opening);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            biased;
            result = &mut opening => return OpenAttempt::Finished(result),
            () = &mut deadline => return OpenAttempt::Finished(Err(OpenError::Timeout)),
            request = requests.recv() => match request {
                Some(request @ Request::Open { .. }) => return OpenAttempt::Superseded(request),
                // A close cannot belong to the attempt that is still opening (the worker released every earlier
                // session before this attempt started), so it has nothing to close and the open continues.
                Some(Request::Close) => {
                    tracing::debug!("a close request found no open session to release");
                }
                // Cancel and Forget abandon this attempt: dropping the parked future releases whatever the platform
                // transport holds for the unfinished discovery, so no session is started behind the window's back.
                Some(Request::Cancel { .. }) => return OpenAttempt::Cancelled,
                Some(Request::Forget) => return OpenAttempt::Forgotten,
                Some(Request::Shutdown(done)) => return OpenAttempt::Shutdown(done),
                None => return OpenAttempt::Abandoned,
            },
        }
    }
}

/// The open session and the task that forwards its snapshots.
struct Active {
    handle: Arc<SessionHandle>,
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
            tracing::info!(target: SESSION_LOG, event = "closed", "device session released");
        }
        Ok(Err(error)) => tracing::debug!("the device session ended with {error:?}"),
        Err(_) => tracing::warn!("the device session did not close before its deadline"),
    }
}

/// Forwards every published snapshot of one session, tagged with the attempt that opened it.
fn subscribe(handle: &SessionHandle, epoch: u64, dispatch: &Dispatch) -> JoinHandle<()> {
    let mut view = handle.subscribe();
    let dispatch = Arc::clone(dispatch);
    // A retry or a test trigger is not a recovery. Only a confirmed Ready view ends a loss.
    let mut recovering = false;
    let mut publish = move |snapshot: Arc<SessionView>| {
        match snapshot.connection {
            ConnectionState::Reconnecting { .. } if !recovering => {
                recovering = true;
                tracing::info!(target: SESSION_LOG, event = "lost", "device link lost");
            }
            ConnectionState::Ready(_) if recovering => {
                recovering = false;
                tracing::info!(target: SESSION_LOG, event = "recovered", "device link restored");
            }
            _ => {}
        }
        dispatch(Event::ViewChanged {
            epoch,
            view: snapshot,
        });
    };
    // Hand off the same receiver so no update falls between the initial read and the subscription.
    let initial = Arc::clone(&view.borrow_and_update());
    publish(initial);
    tokio::spawn(async move {
        while view.changed().await.is_ok() {
            let snapshot = Arc::clone(&view.borrow_and_update());
            publish(snapshot);
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, channel};
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use super::*;

    /// One saved entry of a model the virtual seam answers for.
    fn saved_entry(model: ModelDriver) -> DeviceEntry {
        DeviceEntry::saved(
            model,
            model.code().to_owned(),
            RedactedMac::from_octets([0; 6]),
        )
    }

    /// An opener that answers like the virtual seam but can hold the next attempt before it starts a session.
    struct GatedOpener {
        gate: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
    }

    impl GatedOpener {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                gate: Mutex::new(None),
            })
        }

        fn hold_next_open(&self) -> tokio::sync::oneshot::Sender<()> {
            let (release, held) = tokio::sync::oneshot::channel();
            *self.gate.lock().expect("the gate is not poisoned") = Some(held);
            release
        }
    }

    impl SessionOpener for GatedOpener {
        fn open(&self, entry: &DeviceEntry) -> OpenFuture {
            let model = entry.model;
            let gate = self.gate.lock().expect("the gate is not poisoned").take();
            Box::pin(async move {
                if let Some(gate) = gate {
                    let _ = gate.await;
                }
                start_virtual_session(model)
            })
        }
    }

    /// The next `Opened` event of `epoch`, as the worker dispatched it.
    fn wait_for_opened(events: &Receiver<Event>, epoch: u64) -> Arc<SessionHandle> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = events
                .recv_timeout(remaining)
                .expect("the worker reports the open");
            if let Event::Opened {
                epoch: opened,
                handle,
                ..
            } = event
                && opened == epoch
            {
                return handle;
            }
        }
    }

    /// Applies events until one matches `ready`; returns it.
    fn wait_for_event(events: &Receiver<Event>, ready: impl Fn(&Event) -> bool) -> Event {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            let event = events
                .recv_timeout(remaining)
                .expect("the worker reports the request's end");
            if ready(&event) {
                return event;
            }
        }
    }

    fn wait_until(description: &str, ready: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !ready() {
            assert!(Instant::now() < deadline, "waiting for {description}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A worker with the debug seam's virtual opener, reporting every event into a channel.
    fn worker(runtime: &tokio::runtime::Runtime) -> (Lifecycle, Receiver<Event>) {
        let (dispatch, events) = channel();
        let lifecycle = Lifecycle::spawn(
            runtime.handle(),
            VirtualOpener,
            Arc::new(move |event| {
                let _ = dispatch.send(event);
            }),
            OPEN_ATTEMPT_TIMEOUT,
        );
        (lifecycle, events)
    }

    #[test]
    fn a_close_request_releases_the_workers_session_before_another_open() {
        let runtime = crate::bindings::build_runtime().expect("the test runtime starts");
        let (lifecycle, events) = worker(&runtime);

        lifecycle.open(1, saved_entry(ModelDriver::A3062));
        let rejected = wait_for_opened(&events, 1);
        wait_until("the first session to confirm", || {
            matches!(
                rejected.subscribe().borrow().connection,
                ConnectionState::Ready(_)
            )
        });

        // The window abandons the attempt it shows (the session answered as another model). Only the worker may
        // close the session it opened: the window queues the close and the worker releases the transport.
        lifecycle.close();
        wait_until("the abandoned session to be released", || {
            rejected.subscribe().borrow().connection.is_terminal()
        });

        // The worker stays usable and opens the next attempt only after that release.
        lifecycle.open(2, saved_entry(ModelDriver::A3949));
        let next = wait_for_opened(&events, 2);
        assert!(
            rejected.subscribe().borrow().connection.is_terminal(),
            "the released transport stays closed when the next attempt opens"
        );

        lifecycle.shutdown(&runtime);
        assert!(
            next.subscribe().borrow().connection.is_terminal(),
            "leaving the window releases the session the worker opened"
        );
    }

    #[test]
    fn a_close_request_without_an_open_session_does_not_stop_the_worker() {
        let runtime = crate::bindings::build_runtime().expect("the test runtime starts");
        let (lifecycle, events) = worker(&runtime);

        // A close that raced a failed open has nothing to release; the worker keeps serving its queue.
        lifecycle.close();
        lifecycle.open(1, saved_entry(ModelDriver::A3954));
        let opened = wait_for_opened(&events, 1);
        assert!(
            !opened.subscribe().borrow().connection.is_terminal(),
            "the open after the empty close starts a live session"
        );

        lifecycle.shutdown(&runtime);
        assert!(
            opened.subscribe().borrow().connection.is_terminal(),
            "leaving the window releases the session the worker opened"
        );
    }

    #[test]
    fn a_cancel_request_drops_a_pending_open_and_starts_no_session() {
        let runtime = crate::bindings::build_runtime().expect("the test runtime starts");
        let (dispatch, events) = channel();
        let opener = GatedOpener::new();
        let lifecycle = Lifecycle::spawn(
            runtime.handle(),
            Arc::clone(&opener) as Arc<dyn SessionOpener>,
            Arc::new(move |event| {
                let _ = dispatch.send(event);
            }),
            OPEN_ATTEMPT_TIMEOUT,
        );

        // The attempt is held inside the opener when the window cancels it.
        let release = opener.hold_next_open();
        lifecycle.open(1, saved_entry(ModelDriver::A3062));
        lifecycle.cancel(2);
        wait_for_event(&events, |event| matches!(event, Event::Cancelled));
        // The held future was dropped: releasing its gate starts nothing, so no session is opened for the attempt.
        let _ = release.send(());
        assert!(
            events.recv_timeout(Duration::from_millis(500)).is_err(),
            "a cancelled attempt reports no session and no snapshot"
        );

        // The worker stays usable: the next open starts a session.
        lifecycle.open(3, saved_entry(ModelDriver::A3954));
        let opened = wait_for_opened(&events, 3);
        assert!(!opened.subscribe().borrow().connection.is_terminal());
        lifecycle.shutdown(&runtime);
        assert!(opened.subscribe().borrow().connection.is_terminal());
    }

    #[test]
    fn a_forget_request_releases_the_open_session_before_it_reports_the_record() {
        let runtime = crate::bindings::build_runtime().expect("the test runtime starts");
        let (lifecycle, events) = worker(&runtime);

        lifecycle.open(1, saved_entry(ModelDriver::A3062));
        let opened = wait_for_opened(&events, 1);
        wait_until("the session to confirm", || {
            matches!(
                opened.subscribe().borrow().connection,
                ConnectionState::Ready(_)
            )
        });

        lifecycle.forget();
        wait_for_event(&events, |event| matches!(event, Event::ForgottenForCatalog));
        assert!(
            opened.subscribe().borrow().connection.is_terminal(),
            "the record may be removed only once its session and transport are released"
        );

        // The next open happens after that release, as a switch after a forget does.
        lifecycle.open(2, saved_entry(ModelDriver::A3949));
        let next = wait_for_opened(&events, 2);
        assert!(!next.subscribe().borrow().connection.is_terminal());
        lifecycle.shutdown(&runtime);
    }

    #[test]
    fn a_forget_request_drops_a_pending_open_and_reports_the_record() {
        let runtime = crate::bindings::build_runtime().expect("the test runtime starts");
        let (dispatch, events) = channel();
        let opener = GatedOpener::new();
        let lifecycle = Lifecycle::spawn(
            runtime.handle(),
            Arc::clone(&opener) as Arc<dyn SessionOpener>,
            Arc::new(move |event| {
                let _ = dispatch.send(event);
            }),
            OPEN_ATTEMPT_TIMEOUT,
        );

        let release = opener.hold_next_open();
        lifecycle.open(1, saved_entry(ModelDriver::A3954));
        lifecycle.forget();
        wait_for_event(&events, |event| matches!(event, Event::ForgottenForCatalog));
        let _ = release.send(());
        assert!(
            events.recv_timeout(Duration::from_millis(500)).is_err(),
            "the abandoned attempt opened no session"
        );

        lifecycle.shutdown(&runtime);
    }

    /// Waits for the one session to confirm its state and returns that snapshot.
    fn wait_ready(handle: &SessionHandle) -> openscl4_models::DeviceState {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let view = handle.subscribe();
            if let ConnectionState::Ready(state) = &view.borrow().connection {
                return *state;
            }
            assert!(
                Instant::now() < deadline,
                "waiting for the session to be Ready"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn the_one_earbud_debug_opener_confirms_an_a3949_without_its_right_earbud() {
        let runtime = crate::bindings::build_runtime().expect("the test runtime starts");
        let handle = runtime.block_on(async {
            VirtualOneEarbudOpener
                .open(&saved_entry(ModelDriver::A3949))
                .await
                .expect("the one-earbud A3949 opener answers")
        });
        let state = wait_ready(&handle);
        assert_eq!(Some(false), state.tws_connected);
        assert!(
            state.battery.left.is_some(),
            "the remaining earbud reports its battery"
        );
        assert_eq!(
            None, state.battery.right,
            "the absent right earbud is not reported"
        );
        assert!(
            !state.equalizer_write_available(),
            "a one-earbud state does not offer the stereo-only equalizer write"
        );
        runtime
            .block_on(handle.close())
            .expect("the one-earbud session closes");
    }

    #[test]
    fn session_log_tracks_a_link_loss_and_real_recovery_inside_one_open() {
        let directory = tempfile::tempdir().expect("isolated fault directory");
        let log = directory.path().join("session.log");
        let writer = std::fs::File::create(&log).expect("log file");
        // A parallel worker can register a shared callsite first. Install the same global
        // subscriber the window tests use before routing this thread's events to its own file.
        let _logs = crate::test_window::captured_logs();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Mutex::new(writer))
            .finish();
        // Keep the worker, the subscription and this test's tracing subscriber on one thread.
        let _guard = tracing::subscriber::set_default(subscriber);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime");
        let (send, mut views) = mpsc::unbounded_channel();
        let lifecycle = Lifecycle::spawn(
            runtime.handle(),
            VirtualFaultOpener::new(
                ControllableVirtualSoundcoreDevice::default(),
                directory.path().to_owned(),
            ),
            Arc::new(move |event| {
                if let Event::ViewChanged { view, .. } = event {
                    let _ = send.send(view);
                }
            }),
            OPEN_ATTEMPT_TIMEOUT,
        );
        let mut wait_for = |ready: bool| {
            runtime.block_on(async {
                tokio::time::timeout(Duration::from_secs(15), async {
                    loop {
                        let view = views.recv().await.expect("a new session view");
                        if matches!(view.connection, ConnectionState::Ready(_)) && ready
                            || matches!(view.connection, ConnectionState::Reconnecting { .. })
                                && !ready
                        {
                            return;
                        }
                    }
                })
                .await
                .expect("the session reaches the expected state");
            });
        };
        lifecycle.open(1, saved_entry(ModelDriver::A3954));
        wait_for(true);
        std::fs::write(directory.path().join("drop"), b"drop").expect("inject loss");
        wait_for(false);
        std::fs::write(directory.path().join("recover"), b"recover").expect("allow reconnect");
        wait_for(true);
        lifecycle.shutdown(&runtime);

        let text = std::fs::read_to_string(log).expect("session events");
        let events: Vec<_> = text
            .lines()
            .filter(|line| line.contains("openscl4_desktop::session: "))
            .filter_map(|line| line.rsplit_once(" event=").map(|(_, code)| code))
            .collect();
        assert_eq!(
            [r#""opened""#, r#""lost""#, r#""recovered""#, r#""closed""#],
            events.as_slice()
        );
    }

    #[test]
    fn the_virtual_fault_debug_opener_recovers_the_same_session_when_recovery_is_allowed() {
        use openscl4_models::SoundModeSetting;
        use openscl4_session::{DispatchError, SessionCommand};

        let directory = tempfile::tempdir().expect("isolated fault directory");
        let runtime = crate::bindings::build_runtime().expect("the test runtime starts");
        let control = ControllableVirtualSoundcoreDevice::default();
        let opener = VirtualFaultOpener::new(control.clone(), directory.path().to_owned());
        let handle = runtime.block_on(async {
            opener
                .open(&saved_entry(ModelDriver::A3954))
                .await
                .expect("the fault opener opens the A3954 session")
        });
        let initial = wait_ready(&handle);
        let initial_mode = initial.sound_mode_setting();
        let before_generation = {
            let view = handle.subscribe();
            view.borrow().generation
        };
        assert_eq!(1, control.connected_links());

        // The UIA script writes `drop`: the link ends and its session enters recovery, where writes are refused.
        std::fs::write(directory.path().join("drop"), b"drop")
            .expect("the drop trigger is written");
        wait_until("the dropped link to report recovery", || {
            let view = handle.subscribe();
            matches!(
                view.borrow().connection,
                ConnectionState::Reconnecting { .. }
            )
        });
        assert_eq!(
            1,
            control.connected_links(),
            "no replacement link opens while recovery is held"
        );
        let refused = handle.dispatch(SessionCommand::SetSoundMode(SoundModeSetting::NORMAL));
        assert!(
            matches!(refused, Err(DispatchError::NotReady)),
            "a recovering link admits no write"
        );
        std::thread::sleep(Duration::from_millis(300));
        {
            let view = handle.subscribe();
            assert!(
                matches!(
                    view.borrow().connection,
                    ConnectionState::Reconnecting { .. }
                ),
                "failed reconnect attempts stay in recovery, not Ready or Failed"
            );
        }
        assert_eq!(
            1,
            control.connected_links(),
            "refused reconnect attempts do not open a link"
        );

        // `recover` lets the next retry open a new link on the same session; no lost command is replayed.
        std::fs::write(directory.path().join("recover"), b"recover")
            .expect("the recover trigger is written");
        wait_until("the recovered link to confirm Ready", || {
            let view = handle.subscribe();
            matches!(view.borrow().connection, ConnectionState::Ready(_))
        });
        let after = handle.subscribe().borrow().clone();
        assert!(
            after.generation > before_generation,
            "recovery confirmed a new link generation"
        );
        assert_eq!(
            initial_mode,
            after
                .last_confirmed
                .as_ref()
                .and_then(|state| state.sound_mode_setting()),
            "a command refused during recovery is never replayed after it"
        );
        assert_eq!(
            2,
            control.connected_links(),
            "one replacement link, still the one SessionHandle"
        );
        runtime
            .block_on(handle.close())
            .expect("the fault session closes");
    }
}
