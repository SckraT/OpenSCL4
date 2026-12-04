//! Bridge-level tests of the modular-session service on the virtual A3954.
//!
//! The tests drive the exported service exactly like Kotlin does: subscribe,
//! open the session, read confirmed revisions, run the reversible mode write,
//! close, and observe typed failures.

use std::{
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::VirtualSoundcoreDevice;
use tokio::sync::watch;

use super::{
    service::{ModularSessionListener, ModularSessionService, virtual_a3954_target},
    types::{
        ModularConnection, ModularListenerError, ModularReadOnlyReason, ModularServiceError,
        ModularSessionFailure, ModularSessionView, ModularSoundMode, ModularTransportFailure,
        ModularWriteResult,
    },
};

const READY_TIMEOUT: Duration = Duration::from_secs(15);

struct Recorder {
    updates: Mutex<Vec<ModularSessionView>>,
    sender: mpsc::Sender<ModularSessionView>,
}

impl Recorder {
    fn new() -> (Arc<Self>, mpsc::Receiver<ModularSessionView>) {
        let (sender, receiver) = mpsc::channel();
        (
            Arc::new(Self {
                updates: Mutex::new(Vec::new()),
                sender,
            }),
            receiver,
        )
    }

    fn views(&self) -> Vec<ModularSessionView> {
        self.updates
            .lock()
            .expect("the recorder is never poisoned")
            .clone()
    }
}

impl ModularSessionListener for Recorder {
    fn on_view(&self, view: ModularSessionView) -> Result<(), ModularListenerError> {
        self.updates
            .lock()
            .expect("the recorder is never poisoned")
            .push(view.clone());
        let _ = self.sender.send(view);
        Ok(())
    }
}

/// A recorder whose first callback is held open until the test releases it.
///
/// Holding the first callback blocked lets a test publish a fresher revision
/// while the initial snapshot is still being delivered and then prove the
/// order in which both reach the listener.
struct GatedRecorder {
    views: Mutex<Vec<ModularSessionView>>,
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
    blocked_once: Mutex<bool>,
}

impl ModularSessionListener for GatedRecorder {
    fn on_view(&self, view: ModularSessionView) -> Result<(), ModularListenerError> {
        {
            let mut blocked_once = self
                .blocked_once
                .lock()
                .expect("the gate is never poisoned");
            if !*blocked_once {
                *blocked_once = true;
                let _ = self.entered.send(());
                self.release
                    .lock()
                    .expect("the release receiver is never poisoned")
                    .recv()
                    .expect("the test releases the held delivery");
            }
        }
        self.views
            .lock()
            .expect("the recorder is never poisoned")
            .push(view);
        Ok(())
    }
}

fn wait_for(
    updates: &mpsc::Receiver<ModularSessionView>,
    predicate: impl Fn(&ModularSessionView) -> bool,
    timeout: Duration,
) -> ModularSessionView {
    let deadline = Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let view = updates
            .recv_timeout(remaining)
            .expect("the session should publish the expected revision before the timeout");
        if predicate(&view) {
            return view;
        }
    }
}

fn wait_for_ready(updates: &mpsc::Receiver<ModularSessionView>) -> ModularSessionView {
    wait_for(
        updates,
        |view| matches!(view.connection, ModularConnection::Ready { .. }),
        READY_TIMEOUT,
    )
}

fn ready_snapshot(view: &ModularSessionView) -> super::types::ModularSnapshot {
    match &view.connection {
        ModularConnection::Ready { snapshot } => snapshot.clone(),
        other => panic!("expected a ready connection, got {other:?}"),
    }
}

