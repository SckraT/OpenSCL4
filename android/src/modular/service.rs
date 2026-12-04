//! The exported modular-session service.
//!
//! One service owns at most one active session and one foreign listener. The
//! session is created with [`ReconnectPolicy::External`], so a lost link ends
//! in a typed failure instead of an internal retry loop; the platform owns
//! reconnection. Closing a screen leaves the session and its listener intact;
//! closing the service releases the link and the listener.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use openscl4_session::{
    DeviceState, ModelDriver, ReconnectPolicy, SessionCommand, SessionHandle, SessionRunner,
    SessionView, SoundMode, SoundModeSetting, registry,
};
use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
use openscl4_transport_mock::VirtualSoundcoreDevice;
use tokio::{runtime::Runtime, sync::watch, task::JoinHandle};
use tracing::warn;

use super::types::{
    ModularCommandFailure, ModularConnection, ModularListenerError, ModularModeCycle,
    ModularRejection, ModularServiceError, ModularSessionView, ModularWriteResult, session_failure,
    view_from_session,
};

/// The delay in which the view mirror delivers the final revision after a close.
const MIRROR_DRAIN_TIMEOUT: Duration = Duration::from_secs(1);

/// Receives confirmed session revisions for the platform.
///
/// The listener is called from the bridge's asynchronous runtime, so it must not
/// block; the platform only publishes the value to its own state flow.
#[uniffi::export(with_foreign)]
pub trait ModularSessionListener: Send + Sync {
    /// Delivers one published session revision.
    fn on_view(&self, view: ModularSessionView) -> Result<(), ModularListenerError>;
}

/// A handle to one listener registration on a service.
///
/// The service owns the listener; this handle only releases the registration.
/// Closing it is idempotent and never closes the session itself.
#[derive(uniffi::Object)]
pub struct ModularSessionSubscription {
    inner: Arc<Inner>,
    id: u64,
}

#[uniffi::export]
impl ModularSessionSubscription {
    /// Releases the listener registration of this subscription.
    pub fn unsubscribe(&self) {
        release_listener(&self.inner, self.id);
    }
}

impl Drop for ModularSessionSubscription {
    fn drop(&mut self) {
        release_listener(&self.inner, self.id);
    }
}

/// Bridge service that owns the modular session of the Android pilot.
#[derive(uniffi::Object)]
pub struct ModularSessionService {
    inner: Arc<Inner>,
}

struct Inner {
    runtime: Mutex<Option<Arc<Runtime>>>,
    state: Mutex<ServiceState>,
}

struct ServiceState {
    session: Option<Session>,
    subscription: Option<Subscription>,
    next_subscription_id: u64,
    view: ModularSessionView,
    last_device: Option<DeviceState>,
}

struct Session {
    handle: SessionHandle,
    mirror: JoinHandle<()>,
}

struct Subscription {
    id: u64,
    listener: Arc<dyn ModularSessionListener>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn closed_view() -> ModularSessionView {
    ModularSessionView {
        revision: 0,
        generation: 0,
        connection: ModularConnection::Closed,
    }
}

pub fn virtual_a3954_target() -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: registry::service_id(ModelDriver::A3954),
    }
}

