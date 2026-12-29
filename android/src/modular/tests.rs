//! Bridge-level tests of the modular-session service on the virtual A3954.
//!
//! The tests drive the exported service exactly like Kotlin does: subscribe,
//! open the session, read confirmed revisions, run the reversible mode write,
//! close, and observe typed failures.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::SOUND_MODE_COMMAND;
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{VirtualA3028, VirtualA3116, VirtualSoundcoreDevice};
use tokio::sync::{Semaphore, watch};

use super::{
    service::{
        ModularSessionListener, ModularSessionService, ModularSessionSubscription,
        virtual_a3954_target,
    },
    types::{
        ModularAvailability, ModularCommandFailure, ModularConnection, ModularEqualizerWrite,
        ModularListenerError, ModularQuickPreset, ModularReadOnlyReason, ModularRejection,
        ModularServiceError, ModularSessionFailure, ModularSessionView, ModularSoundMode,
        ModularSoundModeSetting, ModularTransportFailure, ModularWriteResult,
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

/// A listener that releases its own subscription from the first callback after
/// the test installed the handle.
///
/// The callback runs on the bridge's delivery thread. Releasing the subscription
/// there used to take the same lock the bridge already held, so the callback and
/// every later subscription deadlocked.
struct UnsubscribingListener {
    views: Mutex<Vec<ModularSessionView>>,
    subscription: Mutex<Option<Arc<ModularSessionSubscription>>>,
    released: mpsc::Sender<()>,
}

impl UnsubscribingListener {
    fn new() -> (Arc<Self>, mpsc::Receiver<()>) {
        let (released, receiver) = mpsc::channel();
        (
            Arc::new(Self {
                views: Mutex::new(Vec::new()),
                subscription: Mutex::new(None),
                released,
            }),
            receiver,
        )
    }

    /// Registers this listener and keeps the handle for the callback.
    fn subscribe(self: &Arc<Self>, service: &ModularSessionService) {
        let listener: Arc<dyn ModularSessionListener> = self.clone();
        let subscription = service.subscribe(listener);
        *self
            .subscription
            .lock()
            .expect("the subscription slot is never poisoned") = Some(subscription);
    }

    fn views(&self) -> Vec<ModularSessionView> {
        self.views
            .lock()
            .expect("the listener is never poisoned")
            .clone()
    }
}

impl ModularSessionListener for UnsubscribingListener {
    fn on_view(&self, view: ModularSessionView) -> Result<(), ModularListenerError> {
        self.views
            .lock()
            .expect("the listener is never poisoned")
            .push(view);
        let subscription = self
            .subscription
            .lock()
            .expect("the subscription slot is never poisoned")
            .take();
        if let Some(subscription) = subscription {
            // Releases the registration from inside the callback. The bridge
            // must not wait for the callback it is currently running.
            subscription.unsubscribe();
            let _ = self.released.send(());
        }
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

    service
        .open_demo()
        .expect("the virtual A3954 session opens");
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
    service.open_demo().expect("open");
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
    service.open_demo().expect("open");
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
    service.open_demo().expect("open");
    assert_eq!(service.open_demo(), Err(ModularServiceError::AlreadyOpen));
    service.close_session().expect("close");
    assert_eq!(
        service.cycle_sound_mode(),
        Err(ModularServiceError::NotOpen)
    );

    // A re-entered session after an explicit close starts from scratch.
    service.open_demo().expect("reopen");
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
    service.open_demo().expect("open");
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
    // The service still holds the initial revision until the cycle's revision is
    // published, so comparing the two could pass before anything newer arrives.
    // Wait for a revision strictly newer than the initial snapshot.
    let initial_revision = delivered[0].revision;
    assert!(
        poll_until(|| recorder
            .views()
            .last()
            .is_some_and(|view| view.revision > initial_revision)),
        "a revision newer than the initial snapshot {initial_revision} reaches the listener"
    );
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
    service.open_demo().expect("open");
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
    // The cached revision and the service still hold the baseline until the
    // released delivery returns and the queued revision is published, so the
    // two are equal on the baseline itself. Wait for a revision strictly newer
    // than it before checking the order it reached the listener in.
    assert!(
        poll_until(|| recorder
            .views
            .lock()
            .expect("the recorder is never poisoned")
            .last()
            .is_some_and(|view| view.revision > baseline.revision)),
        "a revision newer than the held baseline {} reaches the listener before the timeout",
        baseline.revision
    );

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
    service.open_demo().expect("open");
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
    let reopening = std::thread::spawn(move || reopening_service.open_demo());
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

#[test]
fn unsubscribing_from_the_listener_callback_completes_and_a_new_registration_receives_revisions() {
    let service = ModularSessionService::new();
    service.open_demo().expect("open");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));

    let (listener, released) = UnsubscribingListener::new();
    listener.subscribe(&service);
    let current = service.current_view();
    service
        .cycle_sound_mode()
        .expect("the cycle runs while the listener releases its registration");
    released
        .recv_timeout(READY_TIMEOUT)
        .expect("releasing the subscription from the listener callback completes");

    // The released registration receives nothing more, including the restore
    // revision of the cycle that is still running.
    let delivered = listener.views().len();
    service
        .cycle_sound_mode()
        .expect("another cycle runs without a registration");
    assert!(poll_until(
        || service.current_view().revision > current.revision
    ));
    assert_eq!(
        listener.views().len(),
        delivered,
        "a released registration receives no later revision"
    );

    // A subsequent registration receives the cached revision and then fresh
    // ones, so the callback did not leave the bridge with a stuck delivery lock.
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());
    let initial = recorder.views();
    assert_eq!(
        initial.len(),
        1,
        "the new registration delivers its initial snapshot before subscribe returns"
    );
    service
        .cycle_sound_mode()
        .expect("a cycle for the new registration");
    let fresher = wait_for(
        &updates,
        |view| view.revision > initial[0].revision,
        READY_TIMEOUT,
    );
    assert!(matches!(
        fresher.connection,
        ModularConnection::Ready { .. }
    ));

    subscription.unsubscribe();
    service.close_session().expect("close");
}

#[test]
fn explicit_close_cancels_the_accepted_cycle_before_its_restore_write() {
    let (provider, gate) = GatedReadProvider::new();
    let service = Arc::new(ModularSessionService::new());
    service
        .open_with(provider, virtual_a3954_target())
        .expect("the gated session opens");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());
    let baseline = service.current_view();

    // The confirmation response of the change write is parked by the provider
    // before it can be read, so the accepted cycle is blocked inside its first
    // write when the explicit close starts.
    let cycling_service = Arc::clone(&service);
    let cycle = std::thread::spawn(move || cycling_service.cycle_sound_mode());
    assert!(
        poll_until(|| gate.mode_writes() == 1),
        "the accepted cycle sends its mode-change frame"
    );

    let closing_service = Arc::clone(&service);
    let (closed, close_result) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = closed.send(closing_service.close_session());
    });
    let close_result = close_result
        .recv_timeout(READY_TIMEOUT)
        .expect("an explicit close ends the queue instead of waiting for the held confirmation");
    close_result.expect("the explicit close is clean");

    // The first write is the only sound-mode frame that crossed the transport:
    // the cancelled cycle reports a typed outcome instead of restoring the mode.
    assert_eq!(
        gate.mode_writes(),
        1,
        "the cancelled cycle sends no restore mode write after the explicit close"
    );
    let cycle = cycle
        .join()
        .expect("the accepted cycle thread joins")
        .expect("the accepted cycle reports its typed results");
    assert_eq!(
        cycle.restored,
        ModularWriteResult::Rejected {
            reason: ModularRejection::Closed
        },
        "the restore after the close is a typed rejection, not a frame"
    );
    assert!(
        matches!(
            cycle.changed,
            ModularWriteResult::Failed {
                failure: ModularCommandFailure::ConfirmationInterrupted {
                    failure: ModularSessionFailure::Closed
                }
            }
        ),
        "the unconfirmed change reports the interrupted confirmation: {:?}",
        cycle.changed
    );
    gate.release();

    // The final revision reaches the registered listener before the close
    // releases it, and the closed service keeps exactly the one session it
    // opened.
    let closed_view = wait_for(
        &updates,
        |view| matches!(view.connection, ModularConnection::Closed),
        READY_TIMEOUT,
    );
    assert!(closed_view.revision > baseline.revision);
    assert!(!service.is_open());
    assert!(matches!(
        service.current_view().connection,
        ModularConnection::Closed
    ));

    // Reopening starts from scratch: the close released the old registration,
    // so a new session publishes to a new registration.
    let delivered_before_reopen = recorder.views().len();
    service
        .open_demo()
        .expect("reopening starts a fresh session");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));
    let (fresh, fresh_updates) = Recorder::new();
    let fresh_subscription = service.subscribe(fresh.clone());
    let fresh_initial = fresh.views();
    assert_eq!(fresh_initial.len(), 1);
    service
        .cycle_sound_mode()
        .expect("the reopened session writes");
    wait_for(
        &fresh_updates,
        |view| view.revision > fresh_initial[0].revision,
        READY_TIMEOUT,
    );
    assert_eq!(
        recorder.views().len(),
        delivered_before_reopen,
        "the close released the previous registration"
    );
    fresh_subscription.unsubscribe();
    subscription.unsubscribe();
    service.close_session().expect("close");
}

