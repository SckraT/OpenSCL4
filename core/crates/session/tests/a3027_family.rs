#![forbid(unsafe_code)]

//! Evidence notes for the A3027 (Life Q35) and A3030 (Life Tune Pro) pilot.
//!
//! The already-implemented operations keep their existing tests and their
//! fixed legacy bodies: ambient mode `06 81` in
//! `confirms_the_reference_mode_cycle_from_fresh_state_reads`, the eight-band
//! equalizer `02 81` in `confirms_the_eight_band_curve_from_the_state_read_back`
//! and the wearing-detection flag `01 81` in
//! `confirms_wearing_detection_from_the_state_read_back`. The noise-canceling
//! sub-mode change is the ordered legacy `SoundModesStateModifier` sequence
//! covered below; its frames are fixed bodies derived from the shared
//! `set_sound_modes.rs` builder and the reference state, because the legacy
//! modifier has no recorded capture and no physical A3027/A3030 run exists.

#[cfg(test)]
#[path = "support/recording.rs"]
mod recording;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use openscl4_models::{
        AmbientNoiseCancelingMode, AutoPowerOffSetting, EqualizerSetting, ModelDriver, ModelError,
        SoundMode, WEARING_DETECTION_COMMAND,
    };
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, PendingCommand,
        SessionCommand, SessionHandle,
    };
    use openscl4_transport::TransportProvider;
    use openscl4_transport_mock::{VirtualA3004, VirtualA3027, VirtualA3028, VirtualA3030};

    use crate::recording::{Recorder, request};

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];
    const REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0],
    };

    #[tokio::test(start_paused = true)]
    async fn reads_the_reference_state_for_each_public_code() {
        reference_state(VirtualA3027, ModelDriver::A3027).await;
        reference_state(VirtualA3030, ModelDriver::A3030).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_reference_mode_cycle_from_fresh_state_reads() {
        mode_cycle(VirtualA3027, ModelDriver::A3027).await;
        mode_cycle(VirtualA3030, ModelDriver::A3030).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_eight_band_curve_from_the_state_read_back() {
        let recorder = Recorder::new();
        let handle = recorder.start(VirtualA3027);
        assert_eq!(ready(&handle).await.equalizer, Some(REFERENCE_CURVE));

        let requested = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        handle
            .set_live_equalizer(requested)
            .expect("accept live curve");
        let applied = wait_for_equalizer(&handle, requested).await;
        assert_eq!(applied.equalizer, Some(requested));
        assert_eq!(
            recorder.bodies(EQUALIZER_COMMAND),
            vec![vec![
                0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
            ]],
            "the legacy eight-band signature body"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_wearing_detection_from_the_state_read_back() {
        wearing_detection(VirtualA3027, ModelDriver::A3027).await;
        wearing_detection(VirtualA3030, ModelDriver::A3030).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_legacy_submode_sequence_for_the_pair() {
        submode_sequence(VirtualA3027, ModelDriver::A3027).await;
        submode_sequence(VirtualA3030, ModelDriver::A3030).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_transparency_state_restores_the_reported_mode_after_the_submode_change() {
        let recorder = Recorder::new();
        let handle = recorder.start(VirtualA3027::with_ambient_mode(SoundMode::Transparency));
        let initial = ready(&handle).await;
        assert_eq!(initial.sound_mode, Some(SoundMode::Transparency));

        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Indoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await
        .expect("confirm the sub-mode change") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(applied.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(
            applied.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Indoor)
        );
        assert_eq!(
            recorder.bodies(SOUND_MODE_COMMAND),
            vec![
                vec![0x00, 0x00, 0x01, 0x00],
                vec![0x00, 0x02, 0x01, 0x00],
                vec![0x01, 0x02, 0x01, 0x00],
            ],
            "the legacy workaround restores Transparency on the requested sub-mode"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_noise_canceling_state_needs_one_frame() {
        let recorder = Recorder::new();
        let handle = recorder.start(VirtualA3030::with_ambient_mode(SoundMode::NoiseCanceling));
        ready(&handle).await;

        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Outdoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await
        .expect("confirm the sub-mode change") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(applied.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            applied.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Outdoor)
        );
        assert_eq!(
            recorder.bodies(SOUND_MODE_COMMAND),
            vec![vec![0x00, 0x01, 0x01, 0x00]]
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn requesting_the_reported_submode_sends_no_frame() {
        let recorder = Recorder::new();
        let handle = recorder.start(VirtualA3027);
        let initial = ready(&handle).await;
        assert_eq!(
            initial.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Transport)
        );

        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Transport,
                ))
                .expect("queue the reported sub-mode"),
        )
        .await
        .expect("confirm the reported sub-mode") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(applied, initial);
        assert!(recorder.bodies(SOUND_MODE_COMMAND).is_empty());
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_the_submode_change_before_a_frame_on_a_model_without_the_shared_block() {
        let recorder = Recorder::new();
        let handle = recorder.start(VirtualA3004);
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Indoor,
                ))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(
                ModelError::InvalidNoiseCancelingModeWrite
            ))
        );
        assert!(recorder.bodies(SOUND_MODE_COMMAND).is_empty());
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn wearing_detection_is_rejected_before_transmission_when_unsupported() {
        let recorder = Recorder::new();
        let handle = recorder.start(VirtualA3028);
        let initial = ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetWearingDetection(false))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(
                ModelError::InvalidWearingDetectionWrite
            ))
        );
        assert!(recorder.bodies(WEARING_DETECTION_COMMAND).is_empty());
        assert_eq!(ready(&handle).await, initial);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3028_keeps_auto_power_off_unsupported() {
        let recorder = Recorder::new();
        let handle = recorder.start(VirtualA3028);
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidAutoPowerOffWrite))
        );
        assert!(recorder.bodies([0x01, 0x86]).is_empty());
        handle.close().await.expect("close virtual link");
    }

    async fn reference_state<P: TransportProvider>(provider: P, model: ModelDriver) {
        let recorder = Recorder::new();
        let handle = recorder.start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, model);
        assert_eq!(state.battery.device, Some(100));
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(state.equalizer, Some(REFERENCE_CURVE));
        assert_eq!(state.wearing_detection, Some(true));
        assert_eq!(
            state
                .firmware_device
                .map(|firmware| firmware.to_string())
                .as_deref(),
            Some("01.20")
        );
        handle.close().await.expect("close virtual link");

        // No identity response is recorded for the pair, so the session probes
        // the state once and reads it without additional writes.
        assert_eq!(recorder.commands(), vec![IDENTITY_COMMAND, STATE_COMMAND]);
    }

    async fn mode_cycle<P: TransportProvider>(provider: P, model: ModelDriver) {
        let recorder = Recorder::new();
        let handle = recorder.start(provider);
        let initial = ready(&handle).await;
        assert_eq!(initial.model, model);
        assert_eq!(initial.sound_mode, Some(SoundMode::Normal));

        let CommandOutcome::Applied(changed) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(
                    SoundMode::NoiseCanceling,
                ))
                .expect("queue noise canceling"),
        )
        .await
        .expect("confirm noise canceling") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(changed.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(changed.equalizer, initial.equalizer);

        let CommandOutcome::Applied(restored) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                .expect("queue normal"),
        )
        .await
        .expect("confirm normal") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(restored.sound_mode, Some(SoundMode::Normal));
        assert_eq!(restored.equalizer, initial.equalizer);
        assert_eq!(ready(&handle).await, restored);

        assert_eq!(
            recorder.count(&request(SOUND_MODE_COMMAND, &[0x00, 0x00, 0x01, 0x00])),
            1,
            "the measured noise-canceling body"
        );
        assert_eq!(
            recorder.count(&request(SOUND_MODE_COMMAND, &[0x02, 0x00, 0x01, 0x00])),
            1,
            "the measured normal body"
        );
        // Identity probe, state sync, then each write is preceded by a fresh
        // state read and confirmed by a read-back.
        assert_eq!(
            recorder.commands(),
            vec![
                IDENTITY_COMMAND,
                STATE_COMMAND,
                STATE_COMMAND,
                SOUND_MODE_COMMAND,
                STATE_COMMAND,
                STATE_COMMAND,
                SOUND_MODE_COMMAND,
                STATE_COMMAND,
            ]
        );
        handle.close().await.expect("close virtual link");
    }

    /// The legacy temporary-ANC sequence for a noise-canceling sub-mode change
    /// from the reference Normal state.
    async fn submode_sequence<P: TransportProvider>(provider: P, model: ModelDriver) {
        let recorder = Recorder::new();
        let handle = recorder.start(provider);
        let initial = ready(&handle).await;
        assert_eq!(initial.model, model);
        assert_eq!(initial.sound_mode, Some(SoundMode::Normal));
        assert_eq!(
            initial.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Transport)
        );

        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Indoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await
        .expect("confirm the sub-mode change") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(applied.sound_mode, Some(SoundMode::Normal));
        assert_eq!(
            applied.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Indoor)
        );
        assert_eq!(applied.equalizer, initial.equalizer);
        assert_eq!(applied.wearing_detection, initial.wearing_detection);
        assert_eq!(applied.battery, initial.battery);
        assert_eq!(applied.firmware_device, initial.firmware_device);
        assert_eq!(
            recorder.bodies(SOUND_MODE_COMMAND),
            vec![
                vec![0x00, 0x00, 0x01, 0x00],
                vec![0x00, 0x02, 0x01, 0x00],
                vec![0x02, 0x02, 0x01, 0x00],
            ],
            "the legacy fixed bodies: old sub-mode, requested sub-mode, restored mode"
        );
        assert_eq!(ready(&handle).await, applied);
        handle.close().await.expect("close virtual link");
    }

    async fn wearing_detection<P: TransportProvider>(provider: P, model: ModelDriver) {
        let recorder = Recorder::new();
        let handle = recorder.start(provider);
        let initial = ready(&handle).await;
        assert_eq!(initial.model, model);
        assert_eq!(initial.wearing_detection, Some(true));

        let CommandOutcome::Applied(disabled) = wait(
            handle
                .dispatch(SessionCommand::SetWearingDetection(false))
                .expect("queue wearing detection off"),
        )
        .await
        .expect("confirm wearing detection off") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(disabled.wearing_detection, Some(false));

        let CommandOutcome::Applied(enabled) = wait(
            handle
                .dispatch(SessionCommand::SetWearingDetection(true))
                .expect("queue wearing detection on"),
        )
        .await
        .expect("confirm wearing detection on") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(enabled.wearing_detection, Some(true));

        // The legacy flag write is sent without waiting for a response; the
        // following state read confirms it.
        assert_eq!(
            recorder.bodies(WEARING_DETECTION_COMMAND),
            vec![vec![0x00], vec![0x01]]
        );
        assert_eq!(ready(&handle).await, enabled);
        handle.close().await.expect("close virtual link");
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

    async fn wait_for_equalizer(
        handle: &SessionHandle,
        requested: EqualizerSetting,
    ) -> DeviceState {
        let mut view = handle.subscribe();
        let snapshot = tokio::time::timeout(
            Duration::from_secs(3),
            view.wait_for(
                |view| matches!(view.connection, ConnectionState::Ready(state) if state.equalizer == Some(requested)),
            ),
        )
        .await
        .expect("the confirmed curve deadline")
        .expect("confirmed curve");
        let ConnectionState::Ready(state) = snapshot.connection else {
            unreachable!("wait_for matched a ready state");
        };
        state
    }
}