fn poll_until(condition: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + READY_TIMEOUT;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn virtual_a3954_opens_changes_restores_and_closes() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());

    service.open().expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let snapshot = ready_snapshot(&ready);
    assert_eq!(snapshot.model, "A3954");
    assert_eq!(snapshot.firmware.as_deref(), Some("04.29"));
    assert_eq!(snapshot.battery.left, Some(96));
    assert_eq!(snapshot.battery.right, Some(98));
    assert_eq!(snapshot.battery.case, Some(100));
    assert_eq!(snapshot.mode, Some(ModularSoundMode::NoiseCanceling));
    assert_eq!(snapshot.mode_position, Some(11));

    let cycle = service
        .cycle_sound_mode()
        .expect("the reversible mode cycle runs");
    let ModularWriteResult::Applied { snapshot: changed } = cycle.changed else {
        panic!(
            "the change should be confirmed by a fresh state response: {:?}",
            cycle.changed
        );
    };
    assert_eq!(changed.mode, Some(ModularSoundMode::Normal));
    assert_eq!(changed.mode_position, Some(6));
    let ModularWriteResult::Applied { snapshot: restored } = cycle.restored else {
        panic!(
            "the restore should be confirmed by a fresh state response: {:?}",
            cycle.restored
        );
    };
    assert_eq!(restored.mode, Some(ModularSoundMode::NoiseCanceling));
    assert_eq!(restored.mode_position, Some(11));

    let confirmed_restore = wait_for(
        &updates,
        |view| {
            matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.mode == Some(ModularSoundMode::NoiseCanceling)
                        && snapshot.mode_position == Some(11)
            )
        },
        READY_TIMEOUT,
    );
    assert!(confirmed_restore.revision >= ready.revision);

    service.close_session().expect("the session closes cleanly");
    let closed = wait_for(
        &updates,
        |view| matches!(view.connection, ModularConnection::Closed),
        READY_TIMEOUT,
    );
    assert!(closed.revision >= confirmed_restore.revision);
    subscription.unsubscribe();
    assert!(matches!(
        service.current_view().connection,
        ModularConnection::Closed
    ));
    service
        .close_session()
        .expect("closing a closed service is a no-op");
}

#[test]
fn a_closed_subscription_ignores_late_revisions_and_reenter_sees_current_state() {
    let service = ModularSessionService::new();
    let (first, first_updates) = Recorder::new();
    let first_subscription = service.subscribe(first.clone());
    service.open().expect("open");
    let ready = wait_for_ready(&first_updates);
    let delivered_before = first.views().len();

    first_subscription.unsubscribe();
    let cycle = service.cycle_sound_mode().expect("the cycle runs");
    assert!(matches!(cycle.changed, ModularWriteResult::Applied { .. }));

    // The session keeps publishing, but the closed listener sees nothing more.
    assert!(poll_until(|| {
        let current = service.current_view();
        current.revision > ready.revision
            && matches!(
                &current.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.mode == Some(ModularSoundMode::NoiseCanceling)
            )
    }));
    assert_eq!(first.views().len(), delivered_before);

    // Re-entering the screen subscribes to the service again and reads the
    // current revision immediately instead of opening a second session.
    let (second, second_updates) = Recorder::new();
    let _second_subscription = service.subscribe(second.clone());
    let reentered = wait_for(
        &second_updates,
        |view| view.revision == service.current_view().revision,
        READY_TIMEOUT,
    );
    assert!(matches!(
        reentered.connection,
        ModularConnection::Ready { .. }
    ));
    service.close_session().expect("close");
}

#[test]
fn one_subscription_owns_the_listener_and_replaces_the_previous_one() {
    let service = ModularSessionService::new();
    let (first, first_updates) = Recorder::new();
    let first_subscription = service.subscribe(first.clone());
    service.open().expect("open");
    wait_for_ready(&first_updates);

    let (second, second_updates) = Recorder::new();
    let second_subscription = service.subscribe(second.clone());
    // Closing the replaced handle must not release the current listener.
    first_subscription.unsubscribe();
    service.cycle_sound_mode().expect("cycle");
    assert!(poll_until(|| second.views().len() >= 2));
    assert!(
        !second_updates.try_iter().collect::<Vec<_>>().is_empty(),
        "the replacement listener receives the revisions it subscribed for"
    );

    // Closing the current handle releases the listener; nothing is delivered.
    second_subscription.unsubscribe();
    let delivered = second.views().len();
    service.cycle_sound_mode().expect("cycle");
    assert!(poll_until(|| service.current_view().revision > 0));
    assert_eq!(second.views().len(), delivered);
    service.close_session().expect("close");
}