#[test]
fn unsubscribing_during_an_accepted_cycle_lets_the_cycle_finish() {
    let (provider, gate) = GatedReadProvider::new();
    let service = Arc::new(ModularSessionService::new());
    service
        .open_with(provider, virtual_a3954_target())
        .expect("the gated session opens");
    assert!(poll_until(|| matches!(
        service.current_view().connection,
        ModularConnection::Ready { .. }
    )));
    let (recorder, _updates) = Recorder::new();
    let subscription = service.subscribe(recorder);

    // Leaving the screen only releases the registration: the accepted cycle is
    // still running and finishes both of its writes.
    let cycling_service = Arc::clone(&service);
    let cycling = std::thread::spawn(move || cycling_service.cycle_sound_mode());
    assert!(poll_until(|| gate.mode_writes() == 1));
    subscription.unsubscribe();
    gate.release();
    let cycle = cycling
        .join()
        .expect("the accepted cycle thread joins")
        .expect("the accepted cycle runs to completion");
    assert!(
        matches!(cycle.changed, ModularWriteResult::Applied { .. }),
        "the change is confirmed: {:?}",
        cycle.changed
    );
    assert!(
        matches!(cycle.restored, ModularWriteResult::Applied { .. }),
        "the restore is confirmed: {:?}",
        cycle.restored
    );
    assert_eq!(
        gate.mode_writes(),
        2,
        "a screen leave does not cancel the accepted change and restore"
    );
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

/// A provider that parks inbound frames after the mode-change write.
///
/// Inbound bytes are read from the virtual device at once and then parked, so a
/// write that the device has already answered stays unconfirmed without any
/// timing assumption. Parking starts before the mode-change write itself is
/// handed to the transport, so the read-back request that follows it can never
/// receive its confirmation before the test releases the gate. The provider also
/// counts sound-mode writes that actually crossed the transport, which lets a
/// test prove that no restore frame was sent.
struct GatedReadProvider {
    gate: Arc<ReadGate>,
}

struct ReadGate {
    paused: AtomicBool,
    park_mode_writes: AtomicBool,
    permits: Semaphore,
    mode_writes: AtomicUsize,
}

impl ReadGate {
    fn new() -> Self {
        Self {
            paused: AtomicBool::new(false),
            park_mode_writes: AtomicBool::new(true),
            permits: Semaphore::new(0),
            mode_writes: AtomicUsize::new(0),
        }
    }

    /// Lets one parked inbound frame through and stops parking mode writes.
    fn release(&self) {
        self.park_mode_writes.store(false, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
        self.permits.add_permits(1);
    }

    fn mode_writes(&self) -> usize {
        self.mode_writes.load(Ordering::SeqCst)
    }

    async fn wait_if_paused(&self) {
        if !self.paused.load(Ordering::SeqCst) {
            return;
        }
        let permit = self
            .permits
            .acquire()
            .await
            .expect("the test keeps the gate open");
        permit.forget();
    }
}

impl GatedReadProvider {
    fn new() -> (Self, Arc<ReadGate>) {
        let gate = Arc::new(ReadGate::new());
        (
            Self {
                gate: Arc::clone(&gate),
            },
            gate,
        )
    }
}

#[async_trait]
impl TransportProvider for GatedReadProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = VirtualSoundcoreDevice.connect(target).await?;
        Ok(Box::new(GatedReadLink {
            inner: link,
            gate: Arc::clone(&self.gate),
        }))
    }
}

