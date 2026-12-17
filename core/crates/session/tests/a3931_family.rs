#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
#[path = "support/fixed_device.rs"]
mod fixed_device;

#[cfg(test)]
mod tests {
    use std::{collections::VecDeque, time::Duration};

    use bytes::Bytes;
    use openscl4_models::{
        A3931_EQUALIZER_COMMAND, AmbientNoiseCancelingMode, AutoPowerOff, AutoPowerOffSetting,
        BUTTON_CONFIGURATION_COMMAND, BUTTON_ENABLED_COMMAND, BUTTON_RESET_COMMAND, Button,
        Gesture, ModelError, TOUCH_TONE_COMMAND, TransparencyMode,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError,
        EqualizerSetting, IoStage, ModelDriver, PendingCommand, PresetFieldMismatch,
        QuickPresetValues, SessionCommand, SessionError, SessionHandle, SessionRunner, SoundMode,
        UnidentifiedReason, UnidentifiedState,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::capture_replay::Replay;
    use super::fixed_device::{FixedDevice, Recording, count_command};

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    /// The A3027 reference body used to prove that the shared four-byte ambient
    /// block does not register transparency sub-modes by itself.
    const A3027_FRAME: &[u8] = include_bytes!("../../../data/a3027-state.bin");

    /// The A3931 faker state body from `core/data/a3931-a3935-state-reference.json`.
    const STATE_BODY: &[u8] = &[
        0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    const A3931_IDENTITY: &[u8] = &[
        0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x33, 0x39, 0x33, 0x31, 0x54,
        0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    ];
    const A3935_IDENTITY: &[u8] = &[
        0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x33, 0x39, 0x33, 0x35, 0x54,
        0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    ];

    // Legacy-generated frames from `core/data/a3931-a3935-state-reference.json`.
    const READ_STATE: &str = "08 EE 00 00 00 01 01 0A 00 02";
    const READ_IDENTITY: &str = "08 EE 00 00 00 01 05 0A 00 06";
    const WRITE_NOISE_CANCELING: &str = "08 EE 00 00 00 06 81 0E 00 00 00 01 00 8C";
    const RESTORE_NORMAL: &str = "08 EE 00 00 00 06 81 0E 00 02 00 01 00 8E";
    const WRITE_CUSTOM_EQUALIZER: &str = "08 EE 00 00 00 02 83 2C 00 FE FE 3C B4 8F A0 8E B4 74 88 3C B4 8F A0 8E B4 74 88 6D 85 74 7E 74 82 72 7C 6D 85 74 7E 74 82 72 7C ED";
    const WRITE_AUTO_POWER_OFF_DISABLED: &str = "08 EE 00 00 00 01 86 0C 00 00 01 8A";
    const WRITE_AUTO_POWER_OFF_ENABLED_3: &str = "08 EE 00 00 00 01 86 0C 00 01 03 8D";
    // Legacy `04 81` frame: side 0 (left), button id 0 (double press), action 4.
    // `40` packs action 4 into the disconnected high nibble.
    const WRITE_BUTTON_LEFT_DOUBLE_ACTION_4: &str = "08 EE 00 00 00 04 81 0D 00 00 00 04 8C";
    const WRITE_BUTTON_LEFT_DOUBLE_DISCONNECTED_ACTION_4: &str =
        "08 EE 00 00 00 04 81 0D 00 00 00 40 C8";
    // Legacy `01 83` one-byte touch-tone flag body.
    const WRITE_TOUCH_TONE_ON: &str = "08 EE 00 00 00 01 83 0B 00 01 86";
    // Legacy `04 82` reset frame: the action has no body.
    const WRITE_RESET_BUTTONS: &str = "08 EE 00 00 00 04 82 0A 00 86";
    const REFERENCE_CURVE: [i16; 10] = [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0];
    /// One state-block entry per button: the enabled flag and the action byte.
    const ENABLED_BUTTONS: [[u8; 2]; 6] = [[1, 0], [1, 0], [1, 0], [1, 0], [1, 0], [1, 0]];
    /// The same block with every entry disabled, as the reference state reports.
    const DISABLED_BUTTONS: [[u8; 2]; 6] = [[0, 0], [0, 0], [0, 0], [0, 0], [0, 0], [0, 0]];

    #[tokio::test(start_paused = true)]
    async fn reads_the_reference_state_for_each_public_code() {
        for (identity, model) in [
            (A3931_IDENTITY, ModelDriver::A3931),
            (A3935_IDENTITY, ModelDriver::A3935),
        ] {
            let replay = Replay(VecDeque::from([
                (golden(READ_IDENTITY), Some(identity_reply(identity))),
                (golden(READ_STATE), Some(state_reply(STATE_BODY))),
            ]));
            let handle = SessionRunner::start(replay, target());
            let state = ready(&handle).await;
            assert_eq!(state.model, model);
            assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(state.battery.left, Some(0));
            assert_eq!(state.battery.right, Some(0));
            assert_eq!(state.gaming_mode, None);
            assert_eq!(
                state.auto_power_off,
                Some(AutoPowerOff {
                    enabled: false,
                    duration: 0,
                })
            );
            assert_eq!(
                state.equalizer,
                Some(EqualizerSetting {
                    preset_id: 0,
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
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let initial_reply = state_reply(STATE_BODY);
            let normal_reply = state_reply(&body_with_mode(STATE_BODY, 0x02));
            let replay = Replay(VecDeque::from([
                (golden(READ_IDENTITY), Some(identity_reply(identity))),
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
            assert_eq!(changed.equalizer, initial_state.equalizer);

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
    async fn confirms_the_family_curve_from_the_drc_write_and_read_back() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let initial_reply = state_reply(STATE_BODY);
            let requested = EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: REFERENCE_CURVE,
            };
            let changed_reply = state_reply(&body_with_curve(STATE_BODY, requested));
            let replay = Replay(VecDeque::from([
                (golden(READ_IDENTITY), Some(identity_reply(identity))),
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
        let applied_body = body_with_curve(STATE_BODY, requested);
        for (identity, model) in [
            (A3931_IDENTITY, ModelDriver::A3931),
            (A3935_IDENTITY, ModelDriver::A3935),
        ] {
            // Each state read is a fixed frame: the sync and the fresh read see
            // the reference curve, the read-back sees both channels applied.
            let device = FixedDevice::new(
                Some(identity.to_vec()),
                vec![
                    STATE_BODY.to_vec(),
                    STATE_BODY.to_vec(),
                    applied_body.clone(),
                ],
            )
            .acknowledge(A3931_EQUALIZER_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let initial = ready(&handle).await;
            assert_eq!(initial.model, model);
            assert_eq!(initial.tws_connected, Some(true));
            assert_eq!(initial.equalizer_left, initial.equalizer);
            assert_eq!(initial.equalizer_right, initial.equalizer);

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

            // The write body is the fixed legacy frame, not a body built by the
            // read-back responder.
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
        // The first channel changes to the requested curve, the second one keeps
        // the reference curve: the paired earbuds did not apply both channels.
        let mut partial = body_with_curve(STATE_BODY, requested);
        partial[16..24].copy_from_slice(&STATE_BODY[16..24]);
        assert_ne!(partial[8..16], partial[16..24]);

        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let device = FixedDevice::new(
                Some(identity.to_vec()),
                vec![STATE_BODY.to_vec(), STATE_BODY.to_vec(), partial.clone()],
            )
            .acknowledge(A3931_EQUALIZER_COMMAND);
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
                count_command(&frames, A3931_EQUALIZER_COMMAND),
                1,
                "the write reached the device once and was not confirmed"
            );

            let published = ready(&handle).await;
            // The public curve stays the first confirmed channel.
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
        let mut disconnected = STATE_BODY.to_vec();
        // Documented legacy TWS connected flag at body offset 1.
        disconnected[1] = 0;

        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let device = FixedDevice::new(Some(identity.to_vec()), vec![disconnected.clone()]);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let initial = ready(&handle).await;
            assert_eq!(initial.tws_connected, Some(false));
            assert!(!initial.equalizer_write_available());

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
                count_command(&frames, A3931_EQUALIZER_COMMAND),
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
        let mut disconnected = STATE_BODY.to_vec();
        disconnected[1] = 0;
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![STATE_BODY.to_vec(), disconnected],
        );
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
            count_command(&frames, A3931_EQUALIZER_COMMAND),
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
        let mut absent = STATE_BODY.to_vec();
        // The legacy absent-channel marker.
        absent[16..24].fill(u8::MAX);
        let device = FixedDevice::new(Some(A3931_IDENTITY.to_vec()), vec![absent]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        let initial = ready(&handle).await;
        assert_eq!(initial.equalizer_right, None);
        assert!(
            !initial
                .reports_equalizer_channels(ModelDriver::A3931.equalizer_expected_state(requested))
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
        assert_eq!(count_command(&frames, A3931_EQUALIZER_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_enable_and_disable_from_preset_replies() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let enabled_reply = state_reply(&body_with_auto_power_off(STATE_BODY, true, 1));
            let disabled_reply = state_reply(&body_with_auto_power_off(STATE_BODY, false, 1));
            let enabled_three_reply = state_reply(&body_with_auto_power_off(STATE_BODY, true, 3));
            let replay = Replay(VecDeque::from([
                (golden(READ_IDENTITY), Some(identity_reply(identity))),
                (golden(READ_STATE), Some(enabled_reply.clone())),
                (golden(READ_STATE), Some(enabled_reply)),
                (golden(WRITE_AUTO_POWER_OFF_DISABLED), None),
                (golden(READ_STATE), Some(disabled_reply.clone())),
                (golden(READ_STATE), Some(disabled_reply)),
                (golden(WRITE_AUTO_POWER_OFF_ENABLED_3), None),
                (golden(READ_STATE), Some(enabled_three_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            let initial_state = ready(&handle).await;
            assert_eq!(
                initial_state.auto_power_off,
                Some(AutoPowerOff {
                    enabled: true,
                    duration: 1,
                })
            );

            let CommandOutcome::Applied(disabled) = wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Disabled,
                    ))
                    .expect("queue disable"),
            )
            .await
            .expect("confirm disable") else {
                panic!("expected an applied command");
            };
            assert_eq!(
                disabled.auto_power_off,
                Some(AutoPowerOff {
                    enabled: false,
                    duration: 1,
                })
            );

            let CommandOutcome::Applied(enabled) = wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Enabled(3),
                    ))
                    .expect("queue enable"),
            )
            .await
            .expect("confirm enable") else {
                panic!("expected an applied command");
            };
            assert_eq!(
                enabled.auto_power_off,
                Some(AutoPowerOff {
                    enabled: true,
                    duration: 3,
                })
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_duration_outside_the_family_table_before_transmission() {
        let replay = Replay(VecDeque::from([
            (golden(READ_IDENTITY), Some(identity_reply(A3931_IDENTITY))),
            (
                golden(READ_STATE),
                Some(state_reply(&body_with_auto_power_off(STATE_BODY, true, 1))),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(4),
                ))
                .expect("queue the rejected duration"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidAutoPowerOffWrite))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_an_unrecognized_auto_power_off_state_before_transmission() {
        let mut body = STATE_BODY.to_vec();
        body[42] = 2;
        let replay = Replay(VecDeque::from([
            (golden(READ_IDENTITY), Some(identity_reply(A3931_IDENTITY))),
            (golden(READ_STATE), Some(state_reply(&body))),
            (golden(READ_STATE), Some(state_reply(&body))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let initial_state = ready(&handle).await;
        assert_eq!(initial_state.auto_power_off, None);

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
        assert_eq!(ready(&handle).await, initial_state);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_malformed_sound_mode_state_is_read_only_at_start() {
        let mut body = STATE_BODY.to_vec();
        body[36] = 3;
        let replay = Replay(VecDeque::from([
            (golden(READ_IDENTITY), Some(identity_reply(A3931_IDENTITY))),
            (golden(READ_STATE), Some(state_reply(&body))),
        ]));
        let handle = SessionRunner::start(replay, target());
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("identity and state deadline")
            .expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3931),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal,))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        handle.close().await.expect("close the read-only link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_button_action_from_fixed_reference_frames() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let initial = body_with_buttons(STATE_BODY, ENABLED_BUTTONS);
            let mut applied = initial.clone();
            applied[25] = 4;
            let device = FixedDevice::new(
                Some(identity.to_vec()),
                vec![initial.clone(), initial, applied],
            )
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
            assert_eq!(ready(&handle).await, state);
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
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_write_uses_the_fresh_tws_half_and_confirms_only_that_half() {
        let initial = body_with_buttons(STATE_BODY, ENABLED_BUTTONS);
        let mut fresh = initial.clone();
        // The pair separates between admission and the fresh state read.
        fresh[1] = 0;
        let mut applied = fresh.clone();
        // The disconnected half changes to action 4; the connected half also
        // changed, but only the half selected at write time is compared.
        applied[25] = 0x42;
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![initial.clone(), fresh, applied],
        )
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
                .expect("the confirmed snapshot admits the write"),
        )
        .await
        .expect("the disconnected half confirms the write") else {
            panic!("a button write is confirmed by a read-back")
        };
        let status = state
            .buttons
            .expect("the state carries the button block")
            .status(Button::Left, Gesture::Double)
            .expect("left double press");
        assert_eq!(status.action(false), 4);
        assert_eq!(
            frames.lock().expect("request trace").clone(),
            vec![
                golden(READ_IDENTITY).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(READ_STATE).to_vec(),
                golden(WRITE_BUTTON_LEFT_DOUBLE_DISCONNECTED_ACTION_4).to_vec(),
                golden(READ_STATE).to_vec(),
            ]
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_read_back_that_keeps_the_old_action_is_a_typed_mismatch() {
        let initial = body_with_buttons(STATE_BODY, ENABLED_BUTTONS);
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![initial.clone(), initial.clone(), initial],
        )
        .acknowledge(BUTTON_CONFIGURATION_COMMAND);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: Some(4),
                })
                .expect("queue the button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::ButtonActionMismatch {
                button: Button::Left,
                gesture: Gesture::Double,
                requested: Some(4),
                observed: Some(0),
            })
        );
        assert_eq!(
            count_command(&frames, BUTTON_CONFIGURATION_COMMAND),
            1,
            "the write reached the device once and was not confirmed"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_disabled_button_is_enabled_with_the_two_frame_sequence() {
        // The reference block reports every button disabled, so enabling one is
        // the legacy `04 81` action frame followed by the `04 83` enabled flag.
        let initial = body_with_buttons(STATE_BODY, DISABLED_BUTTONS);
        let mut applied = initial.clone();
        applied[24] = 1; // left double-press enabled flag
        applied[25] = 4; // left double-press connected action
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![initial.clone(), initial, applied],
        )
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
                // The action frame, then the enabled flag, the exported
                // `[side, button id, value]` bodies of the legacy structs.
                golden(WRITE_BUTTON_LEFT_DOUBLE_ACTION_4).to_vec(),
                golden("08 EE 00 00 00 04 83 0D 00 00 00 01 8B").to_vec(),
                golden(READ_STATE).to_vec(),
            ]
        );
        handle.close().await.expect("close virtual link");
    }

    /// Both public codes register the same six legacy entries, so enabling any
    /// disabled gesture is the same two-frame `04 81` -> `04 83` sequence and a
    /// fresh read-back confirms the changed entry while every neighbour keeps
    /// its disabled flag.
    #[tokio::test(start_paused = true)]
    async fn both_public_codes_enable_every_disabled_gesture_with_the_two_frame_sequence() {
        // Literal protocol frames of the legacy `[side, button id, value]`
        // structs: action 4 (AmbientSoundMode) and enabled flag 1.
        let cases = [
            (
                Button::Left,
                Gesture::Double,
                24,
                25,
                "08 EE 00 00 00 04 81 0D 00 00 00 04 8C",
                "08 EE 00 00 00 04 83 0D 00 00 00 01 8B",
            ),
            (
                Button::Left,
                Gesture::Long,
                26,
                27,
                "08 EE 00 00 00 04 81 0D 00 00 01 04 8D",
                "08 EE 00 00 00 04 83 0D 00 00 01 01 8C",
            ),
            (
                Button::Right,
                Gesture::Double,
                28,
                29,
                "08 EE 00 00 00 04 81 0D 00 01 00 04 8D",
                "08 EE 00 00 00 04 83 0D 00 01 00 01 8C",
            ),
            (
                Button::Right,
                Gesture::Long,
                30,
                31,
                "08 EE 00 00 00 04 81 0D 00 01 01 04 8E",
                "08 EE 00 00 00 04 83 0D 00 01 01 01 8D",
            ),
            (
                Button::Left,
                Gesture::Single,
                32,
                33,
                "08 EE 00 00 00 04 81 0D 00 00 02 04 8E",
                "08 EE 00 00 00 04 83 0D 00 00 02 01 8D",
            ),
            (
                Button::Right,
                Gesture::Single,
                34,
                35,
                "08 EE 00 00 00 04 81 0D 00 01 02 04 8F",
                "08 EE 00 00 00 04 83 0D 00 01 02 01 8E",
            ),
        ];
        let all_disabled = [
            (Button::Left, Gesture::Double),
            (Button::Left, Gesture::Long),
            (Button::Right, Gesture::Double),
            (Button::Right, Gesture::Long),
            (Button::Left, Gesture::Single),
            (Button::Right, Gesture::Single),
        ];
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            for (button, gesture, enabled_offset, action_offset, action_frame, enabled_frame) in
                cases
            {
                let initial = body_with_buttons(STATE_BODY, DISABLED_BUTTONS);
                let mut applied = initial.clone();
                applied[enabled_offset] = 1;
                applied[action_offset] = 4;
                let device = FixedDevice::new(
                    Some(identity.to_vec()),
                    vec![initial.clone(), initial, applied],
                )
                .acknowledge(BUTTON_CONFIGURATION_COMMAND)
                .acknowledge(BUTTON_ENABLED_COMMAND);
                let recording = Recording::new(device);
                let frames = recording.frames();
                let handle = SessionRunner::start(recording, target());
                ready(&handle).await;

                let CommandOutcome::Applied(state) = wait(
                    handle
                        .dispatch(SessionCommand::SetButtonAction {
                            button,
                            gesture,
                            action: Some(4),
                        })
                        .expect("the confirmed snapshot admits the write"),
                )
                .await
                .expect("both frames and the read-back confirm the write") else {
                    panic!("a button write is confirmed by a read-back")
                };
                let buttons = state.buttons.expect("the state carries the button block");
                for (other_button, other_gesture) in all_disabled {
                    let status = buttons
                        .status(other_button, other_gesture)
                        .expect("six-entry button block");
                    if (other_button, other_gesture) == (button, gesture) {
                        assert_eq!(status.enabled(), Some(true));
                        assert_eq!(status.action(true), 4);
                    } else {
                        assert_eq!(
                            status.enabled(),
                            Some(false),
                            "the neighbouring {other_button:?}/{other_gesture:?} stays disabled"
                        );
                    }
                }
                assert_eq!(
                    frames.lock().expect("request trace").clone(),
                    vec![
                        golden(READ_IDENTITY).to_vec(),
                        golden(READ_STATE).to_vec(),
                        golden(READ_STATE).to_vec(),
                        golden(action_frame).to_vec(),
                        golden(enabled_frame).to_vec(),
                        golden(READ_STATE).to_vec(),
                    ]
                );
                handle.close().await.expect("close virtual link");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_action_frame_stops_before_the_enabled_frame() {
        let initial = body_with_buttons(STATE_BODY, DISABLED_BUTTONS);
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![initial.clone(), initial],
        )
        // Only the enabled frame is acknowledged: the action frame's
        // acknowledgement is missing, so the sequence stops.
        .acknowledge(BUTTON_ENABLED_COMMAND);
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
                observed: Some(0),
            })
        );
        assert_eq!(count_command(&frames, BUTTON_CONFIGURATION_COMMAND), 1);
        assert_eq!(
            count_command(&frames, BUTTON_ENABLED_COMMAND),
            0,
            "an unconfirmed intermediate write stops the sequence"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unconfirmed_enabled_frame_does_not_confirm_the_write() {
        let initial = body_with_buttons(STATE_BODY, DISABLED_BUTTONS);
        // The action applies but the enabled flag stays off: the read-back
        // reports the changed half without the enabled state.
        let mut action_only = initial.clone();
        action_only[25] = 4;
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![initial.clone(), initial, action_only],
        )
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
    async fn an_unrecognized_button_block_rejects_the_write_before_the_frame() {
        let initial = body_with_buttons(STATE_BODY, ENABLED_BUTTONS);
        let mut fresh = initial.clone();
        // An unrecognized enabled byte leaves the block unavailable.
        fresh[24] = 2;
        let device = FixedDevice::new(Some(A3931_IDENTITY.to_vec()), vec![initial, fresh]);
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
            Err(CommandError::Model(ModelError::ButtonUnavailable))
        );
        assert_eq!(count_command(&frames, BUTTON_CONFIGURATION_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_touch_tone_write_from_the_flag_read_back() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let applied = body_with_touch_tone(STATE_BODY, 1);
            let device = FixedDevice::new(
                Some(identity.to_vec()),
                vec![STATE_BODY.to_vec(), STATE_BODY.to_vec(), applied],
            )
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
    async fn a_touch_tone_write_without_an_acknowledgement_is_confirmed_by_the_read_back() {
        let applied = body_with_touch_tone(STATE_BODY, 1);
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![STATE_BODY.to_vec(), STATE_BODY.to_vec(), applied],
        );
        let recording = Recording::new(device);
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetTouchTone(true))
                .expect("queue the flag"),
        )
        .await
        .expect("the read-back confirms the flag without a write acknowledgement") else {
            panic!("a flag write is confirmed by a read-back")
        };
        assert_eq!(state.touch_tone, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_touch_tone_flag_is_refused_before_the_frame() {
        let unknown = body_with_touch_tone(STATE_BODY, 2);
        let device = FixedDevice::new(Some(A3931_IDENTITY.to_vec()), vec![unknown.clone()]);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;
        assert_eq!(
            handle.dispatch(SessionCommand::SetTouchTone(true)).err(),
            Some(DispatchError::TouchToneUnavailable)
        );
        assert_eq!(count_command(&frames, TOUCH_TONE_COMMAND), 0);
        handle.close().await.expect("close virtual link");

        // The same unrecognized byte seen on the fresh state read refuses the
        // write before its frame as well.
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![STATE_BODY.to_vec(), unknown],
        );
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetTouchTone(true))
                    .expect("the confirmed snapshot admits the flag"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidTouchToneWrite))
        );
        assert_eq!(count_command(&frames, TOUCH_TONE_COMMAND), 0);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_is_accepted_only_with_the_device_acknowledgement() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let device = FixedDevice::new(
                Some(identity.to_vec()),
                vec![STATE_BODY.to_vec(), STATE_BODY.to_vec()],
            )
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
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_without_an_acknowledgement_is_unconfirmed() {
        let device = FixedDevice::new(Some(A3931_IDENTITY.to_vec()), vec![STATE_BODY.to_vec()]);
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
    /// The requested Outdoor sub-mode while the state reports noise canceling.
    const WRITE_NOISE_CANCELING_OUTDOOR: &str = "08 EE 00 00 00 06 81 0E 00 00 01 01 00 8D";
    /// The temporary-ANC sequence from a Normal state to the Indoor sub-mode.
    const WRITE_TEMPORARY_NOISE_CANCELING_TRANSPORT: &str =
        "08 EE 00 00 00 06 81 0E 00 00 00 01 00 8C";
    const WRITE_TEMPORARY_NOISE_CANCELING_INDOOR: &str =
        "08 EE 00 00 00 06 81 0E 00 00 02 01 00 8E";
    const RESTORE_NORMAL_INDOOR: &str = "08 EE 00 00 00 06 81 0E 00 02 02 01 00 90";
    /// The single transparency body that keeps the reported ambient mode.
    const WRITE_TRANSPARENCY_FULLY_TRANSPARENT: &str = "08 EE 00 00 00 06 81 0E 00 00 00 00 00 8B";

    #[tokio::test(start_paused = true)]
    async fn confirms_the_noise_canceling_submode_from_the_fixed_state_read() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let applied_body = body_with_sound_modes(STATE_BODY, [0x00, 0x01, 0x01, 0x00]);
            let device = FixedDevice::new(
                Some(identity.to_vec()),
                vec![STATE_BODY.to_vec(), STATE_BODY.to_vec(), applied_body],
            )
            .acknowledge(SOUND_MODE_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let initial = ready(&handle).await;
            assert_eq!(initial.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(
                initial.ambient_noise_canceling_mode(),
                Some(AmbientNoiseCancelingMode::Transport)
            );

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
            assert_eq!(
                applied.ambient_noise_canceling_mode(),
                Some(AmbientNoiseCancelingMode::Outdoor)
            );
            assert_eq!(applied.sound_mode, Some(SoundMode::NoiseCanceling));
            // Only the sub-mode byte changes; every neighbouring field keeps
            // the value of the reference state.
            assert_eq!(applied.equalizer, initial.equalizer);
            assert_eq!(applied.touch_tone, initial.touch_tone);
            assert_eq!(applied.buttons, initial.buttons);
            assert_eq!(ready(&handle).await, applied);
            assert_eq!(
                frames.lock().expect("request trace").clone(),
                vec![
                    golden(READ_IDENTITY).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(WRITE_NOISE_CANCELING_OUTDOOR).to_vec(),
                    golden(READ_STATE).to_vec(),
                ]
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_legacy_temporary_anc_sequence_from_normal() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let normal = body_with_sound_modes(STATE_BODY, [0x02, 0x00, 0x01, 0x00]);
            let applied_body = body_with_sound_modes(STATE_BODY, [0x02, 0x02, 0x01, 0x00]);
            let device = FixedDevice::new(
                Some(identity.to_vec()),
                vec![normal.clone(), normal.clone(), applied_body],
            )
            .acknowledge(SOUND_MODE_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let initial = ready(&handle).await;
            assert_eq!(initial.sound_mode, Some(SoundMode::Normal));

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
            assert_eq!(ready(&handle).await, applied);
            assert_eq!(
                frames.lock().expect("request trace").clone(),
                vec![
                    golden(READ_IDENTITY).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(READ_STATE).to_vec(),
                    golden(WRITE_TEMPORARY_NOISE_CANCELING_TRANSPORT).to_vec(),
                    golden(WRITE_TEMPORARY_NOISE_CANCELING_INDOOR).to_vec(),
                    golden(RESTORE_NORMAL_INDOOR).to_vec(),
                    golden(READ_STATE).to_vec(),
                ],
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_state_already_reporting_the_submode_sends_no_frame() {
        let device = FixedDevice::new(Some(A3931_IDENTITY.to_vec()), vec![STATE_BODY.to_vec()])
            .acknowledge(SOUND_MODE_COMMAND);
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
        let normal = body_with_sound_modes(STATE_BODY, [0x02, 0x00, 0x01, 0x00]);
        // Only the first frame of the three-frame workaround is acknowledged.
        let device = FixedDevice::new(Some(A3931_IDENTITY.to_vec()), vec![normal])
            .acknowledge_times(SOUND_MODE_COMMAND, 1);
        let recording = Recording::new(device);
        let frames = recording.frames();
        let handle = SessionRunner::start(recording, target());
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                        AmbientNoiseCancelingMode::Indoor,
                    ))
                    .expect("queue the sub-mode change"),
            )
            .await,
            Err(CommandError::AmbientNoiseCancelingMismatch {
                requested: AmbientNoiseCancelingMode::Indoor,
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
        let sent = frames.lock().expect("request trace").clone();
        assert!(
            sent.iter()
                .all(|frame| frame != &golden(RESTORE_NORMAL_INDOOR))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_transparency_submode_from_the_fixed_state_read() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let applied_body = body_with_sound_modes(STATE_BODY, [0x00, 0x00, 0x00, 0x00]);
            let device = FixedDevice::new(
                Some(identity.to_vec()),
                vec![STATE_BODY.to_vec(), STATE_BODY.to_vec(), applied_body],
            )
            .acknowledge(SOUND_MODE_COMMAND);
            let recording = Recording::new(device);
            let frames = recording.frames();
            let handle = SessionRunner::start(recording, target());
            let initial = ready(&handle).await;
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
            // The ambient mode and the neighbouring noise-canceling byte are
            // echoed unchanged.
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
        let device = FixedDevice::new(Some(A3931_IDENTITY.to_vec()), vec![STATE_BODY.to_vec()])
            .acknowledge(SOUND_MODE_COMMAND);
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
        // The read-back reports the requested transparency sub-mode but also
        // changed the neighbouring noise-canceling byte, so the written block
        // was not preserved.
        let applied_body = body_with_sound_modes(STATE_BODY, [0x00, 0x01, 0x00, 0x00]);
        let device = FixedDevice::new(
            Some(A3931_IDENTITY.to_vec()),
            vec![STATE_BODY.to_vec(), STATE_BODY.to_vec(), applied_body],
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

    #[tokio::test(start_paused = true)]
    async fn refuses_the_transparency_submode_on_a_model_without_the_registration() {
        let frame = A3027_FRAME;
        assert_eq!(frame[5..7], STATE_COMMAND);
        let body = frame[9..frame.len() - 1].to_vec();
        let device = FixedDevice::new(None, vec![body]);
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
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
        );
        assert_eq!(
            count_command(&frames, SOUND_MODE_COMMAND),
            0,
            "the shared block alone does not register a transparency sub-mode"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn the_separate_identity_response_supplies_the_firmware_versions() {
        for identity in [A3931_IDENTITY, A3935_IDENTITY] {
            let mut identity = identity.to_vec();
            identity[0..5].copy_from_slice(b"12.34");
            identity[5..10].copy_from_slice(b"56.78");
            let device = FixedDevice::new(Some(identity), vec![STATE_BODY.to_vec()]);
            let recording = Recording::new(device);
            let handle = SessionRunner::start(recording, target());
            let state = ready(&handle).await;
            assert_eq!(
                state.firmware_left.map(|version| version.to_string()),
                Some("12.34".to_owned())
            );
            assert_eq!(
                state.firmware_right.map(|version| version.to_string()),
                Some("56.78".to_owned())
            );
            handle.close().await.expect("close virtual link");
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

    async fn wait(pending: PendingCommand) -> openscl4_session::CommandResult {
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

    fn identity_reply(body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, IDENTITY_COMMAND, body).expect("inbound identity frame")
    }

    fn state_reply(body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, STATE_COMMAND, body).expect("inbound state frame")
    }

    fn body_with_mode(initial: &[u8], mode: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        // Only the ambient sound-mode byte changes; the other controls are echoed.
        body[36] = mode;
        body
    }

    /// The reference state with the four sound-mode bytes replaced.
    fn body_with_sound_modes(initial: &[u8], sound_modes: [u8; 4]) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[36..40].copy_from_slice(&sound_modes);
        body
    }

    fn body_with_curve(initial: &[u8], curve: EqualizerSetting) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[6..8].copy_from_slice(&curve.preset_id.to_le_bytes());
        let bands: Vec<u8> = curve.volume_adjustments[..8]
            .iter()
            .map(|gain| (gain + 120) as u8)
            .collect();
        body[8..16].copy_from_slice(&bands);
        body[16..24].copy_from_slice(&bands);
        body
    }

    fn body_with_auto_power_off(initial: &[u8], enabled: bool, duration: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[42..44].copy_from_slice(&[u8::from(enabled), duration]);
        body
    }

    fn body_with_buttons(initial: &[u8], entries: [[u8; 2]; 6]) -> Vec<u8> {
        let mut body = initial.to_vec();
        for (index, entry) in entries.iter().enumerate() {
            body[24 + 2 * index..24 + 2 * index + 2].copy_from_slice(entry);
        }
        body
    }

    fn body_with_touch_tone(initial: &[u8], value: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[41] = value;
        body
    }
}