#[uniffi::export]
impl ModularSessionService {
    /// Creates a closed service without starting a session or a runtime.
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: Arc::new(Inner {
                runtime: Mutex::new(None),
                state: Mutex::new(ServiceState {
                    session: None,
                    subscription: None,
                    next_subscription_id: 1,
                    view: closed_view(),
                    last_device: None,
                }),
            }),
        })
    }

    /// Opens the virtual A3954 session with `ReconnectPolicy::External`.
    pub fn open(&self) -> Result<(), ModularServiceError> {
        self.open_with(VirtualSoundcoreDevice, virtual_a3954_target())
    }

    /// Returns the latest published revision without waiting.
    pub fn current_view(&self) -> ModularSessionView {
        lock(&self.inner.state).view.clone()
    }

    /// Whether a session is currently open.
    pub fn is_open(&self) -> bool {
        lock(&self.inner.state).session.is_some()
    }

    /// Registers the one listener of this service.
    ///
    /// A previous registration is replaced; its handle becomes inert. The
    /// current revision is delivered asynchronously, so a re-entered screen
    /// receives the session state it missed without opening a second session.
    pub fn subscribe(
        &self,
        listener: Arc<dyn ModularSessionListener>,
    ) -> Arc<ModularSessionSubscription> {
        let (id, view, runtime) = {
            let mut state = lock(&self.inner.state);
            let id = state.next_subscription_id;
            state.next_subscription_id += 1;
            state.subscription = Some(Subscription {
                id,
                listener: Arc::clone(&listener),
            });
            (id, state.view.clone(), self.inner.existing_runtime())
        };
        if let Some(runtime) = runtime {
            deliver(runtime, listener, view);
        }
        Arc::new(ModularSessionSubscription {
            inner: Arc::clone(&self.inner),
            id,
        })
    }

    /// Changes the sound mode and restores the confirmed original mode.
    ///
    /// Both writes run through the session; the restore is attempted even when
    /// the change was not confirmed, because its frame may have reached the
    /// device. Each result is the session's own typed outcome.
    pub fn cycle_sound_mode(&self) -> Result<ModularModeCycle, ModularServiceError> {
        let runtime = self
            .inner
            .existing_runtime()
            .ok_or(ModularServiceError::NotOpen)?;
        let (handle, device) = {
            let state = lock(&self.inner.state);
            let session = state.session.as_ref().ok_or(ModularServiceError::NotOpen)?;
            (session.handle.clone(), state.last_device)
        };
        let device = device.ok_or(ModularServiceError::NotReady)?;
        let original = device
            .sound_mode_setting()
            .ok_or(ModularServiceError::SoundModeUnavailable)?;
        let target = match original.mode {
            // The measured scale offers normal at 6 and noise canceling at 11;
            // transparency models cycle through normal on the same scale.
            SoundMode::NoiseCanceling | SoundMode::Transparency => SoundModeSetting::NORMAL,
            SoundMode::Normal => SoundModeSetting::NOISE_CANCELING,
            SoundMode::AirplaneMode => return Err(ModularServiceError::SoundModeUnsupported),
        };
        let changed = apply_mode(&runtime, &handle, target);
        let restored = apply_mode(&runtime, &handle, original);
        Ok(ModularModeCycle { changed, restored })
    }

    /// Closes the session and releases its listener and link.
    ///
    /// The final revision is delivered to the registered listener before the
    /// listener is released. Calling close on a closed service is a no-op.
    pub fn close_session(&self) -> Result<(), ModularServiceError> {
        let (session, runtime) = {
            let mut state = lock(&self.inner.state);
            (state.session.take(), self.inner.existing_runtime())
        };
        let Some(session) = session else {
            return Ok(());
        };
        let Some(runtime) = runtime else {
            session.mirror.abort();
            return Err(ModularServiceError::RuntimeUnavailable);
        };
        let close_result = runtime.block_on(session.handle.close());
        drain_mirror(&runtime, session.mirror);
        let final_view = view_from_session(&session.handle.subscribe().borrow());
        {
            let mut state = lock(&self.inner.state);
            state.view = final_view;
            state.last_device = session.handle.subscribe().borrow().last_confirmed;
            // Closing the service releases the subscription with the link.
            state.subscription = None;
        }
        match close_result {
            Ok(()) => Ok(()),
            Err(error) => Err(ModularServiceError::CloseFailed {
                failure: session_failure(error),
            }),
        }
    }
}

impl ModularSessionService {
    /// Starts a session for an explicit transport provider.
    ///
    /// The platform path uses the virtual A3954; tests use this seam for fault
    /// injection and for providers that fail to open the link.
    pub fn open_with(
        &self,
        provider: impl TransportProvider + 'static,
        target: ConnectTarget,
    ) -> Result<(), ModularServiceError> {
        let mut state = lock(&self.inner.state);
        if state.session.is_some() {
            return Err(ModularServiceError::AlreadyOpen);
        }
        let runtime = self.inner.runtime()?;
        let handle = {
            let _entered = runtime.enter();
            SessionRunner::start_with_policy(provider, target, ReconnectPolicy::External)
        };
        let watcher = handle.subscribe();
        {
            let view = watcher.borrow();
            state.view = view_from_session(&view);
            state.last_device = view.last_confirmed;
        }
        let mirror = runtime.spawn(mirror_views(Arc::clone(&self.inner), watcher));
        state.session = Some(Session { handle, mirror });
        Ok(())
    }
}