struct GatedReadLink {
    inner: Box<dyn TransportLink>,
    gate: Arc<ReadGate>,
}

impl TransportLink for GatedReadLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(GatedReadTx {
                inner: tx,
                gate: Arc::clone(&self.gate),
            }),
            Box::new(GatedReadRx {
                inner: rx,
                gate: self.gate,
            }),
        )
    }
}

struct GatedReadTx {
    inner: Box<dyn LinkTx>,
    gate: Arc<ReadGate>,
}

#[async_trait]
impl LinkTx for GatedReadTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        // The command follows the five-byte frame prefix. Only a sound-mode
        // write counts; the read-back request of the same operation is a read.
        let is_mode_write = data.get(5..7) == Some(SOUND_MODE_COMMAND.as_slice());
        if is_mode_write && self.gate.park_mode_writes.load(Ordering::SeqCst) {
            // Park before the device answer exists, so every later inbound frame
            // of this cycle stays unconfirmed until the test releases it. A read
            // request that follows cannot receive its state response either.
            self.gate.paused.store(true, Ordering::SeqCst);
        }
        let result = self.inner.send(data).await;
        if is_mode_write && result.is_ok() {
            self.gate.mode_writes.fetch_add(1, Ordering::SeqCst);
        }
        result
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

struct GatedReadRx {
    inner: Box<dyn LinkRx>,
    gate: Arc<ReadGate>,
}

