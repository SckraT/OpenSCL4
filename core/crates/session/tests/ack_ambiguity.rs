//! Stale empty acknowledgements at the public session seam.
//!
//! An empty ACK carries no request ID, so a late frame for a timed-out
//! write-only action must never confirm a later action sharing its opcode.
//! These tests hold only the `12 81` ACK while every other reply, including
//! the next action's state pre-read, keeps flowing on virtual time.

#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/gated_p40i.rs"]
mod gated_p40i;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openscl4_models::{ImmersiveExperience, SoundMode};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, IoStage,
        PendingCommand, ReconnectPolicy, SessionCommand, SessionError, SessionHandle,
        SessionRunner,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::gated_p40i::{GatedP40i, IMMERSIVE_EXPERIENCE_COMMAND};

    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];

    fn movie() -> SessionCommand {
        SessionCommand::SetImmersiveExperience(ImmersiveExperience::MovieMode)
    }

    fn gaming() -> SessionCommand {
        SessionCommand::SetImmersiveExperience(ImmersiveExperience::GamingMode)
    }

    fn unconfirmed() -> CommandError {
        CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))
    }

    fn ambiguous() -> CommandError {
        CommandError::AcknowledgementAmbiguous {
            command: IMMERSIVE_EXPERIENCE_COMMAND,
        }
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(Duration::from_secs(3), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    async fn wait(pending: PendingCommand) -> CommandResult {
        tokio::time::timeout(Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
    }

    async fn confirmed_state(handle: &SessionHandle) -> DeviceState {
        let view = handle.confirmed_view().await.expect("confirmed view");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected the confirmed link to stay ready");
        };
        state
    }

    /// The original TDD reproduction: hold only the first `12 81` ACK, let
    /// MovieMode time out, start GamingMode, withhold GamingMode's own ACK and
    /// deliver only the saved first ACK while the second action waits.
    #[tokio::test(start_paused = true)]
    async fn a_late_p40i_ack_does_not_confirm_the_next_different_action() {
        let provider = GatedP40i::new();
        provider.hold_immersive_acks(true);
        let handle = SessionRunner::start(provider.clone(), target());
        let baseline = ready(&handle).await;

        let first = handle.dispatch(movie()).expect("queue movie mode");
        assert_eq!(
            wait(first).await,
            Err(unconfirmed()),
            "the first action's ACK is held past the confirmation deadline"
        );
        assert_eq!(provider.held_acks().len(), 1);
        assert_eq!(provider.immersive_sends(), vec![vec![0x02]]);

        let pre_reads = provider.command_sends(STATE_COMMAND);
        let second = handle.dispatch(gaming()).expect("queue gaming mode");
        // Let the second action finish its fresh pre-read and either send its
        // write or be refused, without advancing to its ACK deadline. Its own
        // ACK, if one is produced, stays captured by the gate.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            provider.command_sends(STATE_COMMAND) > pre_reads,
            "the fresh pre-read is delivered while the first ACK is still held"
        );

        provider.deliver_first_held_ack();
        let second_result = wait(second).await;
        assert_eq!(
            second_result,
            Err(ambiguous()),
            "the saved first ACK must not be accepted for a later action"
        );
        assert_eq!(
            provider.immersive_sends(),
            vec![vec![0x02]],
            "the refused action sends no write frame"
        );
        assert_eq!(
            confirmed_state(&handle).await,
            baseline,
            "the actual immersive experience remains unknown"
        );
        handle.close().await.expect("close virtual link");
    }

    /// An explicit retry after the timeout is refused before its write frame,
    /// the session never replays the action on its own, and the late ACK
    /// leaves the confirmed snapshot unchanged.
    #[tokio::test(start_paused = true)]
    async fn an_explicit_retry_after_a_lost_p40i_ack_is_refused_without_another_write() {
        let provider = GatedP40i::new();
        provider.hold_immersive_acks(true);
        let handle = SessionRunner::start(provider.clone(), target());
        let baseline = ready(&handle).await;

        assert_eq!(
            wait(handle.dispatch(movie()).expect("queue movie mode")).await,
            Err(unconfirmed())
        );
        // Advancing well past the deadline must not produce an automatic repeat.
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(provider.immersive_sends(), vec![vec![0x02]]);

        let retry = handle.dispatch(movie()).expect("retry movie mode");
        tokio::time::sleep(Duration::from_millis(100)).await;
        provider.deliver_first_held_ack();
        assert_eq!(
            wait(retry).await,
            Err(ambiguous()),
            "a repeated value shares the same unattributed acknowledgement"
        );
        assert_eq!(
            provider.immersive_sends(),
            vec![vec![0x02]],
            "only the first attempt reached the device"
        );
        assert_eq!(confirmed_state(&handle).await, baseline);
        handle.close().await.expect("close virtual link");
    }

    /// Two actions queued before the first timeout: the first is unconfirmed,
    /// the second is refused before its write, a queued unrelated command still
    /// runs, and a later retry keeps the ambiguity.
    #[tokio::test(start_paused = true)]
    async fn two_queued_p40i_actions_do_not_write_twice_and_the_queue_continues() {
        let provider = GatedP40i::new();
        provider.hold_immersive_acks(true);
        let handle = SessionRunner::start(provider.clone(), target());
        let baseline = ready(&handle).await;

        let first = handle.dispatch(movie()).expect("queue movie mode");
        let second = handle.dispatch(gaming()).expect("queue gaming mode");
        let third = handle
            .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
            .expect("queue an unrelated sound-mode change");

        assert_eq!(wait(first).await, Err(unconfirmed()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        provider.deliver_first_held_ack();
        assert_eq!(wait(second).await, Err(ambiguous()));

        let CommandOutcome::Applied(state) = wait(third).await.expect("the queued sound mode")
        else {
            panic!("the unrelated queued command must be applied from read-back");
        };
        assert_eq!(state.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(provider.immersive_sends(), vec![vec![0x02]]);
        assert_eq!(
            provider.command_sends(SOUND_MODE_COMMAND),
            1,
            "the unrelated write is not blocked by the ambiguous opcode"
        );

        // The unrelated success does not clear the ambiguity of `12 81`.
        let retry = handle
            .dispatch(movie())
            .expect("retry movie after the unrelated write");
        tokio::time::sleep(Duration::from_millis(100)).await;
        provider.deliver_first_held_ack();
        assert_eq!(wait(retry).await, Err(ambiguous()));
        assert_eq!(provider.immersive_sends(), vec![vec![0x02]]);
        let current = confirmed_state(&handle).await;
        assert_eq!(current.sound_mode, Some(SoundMode::Transparency));
        assert_ne!(
            current, baseline,
            "the unrelated confirmed change is preserved, not reverted by the stale ACK"
        );
        handle.close().await.expect("close virtual link");
    }

    /// An unrelated opcode keeps working after the timeout, and delivering the
    /// saved late ACK while idle leaves its confirmed state unchanged.
    #[tokio::test(start_paused = true)]
    async fn an_unrelated_p40i_opcode_works_and_the_late_ack_changes_nothing() {
        let provider = GatedP40i::new();
        provider.hold_immersive_acks(true);
        let handle = SessionRunner::start(provider.clone(), target());
        let baseline = ready(&handle).await;
        assert_eq!(baseline.sound_mode, Some(SoundMode::NoiseCanceling));

        assert_eq!(
            wait(handle.dispatch(movie()).expect("queue movie mode")).await,
            Err(unconfirmed())
        );
        let unrelated = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
                .expect("queue transparency"),
        )
        .await
        .expect("confirm transparency");
        let CommandOutcome::Applied(applied) = unrelated else {
            panic!("a readable sound mode is applied from read-back");
        };
        assert_eq!(applied.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(provider.command_sends(SOUND_MODE_COMMAND), 1);

        provider.deliver_first_held_ack();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(
            confirmed_state(&handle).await,
            applied,
            "the late ACK leaves the confirmed snapshot untouched"
        );
        assert_eq!(provider.immersive_sends(), vec![vec![0x02]]);
        handle.close().await.expect("close virtual link");
    }

    /// A new session has an empty ambiguity set and accepts its own ACK.
    #[tokio::test(start_paused = true)]
    async fn a_new_session_restores_p40i_immersive_acknowledgements() {
        let provider = GatedP40i::new();
        provider.hold_immersive_acks(true);
        let handle = SessionRunner::start(provider.clone(), target());
        ready(&handle).await;
        assert_eq!(
            wait(handle.dispatch(movie()).expect("queue movie mode")).await,
            Err(unconfirmed())
        );
        let second = handle.dispatch(gaming()).expect("queue gaming mode");
        tokio::time::sleep(Duration::from_millis(100)).await;
        provider.deliver_first_held_ack();
        assert_eq!(wait(second).await, Err(ambiguous()));
        handle.close().await.expect("close the old session");

        let fresh = GatedP40i::new();
        let handle = SessionRunner::start(fresh.clone(), target());
        let baseline = ready(&handle).await;
        assert_eq!(
            wait(handle.dispatch(movie()).expect("queue movie mode")).await,
            Ok(CommandOutcome::Accepted(baseline.clone())),
            "a new session accepts its own acknowledgement"
        );
        assert_eq!(fresh.immersive_sends(), vec![vec![0x02]]);
        assert_eq!(confirmed_state(&handle).await, baseline);
        handle.close().await.expect("close the new session");
    }

    /// The internal reconnect reopens the link in the same session; the new
    /// generation clears the ambiguity and its own ACK is accepted.
    #[tokio::test(start_paused = true)]
    async fn an_internal_reconnect_restores_p40i_immersive_acknowledgements() {
        let provider = GatedP40i::new();
        provider.hold_immersive_acks(true);
        let handle =
            SessionRunner::start_with_policy(provider.clone(), target(), ReconnectPolicy::Internal);
        let baseline = ready(&handle).await;
        let generation = handle.subscribe().borrow().generation;

        assert_eq!(
            wait(handle.dispatch(movie()).expect("queue movie mode")).await,
            Err(unconfirmed())
        );
        let second = handle.dispatch(gaming()).expect("queue gaming mode");
        tokio::time::sleep(Duration::from_millis(100)).await;
        provider.deliver_first_held_ack();
        assert_eq!(wait(second).await, Err(ambiguous()));

        // The new link carries its own acknowledgements; the old ones belong
        // to the lost connection and cannot arrive on it.
        provider.hold_immersive_acks(false);
        provider.fail_connection();
        let mut view = handle.subscribe();
        tokio::time::timeout(Duration::from_secs(5), async {
            view.wait_for(|view| {
                matches!(view.connection, ConnectionState::Ready(_)) && view.generation > generation
            })
            .await
        })
        .await
        .expect("reconnect deadline")
        .expect("reconnected view");
        assert_eq!(provider.connections(), 2);

        assert_eq!(
            wait(
                handle
                    .dispatch(movie())
                    .expect("queue movie after reconnect")
            )
            .await,
            Ok(CommandOutcome::Accepted(baseline.clone())),
            "the replacement generation accepts its own acknowledgement"
        );
        assert_eq!(
            provider.immersive_sends(),
            vec![vec![0x02], vec![0x02]],
            "one write before the reconnect and one on the new generation"
        );
        assert_eq!(confirmed_state(&handle).await, baseline);
        handle.close().await.expect("close the reconnected session");
    }

    /// Two actions in a row, each confirmed by its own ACK, stay accepted with
    /// the unchanged snapshot and are never replayed automatically.
    #[tokio::test(start_paused = true)]
    async fn two_sequential_p40i_actions_with_their_own_acks_are_accepted_once() {
        let provider = GatedP40i::new();
        let handle = SessionRunner::start(provider.clone(), target());
        let baseline = ready(&handle).await;

        assert_eq!(
            wait(handle.dispatch(movie()).expect("queue movie mode")).await,
            Ok(CommandOutcome::Accepted(baseline.clone()))
        );
        assert_eq!(
            wait(handle.dispatch(gaming()).expect("queue gaming mode")).await,
            Ok(CommandOutcome::Accepted(baseline.clone()))
        );
        assert_eq!(provider.immersive_sends(), vec![vec![0x02], vec![0x01]]);
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(
            provider.immersive_sends(),
            vec![vec![0x02], vec![0x01]],
            "an acknowledged action is not repeated automatically"
        );
        assert_eq!(confirmed_state(&handle).await, baseline);
        handle.close().await.expect("close virtual link");
    }
}