#[test]
fn external_policy_reports_the_lost_link_as_a_typed_failure() {
    let (provider, disconnected) = FaultyProvider::new();
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let _subscription = service.subscribe(recorder.clone());
    service
        .open_with(provider, virtual_a3954_target())
        .expect("the faulty session opens");
    let ready = wait_for_ready(&updates);
    let last_confirmed = ready_snapshot(&ready);

    disconnected.send_replace(true);
    let failed = wait_for(
        &updates,
        |view| matches!(view.connection, ModularConnection::Failed { .. }),
        READY_TIMEOUT,
    );
    let ModularConnection::Failed {
        failure,
        last_confirmed: retained,
    } = failed.connection
    else {
        panic!("expected the terminal failure");
    };
    assert!(matches!(
        failure,
        ModularSessionFailure::Transport {
            stage: _,
            failure: ModularTransportFailure::Disconnected,
        }
    ));
    assert_eq!(
        retained.as_ref().map(|snapshot| snapshot.mode),
        Some(last_confirmed.mode)
    );

    // `ReconnectPolicy::External` never publishes an internal recovery state.
    assert!(
        !recorder
            .views()
            .iter()
            .any(|view| matches!(view.connection, ModularConnection::Reconnecting { .. })),
        "the external policy leaves recovery to the platform"
    );

    let close = service.close_session();
    assert!(
        matches!(
            close,
            Err(ModularServiceError::CloseFailed {
                failure: ModularSessionFailure::Transport {
                    failure: ModularTransportFailure::Disconnected,
                    ..
                }
            })
        ),
        "closing a failed session reports the typed cause: {close:?}"
    );
}

#[test]
fn a_failing_transport_ends_in_a_typed_terminal_failure() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let _subscription = service.subscribe(recorder.clone());
    service
        .open_with(FailingProvider, virtual_a3954_target())
        .expect("open returns before the transport failure");
    let failed = wait_for(
        &updates,
        |view| matches!(view.connection, ModularConnection::Failed { .. }),
        READY_TIMEOUT,
    );
    let ModularConnection::Failed { failure, .. } = failed.connection else {
        panic!("expected a terminal failure");
    };
    assert_eq!(
        failure,
        ModularSessionFailure::Transport {
            stage: super::types::ModularIoStage::Connect,
            failure: ModularTransportFailure::AccessDenied,
        }
    );
}

#[test]
fn lifecycle_misuse_is_typed_and_reopening_starts_a_fresh_session() {
    let service = ModularSessionService::new();
    assert_eq!(
        service.cycle_sound_mode(),
        Err(ModularServiceError::NotOpen)
    );
    service.open().expect("open");
    assert_eq!(service.open(), Err(ModularServiceError::AlreadyOpen));
    service.close_session().expect("close");
    assert_eq!(
        service.cycle_sound_mode(),
        Err(ModularServiceError::NotOpen)
    );

    // A re-entered session after an explicit close starts from scratch.
    service.open().expect("reopen");
    let (recorder, updates) = Recorder::new();
    let _subscription = service.subscribe(recorder.clone());
    let ready = wait_for_ready(&updates);
    assert!(matches!(ready.connection, ModularConnection::Ready { .. }));
    service.close_session().expect("close");
}

#[test]
fn read_only_sessions_are_typed() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let _subscription = service.subscribe(recorder.clone());
    service
        .open_with(
            openscl4_transport_mock::VirtualIncompatibleA3954,
            virtual_a3954_target(),
        )
        .expect("open");
    let read_only = wait_for(
        &updates,
        |view| matches!(view.connection, ModularConnection::ReadOnly { .. }),
        READY_TIMEOUT,
    );
    let ModularConnection::ReadOnly { reason, model, .. } = read_only.connection else {
        panic!("expected a read-only session");
    };
    assert_eq!(reason, ModularReadOnlyReason::IncompatibleState);
    assert_eq!(model.as_deref(), Some("A3954"));
    // A read-only session refuses writes with the typed dispatch rejection.
    let cycle = service.cycle_sound_mode();
    assert!(
        matches!(
            cycle,
            Err(ModularServiceError::SoundModeUnavailable) | Err(ModularServiceError::NotReady)
        ),
        "a read-only session cannot write a mode: {cycle:?}"
    );
    service.close_session().expect("close");
}

#[test]
fn subscribing_delivers_the_current_revision_before_later_ones() {
    let service = ModularSessionService::new();
    service.open().expect("open");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));
    let current = service.current_view();

    let (recorder, _updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());
    let delivered = recorder.views();
    assert_eq!(
        delivered.len(),
        1,
        "the subscription delivers its initial snapshot before it returns"
    );
    assert_eq!(
        delivered[0], current,
        "the initial snapshot is the revision that was current at subscribe"
    );

    service.cycle_sound_mode().expect("the cycle runs");
    assert!(poll_until(|| recorder.views().last().is_some_and(
        |view| view.revision == service.current_view().revision
    )));
    let revisions: Vec<u64> = recorder.views().iter().map(|view| view.revision).collect();
    assert!(
        revisions.len() > 1,
        "the subscription receives revisions after the initial snapshot: {revisions:?}"
    );
    assert!(
        revisions.windows(2).all(|pair| pair[0] < pair[1]),
        "revisions reach one registration in publication order: {revisions:?}"
    );

    subscription.unsubscribe();
    service.close_session().expect("close");
}

