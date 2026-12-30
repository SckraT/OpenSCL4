#![forbid(unsafe_code)]

//! Evidence notes for the A3028 (Life Q30) and A3029 (Life Tune) family.
//!
//! The already-implemented operations keep their existing tests and fixed
//! legacy bodies: ambient mode `06 81` in
//! `confirms_the_reference_mode_cycle_from_preset_replies`, the eight-band
//! equalizer `02 81` in
//! `confirms_the_family_eight_band_curve_from_preset_replies` and auto power off
//! `01 86` in the family extra-field tests. This file adds the ordered
//! noise-canceling sub-mode sequence from the legacy `SoundModesStateModifier`:
//! the fixed `06 81` bodies are derived from the shared `set_sound_modes.rs`
//! builder and the states published in
//! `core/data/a3028-a3029-mode-reference.json`; no physical capture of the
//! intermediate frames exists.

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_models::{
        AmbientNoiseCancelingMode, AutoPowerOff, AutoPowerOffSetting, ModelError,
    };
    use openscl4_protocol::{Direction, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState, DispatchError,
        EqualizerSetting, ModelDriver, PendingCommand, SessionCommand, SessionHandle,
        SessionRunner, SoundMode, UnidentifiedReason, UnidentifiedState,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{VirtualA3028, VirtualA3029, VirtualA3062};

    use super::capture_replay::Replay;

    // Reference wire opcodes from the legacy fixtures and packet builders.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const A3028_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];

    /// The published state bodies from `core/data/a3028-a3029-mode-reference.json`.
    /// The reference replaces the legacy capture's full serial at body offsets
    /// 44–59 with these synthetic model-specific values and recomputes the
    /// checksum. Neither body carries the optional extra fields.
    const A3028_INITIAL: &[u8] = &[
        0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33,
        0x30, 0x32, 0x38, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    ];
    const A3029_INITIAL: &[u8] = &[
        0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33,
        0x30, 0x32, 0x39, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    ];
    const REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0],
    };

    #[tokio::test(start_paused = true)]
    async fn reads_the_reference_state_for_each_public_code() {
        assert_reference_state(VirtualA3028, ModelDriver::A3028).await;
        assert_reference_state(VirtualA3029, ModelDriver::A3029).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_malformed_sound_mode_state_is_read_only_at_start() {
        let mut body = A3028_INITIAL.to_vec();
        body[36] = 0xff;
        let (handle, _) = start(StaticState { body });
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("identity and state deadline")
            .expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3028),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(
                    SoundMode::NoiseCanceling,
                ))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        handle.close().await.expect("close the read-only link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_reference_mode_cycle_from_preset_replies() {
        for initial in [A3028_INITIAL, A3029_INITIAL] {
            let initial_reply = inbound(initial);
            let anc_reply = inbound(&body_with_mode(initial, 0x00));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(SOUND_MODE_COMMAND, &[0x00, 0x00, 0x01, 0x00]), None),
                (request(STATE_COMMAND, &[]), Some(anc_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(anc_reply.clone())),
                (request(SOUND_MODE_COMMAND, &[0x02, 0x00, 0x01, 0x00]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            let initial_state = ready(&handle).await;
            assert_eq!(initial_state.sound_mode, Some(SoundMode::Normal));

            let CommandOutcome::Applied(changed) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(
                        SoundMode::NoiseCanceling,
                    ))
                    .expect("queue noise canceling"),
            )
            .await
            .expect("confirm noise canceling") else {
                panic!("expected a confirmed state");
            };
            assert_eq!(changed.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(changed.equalizer, initial_state.equalizer);

            let CommandOutcome::Applied(restored) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(SoundMode::Normal))
                    .expect("queue normal"),
            )
            .await
            .expect("confirm normal") else {
                panic!("expected a confirmed state");
            };
            assert_eq!(restored.sound_mode, Some(SoundMode::Normal));
            assert_eq!(restored.equalizer, initial_state.equalizer);
            assert_eq!(ready(&handle).await, restored);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn replays_the_legacy_noise_canceling_submode_sequence_from_normal() {
        for initial in [A3028_INITIAL, A3029_INITIAL] {
            let initial_reply = inbound(initial);
            let indoor_reply = inbound(&body_with_noise_canceling_mode(initial, 0x02));
            // The fixed bodies are the legacy `SoundModes` byte order
            // `[ambient, noise canceling, transparency, custom]` built from the
            // reference state: Normal, Transport, Vocal, 0.
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
                (
                    request(SOUND_MODE_COMMAND, &[0x00, 0x00, 0x01, 0x00]),
                    Some(ack(SOUND_MODE_COMMAND)),
                ),
                (
                    request(SOUND_MODE_COMMAND, &[0x00, 0x02, 0x01, 0x00]),
                    Some(ack(SOUND_MODE_COMMAND)),
                ),
                (
                    request(SOUND_MODE_COMMAND, &[0x02, 0x02, 0x01, 0x00]),
                    Some(ack(SOUND_MODE_COMMAND)),
                ),
                (request(STATE_COMMAND, &[]), Some(indoor_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
            let initial_state = ready(&handle).await;
            assert_eq!(
                initial_state.ambient_noise_canceling_mode(),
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
                panic!("expected a confirmed state");
            };
            assert_eq!(applied.sound_mode, Some(SoundMode::Normal));
            assert_eq!(
                applied.ambient_noise_canceling_mode(),
                Some(AmbientNoiseCancelingMode::Indoor)
            );
            assert_eq!(applied.equalizer, initial_state.equalizer);
            assert_eq!(ready(&handle).await, applied);
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_transparency_state_runs_the_workaround_and_restores_the_starting_mode() {
        let (handle, frames) = start(VirtualA3029::with_ambient_mode(SoundMode::Transparency));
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
            panic!("expected a confirmed state");
        };
        assert_eq!(applied.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(
            applied.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Indoor)
        );
        let bodies = sound_mode_bodies(&frames);
        assert_eq!(
            bodies,
            vec![
                vec![0x00, 0x00, 0x01, 0x00],
                vec![0x00, 0x02, 0x01, 0x00],
                vec![0x01, 0x02, 0x01, 0x00],
            ],
            "the legacy three-frame workaround restores Transparency"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_noise_canceling_state_needs_one_frame() {
        let (handle, frames) = start(VirtualA3028::with_ambient_mode(SoundMode::NoiseCanceling));
        let initial = ready(&handle).await;
        assert_eq!(initial.sound_mode, Some(SoundMode::NoiseCanceling));

        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Outdoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await
        .expect("confirm the sub-mode change") else {
            panic!("expected a confirmed state");
        };
        assert_eq!(applied.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            applied.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Outdoor)
        );
        assert_eq!(
            sound_mode_bodies(&frames),
            vec![vec![0x00, 0x01, 0x01, 0x00]],
            "a state already in noise canceling needs only the requested body"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn requesting_the_reported_submode_sends_no_frame() {
        let (handle, frames) = start(VirtualA3028);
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
            panic!("expected a confirmed state");
        };
        assert_eq!(applied, initial);
        assert!(
            sound_mode_bodies(&frames).is_empty(),
            "the legacy modifier returns before a frame when the target equals the state"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_submode_change_on_a_model_without_the_shared_block() {
        let (handle, frames) = start(VirtualA3062);
        let initial = ready(&handle).await;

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
        assert!(sound_mode_bodies(&frames).is_empty());
        assert_eq!(ready(&handle).await, initial);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unacknowledged_intermediate_frame_stops_the_sequence() {
        let (handle, frames) = start(AppliedState {
            body: A3028_INITIAL.to_vec(),
            acks: Some(1),
            apply_writes: true,
        });
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Indoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::AmbientNoiseCancelingMismatch {
                requested: AmbientNoiseCancelingMode::Indoor,
                observed: Some(AmbientNoiseCancelingMode::Indoor),
                ambient: SoundMode::Normal,
                observed_ambient: Some(SoundMode::NoiseCanceling),
            }),
            "the intermediate state is not the requested final state"
        );
        let bodies = sound_mode_bodies(&frames);
        assert_eq!(
            bodies,
            vec![vec![0x00, 0x00, 0x01, 0x00], vec![0x00, 0x02, 0x01, 0x00],],
            "the restore frame is not sent after the lost acknowledgement"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_acknowledged_sequence_whose_read_back_keeps_the_old_submode_is_a_typed_mismatch() {
        let (handle, _frames) = start(AppliedState {
            body: A3028_INITIAL.to_vec(),
            acks: None,
            apply_writes: false,
        });
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Indoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::AmbientNoiseCancelingMismatch {
                requested: AmbientNoiseCancelingMode::Indoor,
                observed: Some(AmbientNoiseCancelingMode::Transport),
                ambient: SoundMode::Normal,
                observed_ambient: Some(SoundMode::Normal),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unrecognized_old_submode_byte_is_preserved_but_never_reported_as_known() {
        // The legacy parser accepts the fourth mode byte but the family does not
        // register it as a selectable setting: it is echoed in the temporary
        // frame and never decoded into a known value.
        let (handle, frames) = start(AppliedState {
            body: body_with_noise_canceling_mode(A3028_INITIAL, 0x03),
            acks: None,
            apply_writes: true,
        });
        let initial = ready(&handle).await;
        assert_eq!(initial.ambient_noise_canceling_mode(), None);

        let CommandOutcome::Applied(applied) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientNoiseCancelingMode(
                    AmbientNoiseCancelingMode::Indoor,
                ))
                .expect("queue the sub-mode change"),
        )
        .await
        .expect("confirm the sub-mode change") else {
            panic!("expected a confirmed state");
        };
        assert_eq!(
            applied.ambient_noise_canceling_mode(),
            Some(AmbientNoiseCancelingMode::Indoor)
        );
        assert_eq!(
            sound_mode_bodies(&frames),
            vec![
                vec![0x00, 0x03, 0x01, 0x00],
                vec![0x00, 0x02, 0x01, 0x00],
                vec![0x02, 0x02, 0x01, 0x00],
            ],
            "the unrecognized old byte is echoed, never turned into a known mode"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_family_eight_band_curve_from_preset_replies() {
        for initial in [A3028_INITIAL, A3029_INITIAL] {
            let initial_reply = inbound(initial);
            let signature_reply = inbound(&body_with_signature(initial));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
                (
                    request(
                        A3028_EQUALIZER_COMMAND,
                        &[0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78],
                    ),
                    None,
                ),
                (request(STATE_COMMAND, &[]), Some(signature_reply)),
            ]));
            let handle = SessionRunner::start(replay, target());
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
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_enable_and_disable_from_preset_extra_field_replies() {
        for initial in [A3028_INITIAL, A3029_INITIAL] {
            let enabled_reply = inbound(&body_with_extras(initial, true, 1));
            let disabled_reply = inbound(&body_with_extras(initial, false, 1));
            let enabled_three_reply = inbound(&body_with_extras(initial, true, 3));
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(enabled_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(enabled_reply.clone())),
                (request(AUTO_POWER_OFF_COMMAND, &[0x00, 0x01]), None),
                (request(STATE_COMMAND, &[]), Some(disabled_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(disabled_reply)),
                (request(AUTO_POWER_OFF_COMMAND, &[0x01, 0x03]), None),
                (request(STATE_COMMAND, &[]), Some(enabled_three_reply)),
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
                panic!("expected a confirmed state");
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
                panic!("expected a confirmed state");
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
            (request(IDENTITY_COMMAND, &[]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&body_with_extras(A3028_INITIAL, true, 1))),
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
    async fn rejects_auto_power_off_before_transmission_when_unavailable() {
        for initial in [A3028_INITIAL, A3029_INITIAL] {
            let initial_reply = inbound(initial);
            let replay = Replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), None),
                (request(STATE_COMMAND, &[]), Some(initial_reply.clone())),
                (request(STATE_COMMAND, &[]), Some(initial_reply)),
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
    }

    #[tokio::test(start_paused = true)]
    async fn an_ack_and_an_unchanged_state_do_not_confirm_the_disabled_write() {
        let (handle, frames) = start(StaticState {
            body: body_with_extras(A3028_INITIAL, true, 1),
        });
        let initial = ready(&handle).await;
        assert_eq!(
            initial.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );

        let result = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue disable"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::AutoPowerOffMismatch {
                requested: AutoPowerOffSetting::Disabled,
                observed: Some(AutoPowerOff {
                    enabled: true,
                    duration: 1,
                }),
            })
        );
        let write = request(AUTO_POWER_OFF_COMMAND, &[0x00, 0x01]);
        assert_eq!(
            count(&frames, &write),
            1,
            "the disabled body keeps the previous index"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn unrecognized_auto_power_off_fields_are_not_confirmed() {
        for (offset, value) in [(63, 2), (64, 4)] {
            let mut body = body_with_extras(A3028_INITIAL, true, 1);
            body[offset] = value;
            let (handle, frames) = start(StaticState { body });
            let initial = ready(&handle).await;
            assert_eq!(
                initial.auto_power_off, None,
                "unrecognized byte {value} at {offset}"
            );

            let result = wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Disabled,
                    ))
                    .expect("queue disable"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::Model(ModelError::InvalidAutoPowerOffWrite))
            );
            assert_eq!(
                count(&frames, &request(AUTO_POWER_OFF_COMMAND, &[0x00, 0x01])),
                0
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a3062_confirms_auto_power_off_from_the_shared_write() {
        let (handle, frames) = start(VirtualA3062);
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(2),
                ))
                .expect("queue auto power off"),
        )
        .await
        .expect("confirm auto power off") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        assert_eq!(
            count(&frames, &request(AUTO_POWER_OFF_COMMAND, &[0x01, 0x02])),
            1
        );
        handle.close().await.expect("close virtual link");
    }

    async fn assert_reference_state<P: TransportProvider>(provider: P, model: ModelDriver) {
        let (handle, frames) = start(provider);
        let state = ready(&handle).await;
        assert_eq!(state.model, model);
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(state.battery.device, Some(100));
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("02.30".to_owned())
        );
        assert_eq!(state.equalizer, Some(REFERENCE_CURVE));
        assert_eq!(state.auto_power_off, None);
        handle.close().await.expect("close virtual link");

        // State-only discovery: the unavailable identity probe is followed by
        // one verified state read and no writes.
        let commands: Vec<[u8; 2]> = frames
            .lock()
            .expect("request trace")
            .iter()
            .filter_map(|frame| command(frame))
            .collect();
        assert_eq!(commands, vec![[0x01, 0x05], [0x01, 0x01]]);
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

    fn target() -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        }
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn inbound(body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, STATE_COMMAND, body).expect("inbound state frame")
    }

    fn body_with_mode(initial: &[u8], mode: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        // Reference `noiseCanceling`: only the ambient mode byte changes.
        body[35] = mode;
        body
    }

    fn body_with_signature(initial: &[u8]) -> Vec<u8> {
        let mut body = initial.to_vec();
        // The legacy signature write: preset 0 and eight 0x78 band bytes.
        body[2..4].copy_from_slice(&0u16.to_le_bytes());
        body[4..12].fill(0x78);
        body
    }

    fn body_with_extras(initial: &[u8], enabled: bool, duration: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        // unknown1, touch control, dual connections, auto power off (flag,
        // duration index), ambient tone and battery alert tone.
        body.extend_from_slice(&[0x00, 0x00, 0x00, u8::from(enabled), duration, 0x01, 0x01]);
        body
    }

    /// The reference state with the noise-canceling sub-mode byte replaced.
    fn body_with_noise_canceling_mode(initial: &[u8], mode: u8) -> Vec<u8> {
        let mut body = initial.to_vec();
        body[36] = mode;
        body
    }

    fn ack(command: [u8; 2]) -> Bytes {
        encode_frame(Direction::Inbound, command, &[]).expect("inbound acknowledgement")
    }

    fn sound_mode_bodies(frames: &Arc<Mutex<Vec<Vec<u8>>>>) -> Vec<Vec<u8>> {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter(|frame| frame.get(5..7) == Some(SOUND_MODE_COMMAND.as_slice()))
            .map(|frame| frame[9..frame.len() - 1].to_vec())
            .collect()
    }

    fn command(frame: &[u8]) -> Option<[u8; 2]> {
        frame.get(5..7)?.try_into().ok()
    }

    fn count(frames: &Arc<Mutex<Vec<Vec<u8>>>>, expected: &Bytes) -> usize {
        frames
            .lock()
            .expect("request trace")
            .iter()
            .filter(|frame| frame.as_slice() == expected.as_ref())
            .count()
    }

    fn start<P: TransportProvider>(provider: P) -> (SessionHandle, Arc<Mutex<Vec<Vec<u8>>>>) {
        let frames = Arc::new(Mutex::new(Vec::new()));
        let handle = SessionRunner::start(
            Recording {
                inner: provider,
                frames: Arc::clone(&frames),
            },
            target(),
        );
        (handle, frames)
    }

    struct Recording<P> {
        inner: P,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl<P: TransportProvider> TransportProvider for Recording<P> {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (tx, rx) = self.inner.connect(target).await?.split();
            Ok(Box::new(RecordingLink {
                tx: RecordingTx {
                    inner: tx,
                    frames: Arc::clone(&self.frames),
                },
                rx,
            }))
        }
    }

    struct RecordingLink {
        tx: RecordingTx,
        rx: Box<dyn LinkRx>,
    }

    impl TransportLink for RecordingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), self.rx)
        }
    }

    struct RecordingTx {
        inner: Box<dyn LinkTx>,
        frames: Arc<Mutex<Vec<Vec<u8>>>>,
    }

    #[async_trait]
    impl LinkTx for RecordingTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.frames
                .lock()
                .expect("request trace")
                .push(request.to_vec());
            self.inner.send(request).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    /// A responder that acknowledges auto power off and keeps returning its initial state.
    struct StaticState {
        body: Vec<u8>,
    }

    #[async_trait]
    impl TransportProvider for StaticState {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(StaticLink {
                decoder: openscl4_protocol::FrameDecoder::default(),
                body: Arc::new(self.body.clone()),
            }))
        }
    }

    struct StaticLink {
        decoder: openscl4_protocol::FrameDecoder,
        body: Arc<Vec<u8>>,
    }

    impl TransportLink for StaticLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(StaticTx {
                    decoder: self.decoder,
                    body: self.body,
                    replies: tx,
                }),
                Box::new(StaticRx(rx)),
            )
        }
    }

    struct StaticTx {
        decoder: openscl4_protocol::FrameDecoder,
        body: Arc<Vec<u8>>,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for StaticTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                let body = match frame.command {
                    STATE_COMMAND if frame.body.is_empty() => self.body.as_slice(),
                    AUTO_POWER_OFF_COMMAND => &[],
                    _ => continue,
                };
                let reply = encode_frame(Direction::Inbound, frame.command, body)
                    .map_err(|_| TransportError::Closed)?;
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    struct StaticRx(tokio::sync::mpsc::UnboundedReceiver<Bytes>);

    #[async_trait]
    impl LinkRx for StaticRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.ok_or(TransportError::Closed)
        }
    }

    /// A responder that acks the sound-mode frames and can apply them.
    ///
    /// `acks` limits how many sound-mode frames are acknowledged; `None` acks
    /// every frame. `apply_writes` decides whether an acknowledged frame changes
    /// the state the next read returns, so the confirmation path can be tested
    /// independently from the wire sequence.
    struct AppliedState {
        body: Vec<u8>,
        acks: Option<usize>,
        apply_writes: bool,
    }

    #[async_trait]
    impl TransportProvider for AppliedState {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(AppliedLink {
                decoder: openscl4_protocol::FrameDecoder::default(),
                state: Arc::new(Mutex::new(self.body.clone())),
                acks: Arc::new(Mutex::new(self.acks)),
                apply_writes: self.apply_writes,
            }))
        }
    }

    struct AppliedLink {
        decoder: openscl4_protocol::FrameDecoder,
        state: Arc<Mutex<Vec<u8>>>,
        acks: Arc<Mutex<Option<usize>>>,
        apply_writes: bool,
    }

    impl TransportLink for AppliedLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            (
                Box::new(AppliedTx {
                    decoder: self.decoder,
                    state: self.state,
                    acks: self.acks,
                    apply_writes: self.apply_writes,
                    replies: tx,
                }),
                Box::new(StaticRx(rx)),
            )
        }
    }

    struct AppliedTx {
        decoder: openscl4_protocol::FrameDecoder,
        state: Arc<Mutex<Vec<u8>>>,
        acks: Arc<Mutex<Option<usize>>>,
        apply_writes: bool,
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for AppliedTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                let reply = match frame.command {
                    STATE_COMMAND if frame.body.is_empty() => {
                        Some(self.state.lock().expect("state lock").clone())
                    }
                    SOUND_MODE_COMMAND => {
                        if self.apply_writes {
                            let mut state = self.state.lock().expect("state lock");
                            state[35..39].copy_from_slice(&frame.body);
                        }
                        let mut acks = self.acks.lock().expect("ack lock");
                        match *acks {
                            None => Some(Vec::new()),
                            Some(remaining) if remaining > 0 => {
                                *acks = Some(remaining - 1);
                                Some(Vec::new())
                            }
                            Some(_) => None,
                        }
                    }
                    _ => None,
                };
                if let Some(body) = reply {
                    let reply = encode_frame(Direction::Inbound, frame.command, &body)
                        .map_err(|_| TransportError::Closed)?;
                    self.replies
                        .send(reply)
                        .map_err(|_| TransportError::Closed)?;
                }
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }
}
