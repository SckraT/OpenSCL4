//! Shared session-command submission and typed results for the window.
//!
//! The audio and device-settings bindings own different actions and different per-area state, but they end a
//! command the same way: the session admits it against a connection generation, the accepted command completes
//! on a confirmed snapshot revision, and the typed result is shown on the card. That shared contract lives here,
//! so a change to the session API (`dispatch_in_generation`, `wait_with_revision`, the command outcome and error
//! types) happens in one place instead of in every binding.

use std::sync::Arc;

use openscl4_session::{
    CommandError, CommandOutcome, DeviceState, DispatchError, SessionCommand, SessionHandle,
};

use super::{Dispatch, Event};

/// The typed end of one submitted action.
pub(super) enum End {
    /// The session accepted the command and returned its eventual outcome.
    // The outcome carries the confirmed snapshot every caller needs; a box keeps the event channel small.
    Outcome(Box<CommandOutcome>),
    /// The accepted command could not be confirmed.
    Command(CommandError),
    /// A later step of a multi-step command was refused before transmission, so its earlier steps stay as the
    /// device confirmed them.
    Dispatch(DispatchError),
}

/// The completion of one accepted command.
pub(super) struct Finished {
    pub(super) generation: u64,
    /// The confirmed snapshot revision the session had when the command completed. A view newer than this one
    /// carries a fresher confirmed state than the snapshot the command's outcome carries.
    pub(super) snapshot_revision: u64,
    pub(super) end: End,
}

/// Enqueues one command for the connection generation the card shows and watches it on the runtime.
///
/// The caller sets its own busy/operation state before calling this; the returned task only waits for the typed
/// completion and hands it to `finished`, which builds the binding's event. The session's own admission decides
/// whether the command is accepted; a refused submission is returned as its typed [`DispatchError`] and no task
/// is started.
pub(super) fn submit(
    handle: &SessionHandle,
    generation: u64,
    command: SessionCommand,
    runtime: &tokio::runtime::Handle,
    dispatch: &Dispatch,
    finished: impl FnOnce(Finished) -> Event + Send + 'static,
) -> Result<tokio::task::JoinHandle<()>, DispatchError> {
    let pending = handle.dispatch_in_generation(command, generation)?;
    let dispatch = Arc::clone(dispatch);
    Ok(runtime.spawn(async move {
        let (result, snapshot_revision) = pending.wait_with_admission_and_revision().await;
        let end = match result {
            Ok(outcome) => End::Outcome(Box::new(outcome)),
            Err(error) => End::Command(error),
        };
        dispatch(finished(Finished {
            generation,
            snapshot_revision,
            end,
        }));
    }))
}