#[test]
fn a_held_initial_snapshot_is_followed_by_newer_revisions_in_order() {
    let service = Arc::new(ModularSessionService::new());
    service.open().expect("open");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));
    let baseline = service.current_view();

    let (entered_sender, entered_receiver) = mpsc::channel();
    let (release_sender, release_receiver) = mpsc::channel();
    let recorder = Arc::new(GatedRecorder {
        views: Mutex::new(Vec::new()),
        entered: entered_sender,
        release: Mutex::new(release_receiver),
        blocked_once: Mutex::new(false),
    });
    let subscribing_service = Arc::clone(&service);
    let subscribing_recorder = Arc::clone(&recorder);
    let subscriber =
        std::thread::spawn(move || subscribing_service.subscribe(subscribing_recorder));
    entered_receiver
        .recv_timeout(READY_TIMEOUT)
        .expect("the initial snapshot delivery starts");

    // The delivery right is held while the initial snapshot is in flight, so a
    // revision published now waits and cannot overtake it.
    let cycling_service = Arc::clone(&service);
    let cycle = std::thread::spawn(move || cycling_service.cycle_sound_mode());
    cycle
        .join()
        .expect("the cycle thread joins")
        .expect("the cycle runs while the listener is held");

    release_sender
        .send(())
        .expect("the held snapshot delivery is released");
    let subscription = subscriber.join().expect("the subscription thread joins");
    assert!(poll_until(|| recorder
        .views
        .lock()
        .expect("the recorder is never poisoned")
        .last()
        .is_some_and(
            |view| view.revision == service.current_view().revision
        )));

    let views = recorder
        .views
        .lock()
        .expect("the recorder is never poisoned")
        .clone();
    assert!(
        views.len() > 1,
        "a fresher revision follows the initial snapshot: {views:?}"
    );
    assert_eq!(
        views[0], baseline,
        "the held snapshot is the revision that was current at subscribe"
    );
    let revisions: Vec<u64> = views.iter().map(|view| view.revision).collect();
    assert!(
        revisions.windows(2).all(|pair| pair[0] < pair[1]),
        "the fresher revision is delivered after the initial snapshot: {revisions:?}"
    );

    subscription.unsubscribe();
    service.close_session().expect("close");
}

#[test]
fn concurrent_mode_cycles_restore_the_confirmed_original_mode() {
    let service = Arc::new(ModularSessionService::new());
    service.open().expect("open");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));

    let barrier = Arc::new(std::sync::Barrier::new(2));
    let cycles: Vec<_> = std::iter::repeat_with(|| {
        let service = Arc::clone(&service);
        let barrier = Arc::clone(&barrier);
        std::thread::spawn(move || {
            barrier.wait();
            service.cycle_sound_mode()
        })
    })
    .take(2)
    .collect();
    for cycle in cycles {
        let cycle = cycle
            .join()
            .expect("a cycle thread joins")
            .expect("a concurrent cycle runs");
        let ModularWriteResult::Applied { snapshot: restored } = cycle.restored else {
            panic!("the restore is confirmed: {:?}", cycle.restored);
        };
        assert_eq!(restored.mode, Some(ModularSoundMode::NoiseCanceling));
        assert_eq!(
            restored.mode_position,
            Some(11),
            "the original was read after the execution right, not from another cycle's intermediate mode"
        );
    }
    assert!(poll_until(|| matches!(
        &service.current_view().connection,
        ModularConnection::Ready { snapshot }
            if snapshot.mode == Some(ModularSoundMode::NoiseCanceling)
                && snapshot.mode_position == Some(11)
    )));
    service.close_session().expect("close");
}

#[test]
fn reopening_waits_until_the_previous_link_is_released() {
    let (provider, entered_receiver, release) = GatedCloseProvider::new();
    let service = Arc::new(ModularSessionService::new());
    service
        .open_with(provider, virtual_a3954_target())
        .expect("the gated session opens");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));

    let closing_service = Arc::clone(&service);
    let closing = std::thread::spawn(move || closing_service.close_session());
    entered_receiver
        .blocking_recv()
        .expect("the close reaches the link release");

    // The close holds the lifecycle right from before the release started, so
    // the reopen cannot finish (or start a second session) until it is done.
    let reopening_service = Arc::clone(&service);
    let reopening = std::thread::spawn(move || reopening_service.open());
    std::thread::sleep(Duration::from_millis(50));
    assert!(
        !reopening.is_finished(),
        "the reopen waits for the old link and listener to be released"
    );

    release.add_permits(1);
    closing
        .join()
        .expect("the close thread joins")
        .expect("the session closes cleanly");
    reopening
        .join()
        .expect("the reopen thread joins")
        .expect("the reopen starts a fresh session after the close");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));
    service.close_session().expect("close");
}

