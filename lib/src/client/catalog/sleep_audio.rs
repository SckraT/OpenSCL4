//! The shared two-command sleep-audio write of the catalog.
//!
//! The catalog exposes the D1301 `autoSwitchOnceAsleep` choice as an enable
//! flag and a post-sleep action. The legacy handler writes the flag first, then
//! the action when the fresh confirmed state still reports a different one, and
//! only an acknowledgement of the whole choice (the refreshed enabled flag and
//! action) makes the write `Applied`. The CLI executor and the modular Android
//! bridge both drive this one orchestration; neither keeps a copy of the
//! partial or mismatch rules.

use openscl4_models::{DeviceState, PostSleepAudio, SleepAudio};
use openscl4_session::{
    CommandError, CommandOutcome, DispatchError, SessionCommand, SessionHandle,
};

/// A command failed at submission or after the session accepted it.
///
/// The CLI's `WriteFailure` and the Android boundary both map this shared
/// classification into their own client outcome.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CatalogWriteFailure {
    /// The session refused the command before it was accepted.
    #[error(transparent)]
    Dispatch(#[from] DispatchError),
    /// An accepted command failed or was refused before its write frame.
    #[error(transparent)]
    Command(#[from] CommandError),
}

/// Why the two-command sleep-audio write did not confirm the requested choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SleepAudioWriteError {
    /// The first (or only) step failed before the enable flag changed.
    Failed(CatalogWriteFailure),
    /// The enable flag was confirmed by fresh state, but the action command
    /// failed afterwards. `observed` is the last confirmed sleep-audio state.
    Partial {
        /// Last confirmed sleep-audio state after the flag step.
        observed: Option<SleepAudio>,
        /// Why the action command failed.
        cause: CatalogWriteFailure,
    },
    /// Both steps completed, but the fresh state does not carry the requested
    /// enabled flag and action.
    Mismatch {
        /// The requested post-sleep action, or none for `KeepAudio`.
        requested: Option<PostSleepAudio>,
        /// The sleep-audio state the device actually confirms.
        observed: Option<SleepAudio>,
    },
}

async fn dispatch_step(
    handle: &SessionHandle,
    command: SessionCommand,
) -> Result<CommandOutcome, CatalogWriteFailure> {
    let pending = handle
        .dispatch(command)
        .map_err(CatalogWriteFailure::Dispatch)?;
    pending
        .wait_with_admission()
        .await
        .map_err(CatalogWriteFailure::Command)
}

/// Re-reads the last confirmed state of the current connection.
///
/// The CLI executor's `refresh_state` reads the same `last_confirmed` snapshot:
/// after a lost link the last confirmed state remains the honest observation
/// of the partial write.
fn refresh_confirmed(handle: &SessionHandle, state: &mut DeviceState) {
    let view = handle.subscribe();
    let view = view.borrow();
    if let Some(confirmed) = view.last_confirmed {
        *state = confirmed;
    }
}

/// Runs the legacy two-command sleep-audio write through `handle`.
///
/// The returned `CommandOutcome` is `Applied` when at least one step changed
/// the confirmed state and both fields match the request; a write whose fresh
/// pre-read already carried the choice is `AlreadyInState`. `state` is refreshed
/// from the session's last confirmed snapshot after every step, as the CLI
/// executor needs for its reported state.
///
/// The error keeps the partial and mismatch cases distinct from a first-step
/// failure so neither client reports a partly confirmed choice as applied.
pub async fn write_sleep_audio(
    handle: &SessionHandle,
    state: &mut DeviceState,
    action: Option<PostSleepAudio>,
) -> Result<CommandOutcome, SleepAudioWriteError> {
    let enabled = action.is_some();
    let flag = match dispatch_step(handle, SessionCommand::SetAutoSwitchOnceAsleep(enabled)).await {
        Ok(outcome) => outcome,
        Err(cause) => return Err(SleepAudioWriteError::Failed(cause)),
    };
    let flag_changed = matches!(flag, CommandOutcome::Applied(_));
    let mut changed = matches!(
        flag,
        CommandOutcome::Applied(_) | CommandOutcome::Accepted(_)
    );
    refresh_confirmed(handle, state);
    if let Some(action) = action
        && state.sleep_audio.map(|audio| audio.action) != Some(action)
    {
        let result = dispatch_step(handle, SessionCommand::SetPostSleepAudio(action)).await;
        refresh_confirmed(handle, state);
        match result {
            Ok(outcome) => {
                changed |= matches!(
                    outcome,
                    CommandOutcome::Applied(_) | CommandOutcome::Accepted(_)
                );
            }
            Err(cause) => {
                return Err(if flag_changed {
                    SleepAudioWriteError::Partial {
                        observed: state.sleep_audio,
                        cause,
                    }
                } else {
                    SleepAudioWriteError::Failed(cause)
                });
            }
        }
    }
    if !state.sleep_audio.is_some_and(|audio| {
        audio.enabled == Some(enabled) && action.is_none_or(|action| audio.action == action)
    }) {
        return Err(SleepAudioWriteError::Mismatch {
            requested: action,
            observed: state.sleep_audio,
        });
    }
    Ok(if changed {
        CommandOutcome::Applied(*state)
    } else {
        CommandOutcome::AlreadyInState(*state)
    })
}