#[async_trait]
impl LinkRx for GatedReadRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        let data = self.inner.recv().await?;
        self.gate.wait_if_paused().await;
        Ok(data)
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

#[test]
fn the_ready_snapshot_carries_the_core_setting_projection() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());

    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let snapshot = ready_snapshot(&ready);
    assert_eq!(snapshot.mode_availability, ModularAvailability::Available);
    // The options are the public core constants; the adapter names no position
    // of its own, so transparency has no writable option.
    assert_eq!(
        snapshot.mode_options,
        vec![
            ModularSoundModeSetting {
                mode: ModularSoundMode::Normal,
                position: 6,
            },
            ModularSoundModeSetting {
                mode: ModularSoundMode::NoiseCanceling,
                position: 11,
            },
        ]
    );

    let equalizer = snapshot
        .equalizer
        .expect("the confirmed A3954 state reports an equalizer curve");
    assert_eq!(equalizer.gains_tenths.len(), 10);
    assert_eq!(equalizer.min_gain_tenths, -120);
    assert_eq!(equalizer.max_gain_tenths, 134);
    assert_eq!(equalizer.availability, ModularAvailability::Available);

    let ldac = snapshot
        .ldac
        .expect("the confirmed A3954 state reports LDAC");
    assert_eq!(ldac.availability, ModularAvailability::Available);

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_submitted_sound_mode_is_confirmed_by_a_fresh_read_back() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());

    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    assert_eq!(
        ready_snapshot(&ready).mode,
        Some(ModularSoundMode::NoiseCanceling)
    );

    let result = service
        .set_sound_mode(ModularSoundModeSetting {
            mode: ModularSoundMode::Normal,
            position: 6,
        })
        .expect("the write runs through the session");
    let ModularWriteResult::Applied { snapshot } = result else {
        panic!("the mode change should be confirmed by a fresh state response: {result:?}");
    };
    assert_eq!(snapshot.mode, Some(ModularSoundMode::Normal));
    assert_eq!(snapshot.mode_position, Some(6));

    let confirmed = wait_for(
        &updates,
        |view| {
            matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.mode == Some(ModularSoundMode::Normal)
                        && snapshot.mode_position == Some(6)
            )
        },
        READY_TIMEOUT,
    );
    assert!(confirmed.revision >= ready.revision);

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_quick_preset_reports_the_curve_the_session_confirmed() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());

    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let original = ready_snapshot(&ready);
    let original_equalizer = original
        .equalizer
        .expect("the confirmed A3954 state reports an equalizer curve");
    let requested_curve = ModularEqualizerWrite {
        preset_id: original_equalizer.preset_id,
        gains_tenths: original_equalizer.gains_tenths.clone(),
    };
    let result = service
        .apply_quick_preset(ModularQuickPreset {
            sound_mode: Some(ModularSoundModeSetting {
                mode: ModularSoundMode::Normal,
                position: 6,
            }),
            equalizer: Some(requested_curve),
        })
        .expect("the quick preset runs through the session");
    let ModularWriteResult::Applied { snapshot } = result else {
        panic!("the quick preset should be confirmed by a fresh state response: {result:?}");
    };
    assert_eq!(snapshot.mode, Some(ModularSoundMode::Normal));
    assert_eq!(snapshot.mode_position, Some(6));
    let confirmed_curve = snapshot
        .equalizer
        .expect("the confirmed state still reports the curve");
    assert_eq!(confirmed_curve.preset_id, original_equalizer.preset_id);
    assert_eq!(
        confirmed_curve.gains_tenths,
        original_equalizer.gains_tenths
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn an_ldac_write_is_confirmed_by_the_fresh_state() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());

    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let reported = ready_snapshot(&ready)
        .ldac
        .expect("the confirmed A3954 state reports LDAC")
        .enabled;

    let result = service
        .set_ldac(!reported)
        .expect("the LDAC write runs through the session");
    let ModularWriteResult::Applied { snapshot } = result else {
        panic!("the LDAC write should be confirmed by a fresh state response: {result:?}");
    };
    assert_eq!(
        snapshot.ldac.expect("the state still reports LDAC").enabled,
        !reported
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_request_outside_the_boundary_vocabulary_is_a_typed_rejection() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());

    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let _ready = wait_for_ready(&updates);

    let position = service
        .set_sound_mode(ModularSoundModeSetting {
            mode: ModularSoundMode::Normal,
            position: 300,
        })
        .expect("the rejection is a typed result, not a service error");
    assert_eq!(
        position,
        ModularWriteResult::Rejected {
            reason: ModularRejection::InvalidValue,
        }
    );

    let curve = service
        .apply_quick_preset(ModularQuickPreset {
            sound_mode: None,
            equalizer: Some(ModularEqualizerWrite {
                preset_id: 0xfefe,
                gains_tenths: vec![0; 3],
            }),
        })
        .expect("the rejection is a typed result, not a service error");
    assert_eq!(
        curve,
        ModularWriteResult::Rejected {
            reason: ModularRejection::InvalidValue,
        }
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

/// The projection and the session admission are one source of truth.
///
/// Every setting the projection offers as writable is accepted by the same
/// session, and a position the projection never offered is refused with the
/// session's typed result: the adapter translates the shared core predicates
/// and never rewrites a requested value into an accepted one.
#[test]
fn the_projection_and_the_session_admission_agree() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());

    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let snapshot = ready_snapshot(&ready);
    assert_eq!(snapshot.mode_availability, ModularAvailability::Available);
    for option in &snapshot.mode_options {
        let result = service
            .set_sound_mode(*option)
            .expect("an offered mode runs through the session");
        assert!(
            matches!(
                result,
                ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
            ),
            "a mode the projection offered must be admitted: {option:?} -> {result:?}"
        );
    }

    let equalizer = snapshot
        .equalizer
        .expect("the confirmed A3954 state reports an equalizer curve");
    assert_eq!(equalizer.availability, ModularAvailability::Available);
    let curve = service
        .apply_quick_preset(ModularQuickPreset {
            sound_mode: None,
            equalizer: Some(ModularEqualizerWrite {
                preset_id: equalizer.preset_id,
                gains_tenths: equalizer.gains_tenths,
            }),
        })
        .expect("the offered curve runs through the session");
    assert!(
        matches!(
            curve,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "a curve the projection offered must be admitted: {curve:?}"
    );

    let ldac = snapshot
        .ldac
        .expect("the confirmed A3954 state reports LDAC");
    assert_eq!(ldac.availability, ModularAvailability::Available);
    let ldac_result = service
        .set_ldac(!ldac.enabled)
        .expect("the offered LDAC value runs through the session");
    assert!(
        matches!(
            ldac_result,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "an LDAC value the projection offered must be admitted: {ldac_result:?}"
    );

    // The projection never offers normal at position 1: the shared core does not
    // name that position as writable, and the session's typed result says so
    // instead of the adapter silently rewriting the request.
    let refused = service
        .set_sound_mode(ModularSoundModeSetting {
            mode: ModularSoundMode::Normal,
            position: 1,
        })
        .expect("the refusal is a typed result, not a service error");
    match refused {
        ModularWriteResult::Rejected { .. } => {}
        ModularWriteResult::Failed {
            failure: super::types::ModularCommandFailure::Rejected { .. },
        } => {}
        other => panic!("a position the projection never offered must be refused: {other:?}"),
    }

    subscription.unsubscribe();
    let _ = service.close_session();
}

/// Opens a virtual model whose measured equalizer has fewer than the shared ten
/// bands and checks that the model's own projected curve is admitted by the same
/// session: the adapter pads the shared setting by the core's rule instead of
/// refusing a curve it just published.
fn assert_short_curve_round_trip(
    provider: impl TransportProvider + 'static,
    expected_bands: usize,
) {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());

    service
        .open_with(
            provider,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        )
        .expect("the virtual session opens");
    let ready = wait_for_ready(&updates);
    let snapshot = ready_snapshot(&ready);
    let equalizer = snapshot
        .equalizer
        .expect("the confirmed state reports an equalizer curve");
    assert_eq!(equalizer.gains_tenths.len(), expected_bands);
    if equalizer.availability != ModularAvailability::Available {
        // The confirmed state does not admit the write; the session must refuse
        // it with its typed result rather than apply a padded curve.
        let result = service
            .apply_quick_preset(ModularQuickPreset {
                sound_mode: None,
                equalizer: Some(ModularEqualizerWrite {
                    preset_id: equalizer.preset_id,
                    gains_tenths: equalizer.gains_tenths.clone(),
                }),
            })
            .expect("the refusal is a typed result");
        assert!(
            matches!(
                result,
                ModularWriteResult::Rejected { .. }
                    | ModularWriteResult::Failed {
                        failure: ModularCommandFailure::Rejected { .. },
                    }
            ),
            "a curve the projection does not admit must be refused: {result:?}"
        );
        subscription.unsubscribe();
        let _ = service.close_session();
        return;
    }
    let result = service
        .apply_quick_preset(ModularQuickPreset {
            sound_mode: None,
            equalizer: Some(ModularEqualizerWrite {
                preset_id: equalizer.preset_id,
                gains_tenths: equalizer.gains_tenths.clone(),
            }),
        })
        .expect("the projected curve runs through the session");
    assert!(
        matches!(
            result,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "the projection's own curve must be admitted: {result:?}"
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_nine_band_model_curve_is_admitted_by_its_own_projection() {
    assert_short_curve_round_trip(VirtualA3116, 9);
}

#[test]
fn an_eight_band_model_curve_is_admitted_by_its_own_projection() {
    assert_short_curve_round_trip(VirtualA3028, 8);
}

/// The types that reach logs and the foreign listener carry no device identifier.
#[test]
fn the_boundary_values_carry_no_device_identifier_for_logs() {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder.clone());
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let snapshot = ready_snapshot(&ready);
    let text = format!("{snapshot:?}");
    assert!(
        !contains_mac_address(&text),
        "the snapshot debug form must not carry a Bluetooth address: {text}"
    );
    assert!(!text.contains("DEMO0000000"));
    assert_eq!(snapshot.firmware.as_deref(), Some("04.29"));

    subscription.unsubscribe();
    let _ = service.close_session();
}

/// A refused repeat after a lost acknowledgement keeps its own typed boundary failure.
#[test]
fn an_ambiguous_acknowledgement_is_not_collapsed_into_unconfirmed() {
    let error = openscl4_session::CommandError::AcknowledgementAmbiguous {
        command: [0x12, 0x81],
    };
    let mapped = super::types::command_failure_with_readout(
        error,
        &openscq30_lib::client::catalog::Readout::default(),
    );
    assert_eq!(
        ModularCommandFailure::AcknowledgementAmbiguous,
        mapped,
        "the refused pre-frame repeat names the ambiguous acknowledgement"
    );
    assert_ne!(
        ModularCommandFailure::Unconfirmed,
        mapped,
        "the refusal must not collapse into a generic unconfirmed write"
    );
}

/// Whether the text contains an `xx:xx:xx:xx:xx:xx` address.
fn contains_mac_address(text: &str) -> bool {
    text.split(|character: char| !character.is_ascii_hexdigit() && character != ':')
        .any(|token| {
            let parts: Vec<&str> = token.split(':').collect();
            parts.len() == 6 && parts.iter().all(|part| part.len() == 2)
        })
}