impl Drop for ModularSessionService {
    fn drop(&mut self) {
        let session = {
            let mut state = lock(&self.inner.state);
            state.subscription = None;
            state.session.take()
        };
        let Some(session) = session else {
            return;
        };
        session.mirror.abort();
        if let Some(runtime) = self.inner.existing_runtime()
            && tokio::runtime::Handle::try_current().is_err()
        {
            // Dropping a handle alone ends the session asynchronously; closing
            // explicitly releases the socket before the runtime goes away.
            let _ = runtime.block_on(session.handle.close());
        }
    }
}

impl Inner {
    fn runtime(&self) -> Result<Arc<Runtime>, ModularServiceError> {
        let mut guard = lock(&self.runtime);
        if let Some(runtime) = guard.as_ref() {
            return Ok(Arc::clone(runtime));
        }
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("openscl4-modular")
                .build()
                .map_err(|_| ModularServiceError::RuntimeUnavailable)?,
        );
        *guard = Some(Arc::clone(&runtime));
        Ok(runtime)
    }

    fn existing_runtime(&self) -> Option<Arc<Runtime>> {
        lock(&self.runtime).as_ref().map(Arc::clone)
    }
}

/// Publishes every session revision to the current listener and the cached view.
async fn mirror_views(inner: Arc<Inner>, mut watcher: watch::Receiver<Arc<SessionView>>) {
    loop {
        let view = Arc::clone(&watcher.borrow_and_update());
        publish(&inner, &view);
        if watcher.changed().await.is_err() {
            break;
        }
    }
    // A final revision can be published in the same step the sender is dropped;
    // deliver it before the mirror ends so the terminal state is never skipped.
    publish(&inner, &Arc::clone(&watcher.borrow()));
}

fn publish(inner: &Inner, view: &SessionView) {
    let mapped = view_from_session(view);
    let listener = {
        let mut state = lock(&inner.state);
        if mapped.revision <= state.view.revision {
            return;
        }
        state.view = mapped.clone();
        state.last_device = view.last_confirmed;
        state
            .subscription
            .as_ref()
            .map(|subscription| Arc::clone(&subscription.listener))
    };
    if let Some(listener) = listener
        && let Err(error) = listener.on_view(mapped)
    {
        warn!(
            ?error,
            "the foreign modular session listener rejected an update"
        );
    }
}

fn deliver(
    runtime: Arc<Runtime>,
    listener: Arc<dyn ModularSessionListener>,
    view: ModularSessionView,
) {
    runtime.spawn(async move {
        if let Err(error) = listener.on_view(view) {
            warn!(
                ?error,
                "the foreign modular session listener rejected the current revision"
            );
        }
    });
}

fn release_listener(inner: &Inner, id: u64) {
    let mut state = lock(&inner.state);
    if state
        .subscription
        .as_ref()
        .is_some_and(|subscription| subscription.id == id)
    {
        state.subscription = None;
    }
}

/// Waits briefly for the mirror to deliver the terminal revision, then aborts it.
fn drain_mirror(runtime: &Runtime, mut mirror: JoinHandle<()>) {
    let drained =
        runtime.block_on(async { tokio::time::timeout(MIRROR_DRAIN_TIMEOUT, &mut mirror).await });
    if drained.is_err() {
        mirror.abort();
    }
}

/// Dispatches one measured sound-mode write and maps its typed result.
fn apply_mode(
    runtime: &Runtime,
    handle: &SessionHandle,
    setting: SoundModeSetting,
) -> ModularWriteResult {
    let pending = match handle.dispatch(SessionCommand::SetSoundMode(setting)) {
        Ok(pending) => pending,
        Err(error) => {
            return ModularWriteResult::Rejected {
                reason: ModularRejection::from(error),
            };
        }
    };
    match runtime.block_on(pending.wait()) {
        Ok(outcome) => ModularWriteResult::from(outcome),
        Err(error) => ModularWriteResult::Failed {
            failure: ModularCommandFailure::from(error),
        },
    }
}