/// The confirmed snapshot a typed command completion carries, including the prefix a partial
/// quick preset or an interrupted preset confirmed before its failing field.
pub(super) fn confirmed_state(end: &End) -> Option<DeviceState> {
    match end {
        End::Outcome(outcome) => match outcome.as_ref() {
            CommandOutcome::Applied(state)
            | CommandOutcome::AlreadyInState(state)
            | CommandOutcome::Accepted(state) => Some(*state),
            _ => None,
        },
        End::Command(
            CommandError::PresetMismatch { confirmed, .. }
            | CommandError::PresetInterrupted { confirmed, .. },
        ) => Some(**confirmed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The second step of a multi-step command can be refused synchronously when the connection generation it was
    /// admitted for is no longer shown. The window must report a typed rejection, not an unconfirmed write: no
    /// frame of the refused step was sent, and the first step's confirmed value stays what the state reports.
    #[test]
    fn a_later_step_refused_before_transmission_is_a_typed_rejection() {
        use crate::bindings::banner::{FailureTone, tone_of_dispatch_error};

        let error = DispatchError::NotReady;
        assert_eq!(tone_of_dispatch_error(&error), FailureTone::Refused);
        assert!(confirmed_state(&End::Dispatch(error)).is_none());
    }

    /// A command whose model admission refuses the write after it was queued keeps that typed
    /// refusal instead of degrading to an unconfirmed write: no frame may have reached the device,
    /// so the banner says the previous value was kept and the tray can report the real failure.
    #[test]
    fn a_command_refused_before_write_keeps_its_admission_distinction() {
        use crate::bindings::banner::{FailureTone, tone_of_outcome};
        use openscl4_models::ModelError;

        let refused = CommandError::RejectedBeforeWrite(ModelError::EqualizerUnavailable);
        assert!(confirmed_state(&End::Command(refused.clone())).is_none());
        assert_eq!(
            Some(FailureTone::Refused),
            tone_of_outcome(&Err(refused)),
            "a refusal before transmission must not be shown as an unconfirmed write"
        );
        assert_eq!(
            Some(FailureTone::Unconfirmed),
            tone_of_outcome(&Err(CommandError::Model(ModelError::EqualizerUnavailable))),
            "a model error without the pre-write admission distinction stays conservative"
        );
    }

    /// A partial preset or an interrupted preset is a typed command error, but it still carries the
    /// confirmed snapshot of every field before the failing one. This requires revalidation before Retry.
    #[test]
    fn partial_preset_command_errors_carry_their_confirmed_state() {
        use crate::bindings::test_fixtures::a3954_state;
        use openscl4_models::{SoundMode, SoundModeSetting};
        use openscl4_session::{PresetFieldMismatch, SessionError};

        let state = a3954_state();
        let requested = SoundModeSetting {
            mode: SoundMode::Normal,
            position: 6,
        };
        let observed = SoundModeSetting {
            mode: SoundMode::NoiseCanceling,
            position: 9,
        };
        let mismatch = CommandError::PresetMismatch {
            field: PresetFieldMismatch::SoundMode {
                requested,
                observed,
            },
            confirmed: Box::new(state),
        };
        assert_eq!(
            Some(state),
            confirmed_state(&End::Command(mismatch)),
            "a preset mismatch exposes the snapshot confirmed before its failing field"
        );
        let interrupted = CommandError::PresetInterrupted {
            error: SessionError::Closed,
            may_have_written: false,
            confirmed: Box::new(state),
        };
        assert_eq!(
            Some(state),
            confirmed_state(&End::Command(interrupted)),
            "an interrupted preset exposes its last confirmed prefix snapshot"
        );
        assert_eq!(
            None,
            confirmed_state(&End::Command(CommandError::Disconnected)),
            "a disconnected command confirms no state"
        );
    }

    /// The shared submit path itself must keep a command's pre-write admission error from the
    /// real session. A sleep command queued on a model without the D1301 sleep capability is
    /// refused after admission, before any write frame; `submit` must deliver that
    /// `RejectedBeforeWrite`, not the collapsed model error a plain revision wait would hand on.
    #[test]
    fn submit_preserves_the_sessions_pre_write_admission_refusal() {
        use openscl4_models::{ModelError, PostSleepAudio};
        use openscl4_session::{ConnectionState, ReconnectPolicy, SessionRunner};
        use openscl4_transport::{ConnectTarget, RedactedMac};
        use openscl4_transport_mock::VirtualA3062;

        let runtime = crate::bindings::build_runtime().expect("the session runtime");
        let (handle, generation) = runtime.block_on(async {
            let handle = SessionRunner::start_with_policy(
                VirtualA3062,
                ConnectTarget {
                    mac: RedactedMac::from_octets([0; 6]),
                    service: None,
                },
                ReconnectPolicy::External,
            );
            let mut views = handle.subscribe();
            let generation = loop {
                let current = views.borrow_and_update().clone();
                if matches!(current.connection, ConnectionState::Ready(_)) {
                    break current.generation;
                }
                views.changed().await.expect("the session remains open");
            };
            (handle, generation)
        });
        let (sender, receiver) = std::sync::mpsc::channel();
        let dispatch: Dispatch = Arc::new(|_| {});
        let _task = submit(
            &handle,
            generation,
            SessionCommand::SetPostSleepAudio(PostSleepAudio::Pause),
            runtime.handle(),
            &dispatch,
            move |finished| {
                sender
                    .send((finished.generation, finished.end))
                    .expect("the test receives the typed end");
                Event::Cancelled
            },
        )
        .expect("the session queues the sleep command");
        let (completed_generation, end) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the typed end arrives");
        assert_eq!(generation, completed_generation);
        assert!(
            matches!(
                end,
                End::Command(CommandError::RejectedBeforeWrite(
                    ModelError::InvalidSleepSettingWrite
                ))
            ),
            "submit collapsed the pre-write admission refusal"
        );
        runtime.block_on(handle.close()).expect("close the session");
    }
}
