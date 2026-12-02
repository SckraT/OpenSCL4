#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
#[path = "support/fixed_device.rs"]
mod fixed_device;

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use bytes::Bytes;
    use openscl4_models::{
        A3933_EQUALIZER_COMMAND, AmbientNoiseCancelingMode, AmbientSoundModeCycle,
        AmbientSoundModeCycleState, BUTTON_CONFIGURATION_COMMAND, BUTTON_ENABLED_COMMAND,
        BUTTON_RESET_COMMAND, Button, Gesture, ModelError, SOUND_MODE_CYCLE_COMMAND,
        TOUCH_TONE_COMMAND, TransparencyMode, WEARING_DETECTION_COMMAND,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError,
        EqualizerSetting, IoStage, ModelDriver, PendingCommand, PresetFieldMismatch,
        QuickPresetValues, SessionCommand, SessionError, SessionHandle, SessionRunner, SoundMode,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::capture_replay::Replay;
    use super::fixed_device::{FixedDevice, Recording, count_command};

    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];

    /// The A3933 and A3939 state bodies from `core/data/a3933-a3939-state-reference.json`.
    const A3933_BODY: &[u8] = &[
        0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30,
        0x30, 0x33, 0x39, 0x33, 0x33, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
        0x30, 0x30, 0xfe, 0xfe, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x07, 0x00, 0x00, 0x01, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    const A3939_BODY: &[u8] = &[
        0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30,
        0x30, 0x33, 0x39, 0x33, 0x39, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
        0x30, 0x30, 0xfe, 0xfe, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x07, 0x00, 0x00, 0x01, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    // Legacy-generated frames from `core/data/a3933-a3939-state-reference.json`.
    const READ_STATE: &str = "08 EE 00 00 00 01 01 0A 00 02";
    const READ_IDENTITY: &str = "08 EE 00 00 00 01 05 0A 00 06";
    const WRITE_NOISE_CANCELING: &str = "08 EE 00 00 00 06 81 0E 00 00 00 01 00 8C";
    const RESTORE_NORMAL: &str = "08 EE 00 00 00 06 81 0E 00 02 00 01 00 8E";
    const WRITE_CUSTOM_EQUALIZER: &str = "08 EE 00 00 00 02 81 20 00 FE FE 3C B4 8F A0 8E B4 74 88 78 00 3C B4 8F A0 8E B4 74 88 78 00 3F";
    const WRITE_GAMING_ON: &str = "08 EE 00 00 00 01 87 0B 00 01 8A";
    const WRITE_GAMING_OFF: &str = "08 EE 00 00 00 01 87 0B 00 00 89";
    // Legacy `04 81` frame: side 0 (left), button id 0 (double press), action 4.
    const WRITE_BUTTON_LEFT_DOUBLE_ACTION_4: &str = "08 EE 00 00 00 04 81 0D 00 00 00 04 8C";
    // Legacy `04 83` enabled frame: side 0 (left), button id 0 (double press),
    // enabled flag 1.
    const WRITE_BUTTON_ENABLED_LEFT_DOUBLE: &str = "08 EE 00 00 00 04 83 0D 00 00 00 01 8B";
    // Legacy one-byte flag bodies for `01 83` and `01 81`.
    const WRITE_TOUCH_TONE_ON: &str = "08 EE 00 00 00 01 83 0B 00 01 86";
    const WRITE_WEARING_DETECTION_ON: &str = "08 EE 00 00 00 01 81 0B 00 01 84";
    // Legacy `06 82` cycle body without transparency: noise canceling and normal.
    const WRITE_CYCLE_NO_TRANSPARENCY: &str = "08 EE 00 00 00 06 82 0B 00 05 8E";
    // Legacy `04 82` reset frame: the action has no body.
    const WRITE_RESET_BUTTONS: &str = "08 EE 00 00 00 04 82 0A 00 86";
    const GAMING_ACK: &str = "09 FF 00 00 01 01 87 0A 00 9B";
    const REFERENCE_CURVE: [i16; 10] = [-60, 60, 23, 40, 22, 60, -4, 16, 0, -120];

    #[tokio::test(start_paused = true)]
    async fn reads_the_reference_state_for_each_public_code() {
        for (body, model) in [
            (A3933_BODY, ModelDriver::A3933),
            (A3939_BODY, ModelDriver::A3939),
        ] {
            let replay = Replay(VecDeque::from([
                (golden(READ_IDENTITY), None),
                (golden(READ_STATE), Some(state_reply(body))),
            ]));
            let handle = SessionRunner::start(replay, target());
            let state = ready(&handle).await;
            assert_eq!(state.model, model);
            assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(state.gaming_mode, Some(false));
            assert_eq!(state.battery.left, Some(0));
            assert_eq!(state.battery.right, Some(0));
            assert_eq!(state.battery.case, Some(0));
            assert_eq!(
                state.firmware_left.map(|version| version.to_string()),
                Some("00.00".to_owned())
            );
            assert_eq!(
                state.firmware_right.map(|version| version.to_string()),
                Some("00.00".to_owned())
            );
            assert_eq!(
                state.equalizer,
                Some(EqualizerSetting {
                    preset_id: 0xfefe,
                    volume_adjustments: [0; 10],
                })
            );
            assert_eq!(state.equalizer_left, state.equalizer);
            assert_eq!(state.equalizer_right, state.equalizer);
            assert_eq!(state.tws_connected, Some(true));
            assert!(state.equalizer_write_available());
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_reference_mode_cycle_from_preset_replies() {
        for initial in [A3933_BODY, A3939_BODY] {
            let initial_reply = state_reply(initial);
            let normal_reply = state_reply(&body_with_mode(initial, 0x02));
            let replay = Replay(VecDeque::from([
                (golden(READ_IDENTITY), None),
                (golden(READ_STATE), Some(initial_reply.clone())),
                (golden(READ_STATE), Some(initial_reply.clone())),
                (golden(RESTORE_NORMAL), None),
                (golden(READ_STATE), Some(normal_reply.clone())),
                (golden(READ_STATE), Some(normal_reply)),
                (golden(WRITE_NOISE_CANCELING), None),
                (golden(READ_STATE), Some(initial_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            let initial_state = ready(&handle).await;
            assert_eq!(initial_state.sound_mode, Some(SoundMode::NoiseCanceling));

            let CommandOutcome::Applied(changed) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                    .expect("queue normal"),
            )
            .await
            .expect("confirm normal") else {
                panic!("expected an applied command");
            };
            assert_eq!(changed.sound_mode, Some(SoundMode::Normal));

            let CommandOutcome::Applied(restored) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(
                        SoundMode::NoiseCanceling,
                    ))
                    .expect("queue noise canceling"),
            )
            .await
            .expect("confirm noise canceling") else {
                panic!("expected an applied command");
            };
            assert_eq!(restored.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(ready(&handle).await, restored);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_ten_band_curve_from_the_family_write_and_read_back() {
        for initial in [A3933_BODY, A3939_BODY] {
            let initial_reply = state_reply(initial);
            let requested = EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: REFERENCE_CURVE,
            };
            let changed_reply = state_reply(&body_with_curve(initial, requested));
            let replay = Replay(VecDeque::from([
                (golden(READ_IDENTITY), None),
                (golden(READ_STATE), Some(initial_reply.clone())),
                (golden(READ_STATE), Some(initial_reply)),
                (golden(WRITE_CUSTOM_EQUALIZER), None),
                (golden(READ_STATE), Some(changed_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            ready(&handle).await;

            handle.set_eq_live(requested).expect("accept live curve");
            let applied = wait_for_equalizer(&handle, requested).await;
            assert_eq!(applied.equalizer, Some(requested));
            assert_eq!(applied.equalizer_left, Some(requested));
            assert_eq!(applied.equalizer_right, Some(requested));
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_both_stereo_channels_from_fixed_reference_frames() {
        let requested = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: REFERENCE_CURVE,
        };
        for (initial, applied_body, model) in [
            (
                A3933_BODY,
                body_with_curve(A3933_BODY, requested),
                ModelDriver::A3933,
            ),
            (
                A3939_BODY,
                body_with_curve(A3939_BODY, requested),
                ModelDriver::A3939,
            ),
        ] {
            // The pair is identified from the state itself, so the identity read
            // is answered by the state probe after its timeout.
            let device =
                FixedDevice::new(None, vec![initial.to_vec(), initial.to_vec(), applied_body])
                    .acknowledge(A3933_EQUALIZER_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let synced = ready(&handle).await;
            assert_eq!(synced.model, model);
            assert_eq!(synced.tws_connected, Some(true));

            let CommandOutcome::Applied(applied) = wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(requested),
                        ..QuickPresetValues::default()
                    }))
                    .expect("the connected pair admits the curve"),
            )
            .await
            .expect("both channels confirm the curve") else {
                panic!("expected an applied command");
            };
            assert_eq!(applied.equalizer, Some(requested));
            assert_eq!(applied.equalizer_left, Some(requested));
            assert_eq!(applied.equalizer_right, Some(requested));
            assert_eq!(ready(&handle).await, applied);

            let sent = frames.lock().expect("request trace").clone();
            assert_eq!(
                sent,
                vec![
                    golden(READ_IDENTITY).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(WRITE_CUSTOM_EQUALIZER).to_vec(),
                    golden(READ_STATE).to_vec(),
                ]
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_first_channel_only_read_back_does_not_confirm_the_stereo_curve() {
        let requested = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: REFERENCE_CURVE,
        };
        for initial in [A3933_BODY, A3939_BODY] {
            // The first channel changes to the requested curve, the second one
            // keeps the reference curve.
            let mut partial = body_with_curve(initial, requested);
            partial[44..54].copy_from_slice(&initial[44..54]);
            assert_ne!(partial[34..44], partial[44..54]);
            let device = FixedDevice::new(None, vec![initial.to_vec(), initial.to_vec(), partial])
                .acknowledge(A3933_EQUALIZER_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            ready(&handle).await;

            let result = wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(requested),
                        ..QuickPresetValues::default()
                    }))
                    .expect("the connected pair admits the curve"),
            )
            .await;
            assert!(
                matches!(
                    result,
                    Err(CommandError::PresetMismatch {
                        field: PresetFieldMismatch::Equalizer {
                            requested: confirmed,
                            ..
                        },
                        ..
                    }) if confirmed == requested
                ),
                "a first-channel-only match must not confirm the write: {result:?}"
            );
            assert_eq!(
                count_command(&frames, A3933_EQUALIZER_COMMAND),
                1,
                "the write reached the device once and was not confirmed"
            );

            let published = ready(&handle).await;
            assert_eq!(published.equalizer, Some(requested));
            assert_eq!(published.equalizer_left, Some(requested));
            assert_ne!(
                published.equalizer_right,
                Some(requested),
                "the second channel was never confirmed"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_disconnected_second_earbud_rejects_the_equalizer_before_transmission() {
        let requested = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: REFERENCE_CURVE,
        };
        for initial in [A3933_BODY, A3939_BODY] {
            let mut disconnected = initial.to_vec();
            // Documented legacy TWS connected flag at body offset 1.
            disconnected[1] = 0;
            let device = FixedDevice::new(None, vec![disconnected]);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let synced = ready(&handle).await;
            assert_eq!(synced.tws_connected, Some(false));
            assert!(!synced.equalizer_write_available());

            assert_eq!(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(requested),
                        ..QuickPresetValues::default()
                    }))
                    .err(),
                Some(DispatchError::EqualizerUnavailable)
            );
            assert_eq!(
                handle.set_eq_live(requested),
                Err(DispatchError::EqualizerUnavailable)
            );
            assert_eq!(
                count_command(&frames, A3933_EQUALIZER_COMMAND),
                0,
                "no equalizer frame may reach the transport"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_tws_disconnect_after_acceptance_keeps_the_equalizer_off_the_wire() {
        let requested = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: REFERENCE_CURVE,
        };
        let mut disconnected = A3933_BODY.to_vec();
        disconnected[1] = 0;
        let device = FixedDevice::new(None, vec![A3933_BODY.to_vec(), disconnected]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        assert_eq!(ready(&handle).await.tws_connected, Some(true));

        let pending = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(requested),
                ..QuickPresetValues::default()
            }))
            .expect("the connected snapshot admits the write");
        assert_eq!(
            wait(pending).await,
            Err(CommandError::Model(ModelError::EqualizerUnavailable)),
            "the fresh disconnected snapshot must reject the write"
        );
        assert_eq!(
            count_command(&frames, A3933_EQUALIZER_COMMAND),
            0,
            "the write must not reach the transport"
        );
        assert_eq!(ready(&handle).await.tws_connected, Some(false));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_missing_second_channel_rejects_the_stereo_curve() {
        let requested = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: REFERENCE_CURVE,
        };
        let mut absent = A3933_BODY.to_vec();
        // The legacy absent-channel marker.
        absent[44..54].fill(u8::MAX);
        let device = FixedDevice::new(None, vec![absent]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        let synced = ready(&handle).await;
        assert_eq!(synced.equalizer_right, None);
        assert!(
            !synced
                .reports_equalizer_channels(ModelDriver::A3933.equalizer_expected_state(requested))
        );

        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    equalizer: Some(requested),
                    ..QuickPresetValues::default()
                }))
                .err(),
            Some(DispatchError::EqualizerUnavailable)
        );
        assert_eq!(count_command(&frames, A3933_EQUALIZER_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_and_restores_gaming_mode_from_independent_replies() {
        for initial in [A3933_BODY, A3939_BODY] {
            let initial_reply = state_reply(initial);
            let gaming_on_reply = state_reply(&body_with_gaming_mode(initial, true));
            let replay = Replay(VecDeque::from([
                (golden(READ_IDENTITY), None),
                (golden(READ_STATE), Some(initial_reply.clone())),
                (golden(READ_STATE), Some(initial_reply.clone())),
                (golden(WRITE_GAMING_ON), Some(golden(GAMING_ACK))),
                (golden(READ_STATE), Some(gaming_on_reply.clone())),
                (golden(READ_STATE), Some(gaming_on_reply)),
                (golden(WRITE_GAMING_OFF), Some(golden(GAMING_ACK))),
                (golden(READ_STATE), Some(initial_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            let initial_state = ready(&handle).await;
            assert_eq!(initial_state.gaming_mode, Some(false));

            let CommandOutcome::Applied(enabled) = wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(true))
                    .expect("queue gaming on"),
            )
            .await
            .expect("confirm gaming on") else {
                panic!("expected an applied command");
            };
            assert_eq!(enabled.gaming_mode, Some(true));

            let CommandOutcome::Applied(disabled) = wait(
                handle
                    .dispatch(SessionCommand::SetGamingMode(false))
                    .expect("queue gaming off"),
            )
            .await
            .expect("confirm gaming off") else {
                panic!("expected an applied command");
            };
            assert_eq!(disabled.gaming_mode, Some(false));
            assert_eq!(ready(&handle).await, disabled);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_gaming_mode_without_the_extra_fields_before_transmission() {
        let mut body = A3933_BODY.to_vec();
        body.truncate(122);
        let replay = Replay(VecDeque::from([
            (golden(READ_IDENTITY), None),
            (golden(READ_STATE), Some(state_reply(&body))),
            (golden(READ_STATE), Some(state_reply(&body))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial_state = ready(&handle).await;
        assert_eq!(initial_state.gaming_mode, None);

        let result = wait(
            handle
                .dispatch(SessionCommand::SetGamingMode(true))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidGamingModeWrite))
        );
        assert_eq!(ready(&handle).await, initial_state);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_button_action_from_fixed_reference_frames() {
        let initial = A3933_BODY.to_vec();
        let mut applied = initial.clone();
        applied[104] = 4;
        let device = FixedDevice::new(None, vec![initial.clone(), initial, applied])
            .acknowledge(BUTTON_CONFIGURATION_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(4),
                })
                .expect("queue the button action"),
        )
        .await
        .expect("confirm the button action") else {
            panic!("a button write is confirmed by a read-back")
        };
        let status = state
            .buttons
            .expect("the state carries the button block")
            .status(Button::Left, Gesture::Double)
            .expect("left double press");
        assert_eq!(status.action(true), 4);
        assert_eq!(
            frames.lock().expect("request trace").clone(),
            vec![
                golden(READ_IDENTITY).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(WRITE_BUTTON_LEFT_DOUBLE_ACTION_4).to_vec(),
                golden(READ_STATE).to_vec(),
            ]
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_disabled_button_is_enabled_with_the_two_frame_sequence() {
        // Body offsets 103-114 carry the six button entries; left double press
        // is the first. The state reports it disabled, so enabling it is the
        // legacy `04 81` action frame followed by the `04 83` enabled flag.
        let mut initial = A3933_BODY.to_vec();
        initial[103] = 0;
        let mut applied = initial.clone();
        applied[103] = 1;
        applied[104] = 4;
        let device = FixedDevice::new(None, vec![initial.clone(), initial, applied])
            .acknowledge(BUTTON_CONFIGURATION_COMMAND)
            .acknowledge(BUTTON_ENABLED_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(4),
                })
                .expect("the confirmed snapshot admits the write"),
        )
        .await
        .expect("both frames and the read-back confirm the write") else {
            panic!("a button write is confirmed by a read-back")
        };
        let status = state
            .buttons
            .expect("the state carries the button block")
            .status(Button::Left, Gesture::Double)
            .expect("left double press");
        assert_eq!(status.enabled(), Some(true));
        assert_eq!(status.action(true), 4);
        assert_eq!(
            frames.lock().expect("request trace").clone(),
            vec![
                golden(READ_IDENTITY).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(WRITE_BUTTON_LEFT_DOUBLE_ACTION_4).to_vec(),
                golden(WRITE_BUTTON_ENABLED_LEFT_DOUBLE).to_vec(),
                golden(READ_STATE).to_vec(),
            ]
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_enabled_frame_does_not_confirm_the_write() {
        let mut initial = A3933_BODY.to_vec();
        initial[103] = 0;
        // The action frame is applied but the enabled flag stays off.
        let mut action_only = initial.clone();
        action_only[104] = 4;
        let device = FixedDevice::new(None, vec![initial.clone(), initial, action_only])
            .acknowledge(BUTTON_CONFIGURATION_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetButtonAction {
                        button: Button::Left,
                        gesture: Gesture::Double,
                        action: Some(4),
                    })
                    .expect("the confirmed snapshot admits the write"),
            )
            .await,
            Err(CommandError::ButtonActionMismatch {
                button: Button::Left,
                gesture: Gesture::Double,
                requested: Some(4),
                observed: Some(4),
            })
        );
        assert_eq!(count_command(&frames, BUTTON_CONFIGURATION_COMMAND), 1);
        assert_eq!(count_command(&frames, BUTTON_ENABLED_COMMAND), 1);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_touch_tone_from_the_optional_extra_fields() {
        for initial in [A3933_BODY, A3939_BODY] {
            let mut applied = initial.to_vec();
            applied[122] = 1;
            let device = FixedDevice::new(None, vec![initial.to_vec(), initial.to_vec(), applied])
                .acknowledge(TOUCH_TONE_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetTouchTone(true))
                    .expect("queue the flag"),
            )
            .await
            .expect("confirm the flag") else {
                panic!("a flag write is confirmed by a read-back")
            };
            assert_eq!(state.touch_tone, Some(true));
            assert_eq!(
                frames.lock().expect("request trace").clone(),
                vec![
                    golden(READ_IDENTITY).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(WRITE_TOUCH_TONE_ON).to_vec(),
                    golden(READ_STATE).to_vec(),
                ]
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_wearing_detection_from_the_optional_extra_fields() {
        for initial in [A3933_BODY, A3939_BODY] {
            let mut applied = initial.to_vec();
            applied[123] = 1;
            let device = FixedDevice::new(None, vec![initial.to_vec(), initial.to_vec(), applied])
                .acknowledge(WEARING_DETECTION_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetWearingDetection(true))
                    .expect("queue the flag"),
            )
            .await
            .expect("confirm the flag") else {
                panic!("a flag write is confirmed by a read-back")
            };
            assert_eq!(state.wearing_detection, Some(true));
            assert_eq!(
                frames.lock().expect("request trace").clone(),
                vec![
                    golden(READ_IDENTITY).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(WRITE_WEARING_DETECTION_ON).to_vec(),
                    golden(READ_STATE).to_vec(),
                ]
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_ambient_sound_mode_cycle_from_the_cycle_read_back() {
        let initial = A3933_BODY.to_vec();
        let mut applied = initial.clone();
        applied[115] = 0x05;
        let device = FixedDevice::new(None, vec![initial.clone(), initial, applied])
            .acknowledge(SOUND_MODE_CYCLE_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(
                    AmbientSoundModeCycle {
                        noise_canceling: true,
                        transparency: false,
                        normal: true,
                    },
                ))
                .expect("queue the cycle"),
        )
        .await
        .expect("confirm the cycle") else {
            panic!("a cycle write is confirmed by a read-back")
        };
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            }))
        );
        assert_eq!(
            frames.lock().expect("request trace").clone(),
            vec![
                golden(READ_IDENTITY).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(WRITE_CYCLE_NO_TRANSPARENCY).to_vec(),
                golden(READ_STATE).to_vec(),
            ]
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_state_without_extra_fields_refuses_flags_before_the_frame() {
        let body = &A3933_BODY[..122];
        let device = FixedDevice::new(None, vec![body.to_vec()]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        assert_eq!(
            handle.dispatch(SessionCommand::SetTouchTone(true)).err(),
            Some(DispatchError::TouchToneUnavailable)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetWearingDetection(true))
                .err(),
            Some(DispatchError::WearingDetectionUnavailable)
        );
        assert_eq!(count_command(&frames, TOUCH_TONE_COMMAND), 0);
        assert_eq!(count_command(&frames, WEARING_DETECTION_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_state_without_extra_fields_keeps_the_cycle_writable() {
        let initial = A3933_BODY[..122].to_vec();
        let mut applied = initial.clone();
        applied[115] = 0x05;
        let device = FixedDevice::new(None, vec![initial.clone(), initial, applied])
            .acknowledge(SOUND_MODE_CYCLE_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(
                    AmbientSoundModeCycle {
                        noise_canceling: true,
                        transparency: false,
                        normal: true,
                    },
                ))
                .expect("the cycle is reported without the extra fields"),
        )
        .await
        .expect("confirm the cycle") else {
            panic!("a cycle write is confirmed by a read-back")
        };
        assert_eq!(state.touch_tone, None);
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            }))
        );
        assert_eq!(count_command(&frames, SOUND_MODE_CYCLE_COMMAND), 1);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_cycle_is_refused_before_the_frame() {
        let mut unknown = A3933_BODY.to_vec();
        unknown[115] = 0x08;
        let device = FixedDevice::new(None, vec![unknown.clone()]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(
                    AmbientSoundModeCycle {
                        noise_canceling: true,
                        transparency: false,
                        normal: true,
                    }
                ))
                .err(),
            Some(DispatchError::AmbientSoundModeCycleUnavailable)
        );
        assert_eq!(count_command(&frames, SOUND_MODE_CYCLE_COMMAND), 0);
        handle.close().await.expect("close virtual link");

        // The same unrecognized byte on the fresh state read refuses the write.
        let device = FixedDevice::new(None, vec![A3933_BODY.to_vec(), unknown]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundModeCycle(
                        AmbientSoundModeCycle {
                            noise_canceling: true,
                            transparency: false,
                            normal: true,
                        }
                    ))
                    .expect("the confirmed snapshot admits the cycle"),
            )
            .await,
            Err(CommandError::Model(
                ModelError::InvalidAmbientSoundModeCycleWrite
            ))
        );
        assert_eq!(count_command(&frames, SOUND_MODE_CYCLE_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_wearing_detection_flag_is_refused_before_the_frame() {
        let mut unknown = A3933_BODY.to_vec();
        unknown[123] = 2;
        let device = FixedDevice::new(None, vec![A3933_BODY.to_vec(), unknown]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetWearingDetection(true))
                    .expect("the confirmed snapshot admits the flag"),
            )
            .await,
            Err(CommandError::Model(
                ModelError::InvalidWearingDetectionWrite
            ))
        );
        assert_eq!(count_command(&frames, WEARING_DETECTION_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_is_accepted_only_with_the_device_acknowledgement() {
        let device = FixedDevice::new(None, vec![A3933_BODY.to_vec(), A3933_BODY.to_vec()])
            .acknowledge(BUTTON_RESET_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        let initial = ready(&handle).await;

        let CommandOutcome::Accepted(state) = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await
        .expect("the acknowledgement accepts the reset") else {
            panic!("only a device acknowledgement accepts a reset")
        };
        assert_eq!(state, initial);
        assert_eq!(
            frames.lock().expect("request trace").clone(),
            vec![
                golden(READ_IDENTITY).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(WRITE_RESET_BUTTONS).to_vec(),
                golden(READ_STATE).to_vec(),
            ]
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_without_an_acknowledgement_is_unconfirmed() {
        let device = FixedDevice::new(None, vec![A3933_BODY.to_vec()]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ResetButtons)
                    .expect("queue the reset"),
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "a state read after the missed acknowledgement must not accept the reset"
        );
        assert_eq!(count_command(&frames, BUTTON_RESET_COMMAND), 1);
        handle.close().await.expect("close virtual link");
    }

    // Legacy `06 81` frames with the body `[ambient, noise canceling,
    // transparency, custom]` built from the reference state: noise canceling,
    // Transport, Vocal, 0.
    /// The requested Indoor sub-mode while the state reports noise canceling.
    const WRITE_NOISE_CANCELING_INDOOR: &str = "08 EE 00 00 00 06 81 0E 00 00 02 01 00 8E";
    /// The temporary-ANC sequence from a Normal state to the Outdoor sub-mode.
    const WRITE_TEMPORARY_NOISE_CANCELING_TRANSPORT: &str =
        "08 EE 00 00 00 06 81 0E 00 00 00 01 00 8C";
    const WRITE_TEMPORARY_NOISE_CANCELING_OUTDOOR: &str =
        "08 EE 00 00 00 06 81 0E 00 00 01 01 00 8D";
    const RESTORE_NORMAL_OUTDOOR: &str = "08 EE 00 00 00 06 81 0E 00 02 01 01 00 8F";
    /// The single transparency body that keeps the reported ambient mode.
    const WRITE_TRANSPARENCY_FULLY_TRANSPARENT: &str = "08 EE 00 00 00 06 81 0E 00 00 00 00 00 8B";

    #[tokio::test(start_paused = true)]
    async fn confirms_the_noise_canceling_submode_from_the_fixed_state_read() {
        for (body, model) in [
            (A3933_BODY, ModelDriver::A3933),
            (A3939_BODY, ModelDriver::A3939),
        ] {
            let applied_body = body_with_sound_modes(body, [0x00, 0x02, 0x01, 0x00]);
            let device = FixedDevice::new(None, vec![body.to_vec(), body.to_vec(), applied_body])
                .acknowledge(SOUND_MODE_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let initial = ready(&handle).await;
            assert_eq!(initial.model, model);
            assert_eq!(initial.sound_mode, Some(SoundMode::NoiseCanceling));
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
            assert_eq!(
                applied.ambient_noise_canceling_mode(),
                Some(AmbientNoiseCancelingMode::Indoor)
            );
            assert_eq!(applied.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(applied.equalizer, initial.equalizer);
            assert_eq!(applied.touch_tone, initial.touch_tone);
            assert_eq!(ready(&handle).await, applied);
            assert_eq!(
                frames.lock().expect("request trace").clone(),
                vec![
                    golden(READ_IDENTITY).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(WRITE_NOISE_CANCELING_INDOOR).to_vec(),
                    golden(READ_STATE).to_vec(),
                ]
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_legacy_temporary_anc_sequence_from_normal() {
        for body in [A3933_BODY, A3939_BODY] {
            let normal = body_with_sound_modes(body, [0x02, 0x00, 0x01, 0x00]);
            let applied_body = body_with_sound_modes(body, [0x02, 0x01, 0x01, 0x00]);
            let device = FixedDevice::new(None, vec![normal.clone(), normal.clone(), applied_body])
                .acknowledge(SOUND_MODE_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let initial = ready(&handle).await;
            assert_eq!(initial.sound_mode, Some(SoundMode::Normal));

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
            assert_eq!(applied.sound_mode, Some(SoundMode::Normal));
            assert_eq!(
                applied.ambient_noise_canceling_mode(),
                Some(AmbientNoiseCancelingMode::Outdoor)
            );
            assert_eq!(ready(&handle).await, applied);
            assert_eq!(
                frames.lock().expect("request trace").clone(),
                vec![
                    golden(READ_IDENTITY).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(WRITE_TEMPORARY_NOISE_CANCELING_TRANSPORT).to_vec(),
                    golden(WRITE_TEMPORARY_NOISE_CANCELING_OUTDOOR).to_vec(),
                    golden(RESTORE_NORMAL_OUTDOOR).to_vec(),
                    golden(READ_STATE).to_vec(),
                ],
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_state_already_reporting_the_submode_sends_no_frame() {
        let device =
            FixedDevice::new(None, vec![A3933_BODY.to_vec()]).acknowledge(SOUND_MODE_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        let initial = ready(&handle).await;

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
        assert_eq!(count_command(&frames, SOUND_MODE_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unacknowledged_intermediate_step_stops_the_sequence() {
        let normal = body_with_sound_modes(A3933_BODY, [0x02, 0x00, 0x01, 0x00]);
        // Only the first frame of the three-frame workaround is acknowledged.
        let device = FixedDevice::new(None, vec![normal]).acknowledge_times(SOUND_MODE_COMMAND, 1);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                        AmbientNoiseCancelingMode::Outdoor,
                    ))
                    .expect("queue the sub-mode change"),
            )
            .await,
            Err(CommandError::AmbientNoiseCancelingMismatch {
                requested: AmbientNoiseCancelingMode::Outdoor,
                observed: Some(AmbientNoiseCancelingMode::Transport),
                ambient: SoundMode::Normal,
                observed_ambient: Some(SoundMode::Normal),
            }),
            "an unconfirmed intermediate frame must never report success"
        );
        assert_eq!(
            count_command(&frames, SOUND_MODE_COMMAND),
            2,
            "the restore frame is not sent after the lost acknowledgement"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_transparency_submode_from_the_fixed_state_read() {
        for (body, model) in [
            (A3933_BODY, ModelDriver::A3933),
            (A3939_BODY, ModelDriver::A3939),
        ] {
            let applied_body = body_with_sound_modes(body, [0x00, 0x00, 0x00, 0x00]);
            let device = FixedDevice::new(None, vec![body.to_vec(), body.to_vec(), applied_body])
                .acknowledge(SOUND_MODE_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let initial = ready(&handle).await;
            assert_eq!(initial.model, model);
            assert_eq!(
                initial.ambient_transparency_mode(),
                Some(TransparencyMode::VocalMode)
            );

            let CommandOutcome::Applied(applied) = wait(
                handle
                    .dispatch(SessionCommand::SetTransparencyMode(
                        TransparencyMode::FullyTransparent,
                    ))
                    .expect("queue the transparency sub-mode"),
            )
            .await
            .expect("confirm the transparency sub-mode") else {
                panic!("expected an applied outcome");
            };
            assert_eq!(
                applied.ambient_transparency_mode(),
                Some(TransparencyMode::FullyTransparent)
            );
            assert_eq!(applied.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(
                applied.ambient_noise_canceling_mode(),
                Some(AmbientNoiseCancelingMode::Transport)
            );
            assert_eq!(applied.equalizer, initial.equalizer);
            assert_eq!(ready(&handle).await, applied);
            assert_eq!(
                frames.lock().expect("request trace").clone(),
                vec![
                    golden(READ_IDENTITY).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(WRITE_TRANSPARENCY_FULLY_TRANSPARENT).to_vec(),
                    golden(READ_STATE).to_vec(),
                ]
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_state_already_reporting_the_transparency_submode_sends_no_frame() {
        let device =
            FixedDevice::new(None, vec![A3933_BODY.to_vec()]).acknowledge(SOUND_MODE_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        let initial = ready(&handle).await;

        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetTransparencyMode(
                    TransparencyMode::VocalMode,
                ))
                .expect("queue the reported sub-mode"),
        )
        .await
        .expect("confirm the reported sub-mode") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(applied, initial);
        assert_eq!(count_command(&frames, SOUND_MODE_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_transparency_read_back_that_changes_a_neighbour_is_a_typed_mismatch() {
        let applied_body = body_with_sound_modes(A3933_BODY, [0x00, 0x01, 0x00, 0x00]);
        let device = FixedDevice::new(
            None,
            vec![A3933_BODY.to_vec(), A3933_BODY.to_vec(), applied_body],
        )
        .acknowledge(SOUND_MODE_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetTransparencyMode(
                        TransparencyMode::FullyTransparent,
                    ))
                    .expect("queue the transparency sub-mode"),
            )
            .await,
            Err(CommandError::TransparencyModeMismatch {
                requested: TransparencyMode::FullyTransparent,
                observed: Some(TransparencyMode::FullyTransparent),
            })
        );
        assert_eq!(count_command(&frames, SOUND_MODE_COMMAND), 1);
        handle.close().await.expect("close virtual link");
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(std::time::Duration::from_secs(3), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    async fn wait(pending: PendingCommand) -> openscl4_session::CommandResult {
        tokio::time::timeout(std::time::Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
    }

    async fn wait_for_equalizer(
        handle: &SessionHandle,
        requested: EqualizerSetting,
    ) -> DeviceState {
        let mut view = handle.subscribe();
        let snapshot = tokio::time::timeout(
            std::time::Duration::from_secs(3),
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

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn golden(frame: &str) -> Bytes {
        let bytes: Vec<u8> = frame
            .split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).expect("golden frame byte"))
            .collect();
        Bytes::from(bytes)
    }

    fn state_reply(body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, STATE_COMMAND, body).expect("inbound state frame")
    }

    fn body_with_mode(initial: &[u8], mode: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        // Only the ambient sound-mode byte changes; the other controls are echoed.
        body[116] = mode;
        body
    }

    /// The reference state with the four sound-mode bytes replaced.
    fn body_with_sound_modes(initial: &[u8], sound_modes: [u8; 4]) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[116..120].copy_from_slice(&sound_modes);
        body
    }

    fn body_with_curve(initial: &[u8], curve: EqualizerSetting) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[32..34].copy_from_slice(&curve.preset_id.to_le_bytes());
        let bands: Vec<u8> = curve
            .volume_adjustments
            .iter()
            .map(|gain| (gain + 120) as u8)
            .collect();
        body[34..44].copy_from_slice(&bands);
        body[44..54].copy_from_slice(&bands);
        body
    }

    fn body_with_gaming_mode(initial: &[u8], enabled: bool) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[124] = u8::from(enabled);
        body
    }
}
