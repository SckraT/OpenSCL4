#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openscl4_session::{
        CommandOutcome, ConnectionState, SessionCommand, SessionHandle, SessionRunner, SoundMode,
        SoundModeSetting,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac, TransportProvider};
    use openscl4_transport_mock::{VirtualA3062, VirtualSoundcoreDevice};
    use tokio::time::Instant;

    #[tokio::test(start_paused = true)]
    async fn sound_mode_revision_tracks_skipped_positions_but_not_unrelated_settings() {
        let handle = start(VirtualSoundcoreDevice);
        let initial = handle.confirmed_view().await.unwrap();
        let original = initial.last_confirmed.unwrap();
        let start = original.sound_mode_setting().unwrap();
        assert_eq!(11, start.position);
        // Both writes finish before the reader takes its next snapshot.
        let away = handle
            .dispatch(SessionCommand::SetSoundMode(SoundModeSetting {
                position: 10,
                ..start
            }))
            .unwrap();
        let back = handle
            .dispatch(SessionCommand::SetSoundMode(start))
            .unwrap();
        let (away, first) = away.wait_with_revision().await;
        let (back, second) = back.wait_with_revision().await;
        away.unwrap();
        back.unwrap();
        let restored = handle.latest_view();
        assert_eq!(
            Some(start),
            restored.last_confirmed.unwrap().sound_mode_setting()
        );
        assert!(first > initial.revision && second > first);
        assert_eq!(second, restored.sound_mode_revision);

        handle
            .dispatch(SessionCommand::SetWearingDetection(
                !original.wearing_detection.unwrap(),
            ))
            .unwrap()
            .wait()
            .await
            .unwrap();
        let other = handle.latest_view();
        assert!(other.revision > restored.revision);
        assert_eq!(restored.sound_mode_revision, other.sound_mode_revision);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn completes_queued_writes_in_order_with_separate_confirmations() {
        let handle = start(VirtualSoundcoreDevice);
        let original = mode(&handle).await;
        let change = handle
            .dispatch(SessionCommand::SetSoundMode(SoundModeSetting::NORMAL))
            .expect("queue change");
        let restore = handle
            .dispatch(SessionCommand::SetSoundMode(original))
            .expect("queue restore");
        assert_ne!(change.id(), restore.id());

        let CommandOutcome::Applied(changed) = change.wait().await.expect("confirm change") else {
            panic!("expected a confirmed state");
        };
        assert_eq!(changed.sound_mode_setting(), Some(SoundModeSetting::NORMAL));
        let CommandOutcome::Applied(restored) = restore.wait().await.expect("confirm restore")
        else {
            panic!("expected a confirmed state");
        };
        assert_eq!(restored.sound_mode_setting(), Some(original));
        assert_eq!(mode(&handle).await, original);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_applied_mode_by_read_back_when_ack_is_missing() {
        let handle = start(VirtualSoundcoreDevice::without_sound_mode_ack());
        let original = mode(&handle).await;
        assert_ne!(original, SoundModeSetting::NORMAL);
        let dispatched_at = Instant::now();
        let change = handle
            .dispatch(SessionCommand::SetSoundMode(SoundModeSetting::NORMAL))
            .expect("queue change");

        let CommandOutcome::Applied(changed) = change.wait().await.expect("confirm without ACK")
        else {
            panic!("expected a confirmed state");
        };
        assert!(dispatched_at.elapsed() >= Duration::from_millis(1500));
        assert_eq!(changed.sound_mode_setting(), Some(SoundModeSetting::NORMAL));
        assert_eq!(mode(&handle).await, SoundModeSetting::NORMAL);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3062_transparency_from_the_captured_state() {
        let handle = start(VirtualA3062);
        let confirmed = handle.confirmed_view().await.expect("initial A3062 state");
        assert!(
            matches!(confirmed.connection, ConnectionState::Ready(state) if state.sound_mode == Some(SoundMode::Normal))
        );

        let change = handle
            .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Transparency))
            .expect("queue transparency");
        let CommandOutcome::Applied(changed) = change.wait().await.expect("confirm transparency")
        else {
            panic!("expected a confirmed state");
        };
        assert_eq!(changed.sound_mode, Some(SoundMode::Transparency));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_accepted_write_completes_without_a_state_subscriber() {
        let handle = start(VirtualSoundcoreDevice::without_sound_mode_ack());
        mode(&handle).await;
        let change = handle
            .dispatch(SessionCommand::SetSoundMode(SoundModeSetting::NORMAL))
            .expect("queue change");
        drop(handle);

        let CommandOutcome::Applied(changed) =
            change.wait().await.expect("confirm without subscriber")
        else {
            panic!("expected a confirmed state");
        };
        assert_eq!(changed.sound_mode_setting(), Some(SoundModeSetting::NORMAL));
    }

    fn start(provider: impl TransportProvider) -> SessionHandle {
        SessionRunner::start(
            provider,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        )
    }

    async fn mode(handle: &SessionHandle) -> SoundModeSetting {
        let view = handle.confirmed_view().await.expect("state snapshot");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed snapshot");
        };
        state.sound_mode_setting().expect("A3954 scale position")
    }
}