/// A provider whose link release can be held open by the test.
struct GatedCloseProvider {
    entered: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    release: Arc<tokio::sync::Semaphore>,
}

impl GatedCloseProvider {
    fn new() -> (
        Self,
        tokio::sync::oneshot::Receiver<()>,
        Arc<tokio::sync::Semaphore>,
    ) {
        let (entered, entered_receiver) = tokio::sync::oneshot::channel();
        let release = Arc::new(tokio::sync::Semaphore::new(0));
        (
            Self {
                entered: Mutex::new(Some(entered)),
                release: Arc::clone(&release),
            },
            entered_receiver,
            release,
        )
    }
}

#[async_trait]
impl TransportProvider for GatedCloseProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = VirtualSoundcoreDevice.connect(target).await?;
        Ok(Box::new(GatedCloseLink {
            inner: link,
            entered: self
                .entered
                .lock()
                .expect("the entered sender is never poisoned")
                .take(),
            release: Arc::clone(&self.release),
        }))
    }
}

struct GatedCloseLink {
    inner: Box<dyn TransportLink>,
    entered: Option<tokio::sync::oneshot::Sender<()>>,
    release: Arc<tokio::sync::Semaphore>,
}

impl TransportLink for GatedCloseLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(GatedCloseTx {
                inner: tx,
                entered: self.entered,
                release: self.release,
            }),
            rx,
        )
    }
}

struct GatedCloseTx {
    inner: Box<dyn LinkTx>,
    entered: Option<tokio::sync::oneshot::Sender<()>>,
    release: Arc<tokio::sync::Semaphore>,
}

#[async_trait]
impl LinkTx for GatedCloseTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        self.inner.send(data).await
    }

    async fn close(&mut self) {
        if let Some(entered) = self.entered.take() {
            let _ = entered.send(());
        }
        let permit = self
            .release
            .acquire()
            .await
            .expect("the release semaphore stays open");
        permit.forget();
        self.inner.close().await;
    }
}

struct FaultyProvider {
    disconnected: watch::Sender<bool>,
}

impl FaultyProvider {
    fn new() -> (Self, watch::Sender<bool>) {
        let (disconnected, _receiver) = watch::channel(false);
        (
            Self {
                disconnected: disconnected.clone(),
            },
            disconnected,
        )
    }
}

#[async_trait]
impl TransportProvider for FaultyProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = VirtualSoundcoreDevice.connect(target).await?;
        Ok(Box::new(FaultyLink {
            inner: link,
            disconnected: self.disconnected.subscribe(),
        }))
    }
}

struct FaultyLink {
    inner: Box<dyn TransportLink>,
    disconnected: watch::Receiver<bool>,
}

impl TransportLink for FaultyLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(FaultyTx {
                inner: tx,
                disconnected: self.disconnected.clone(),
            }),
            Box::new(FaultyRx {
                inner: rx,
                disconnected: self.disconnected,
            }),
        )
    }
}

struct FaultyTx {
    inner: Box<dyn LinkTx>,
    disconnected: watch::Receiver<bool>,
}

#[async_trait]
impl LinkTx for FaultyTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        let mut disconnected = self.disconnected.clone();
        tokio::select! {
            biased;
            _ = disconnected.wait_for(|disconnected| *disconnected) => {
                Err(TransportError::Disconnected)
            }
            result = self.inner.send(data) => result,
        }
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

struct FaultyRx {
    inner: Box<dyn LinkRx>,
    disconnected: watch::Receiver<bool>,
}

#[async_trait]
impl LinkRx for FaultyRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        let mut disconnected = self.disconnected.clone();
        tokio::select! {
            biased;
            _ = disconnected.wait_for(|disconnected| *disconnected) => {
                Err(TransportError::Disconnected)
            }
            result = self.inner.recv() => result,
        }
    }
}

/// A provider whose transport cannot be opened.
struct FailingProvider;

#[async_trait]
impl TransportProvider for FailingProvider {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Err(TransportError::AccessDenied)
    }
}
