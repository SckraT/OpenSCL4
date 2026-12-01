//! Session scenarios for the D1202 family and its recorded connection metadata.

#![forbid(unsafe_code)]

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
        D1202_SERVICE_ID, D1202C_SERVICE_ID, EqualizerSetting, ModelDriver, ModelError,
        SpatialAudioMode, SpatialAudioState, SpatialAudioWrite,
    };
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError, PeerId,
        PresetFieldMismatch, SessionCommand, SessionHandle, SessionRunner, SoundMode,
        UnidentifiedReason, UnidentifiedState,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::VirtualA3028;
    use tokio::sync::mpsc;

    /// The measured P31i state from `core/data/d1202-pilot-state.bin`.
    const D1202_STATE: &[u8] = include_bytes!("../../../data/d1202-pilot-state.bin");
    /// The measured R60i NC state from `core/data/d1202c-pilot-state.bin`.
    const D1202C_STATE: &[u8] = include_bytes!("../../../data/d1202c-pilot-state.bin");

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const AMBIENT_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];
    const SPATIAL_AUDIO_COMMAND: [u8; 2] = [0x10, 0x81];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const DUAL_CONNECTIONS_WRITE_COMMAND: [u8; 2] = [0x0b, 0x84];
    const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];
    const FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];
    const LDAC_COMMAND: [u8; 2] = [0x01, 0xff];
    const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7f];
    const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];
    const LOW_BATTERY_PROMPT_COMMAND: [u8; 2] = [0x10, 0x82];
    const LIMIT_HIGH_VOLUME_COMMAND: [u8; 2] = [0x20, 0x82];
    const LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND: [u8; 2] = [0x20, 0x81];

    /// The synthetic first page of the `0B 01` peer list. The address and name
    /// are synthetic; the layout is the legacy `DualConnectionsDevicePacket`
    /// container. The pages only prove page reassembly and masking.
    const PEER_PAGE_ONE: [u8; 42] = [
        2, 1, 40, 1, 2, 17, 34, 51, 68, 85, 83, 121, 110, 116, 104, 101, 116, 105, 99, 32, 80, 101,
        101, 114, 32, 79, 110, 101, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    /// The synthetic second page of the same list; the peer is disconnected.
    const PEER_PAGE_TWO: [u8; 42] = [
        2, 2, 40, 0, 2, 17, 34, 51, 68, 102, 83, 121, 110, 116, 104, 101, 116, 105, 99, 32, 80,
        101, 101, 114, 32, 84, 119, 111, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    /// The one-page list after forgetting the second peer.
    const PEER_PAGE_AFTER_FORGET: [u8; 42] = [
        1, 1, 40, 1, 2, 17, 34, 51, 68, 85, 83, 121, 110, 116, 104, 101, 116, 105, 99, 32, 80, 101,
        101, 114, 32, 79, 110, 101, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    /// The synthetic address the second position keeps inside the session.
    const SECOND_PEER_ADDRESS: [u8; 6] = [2, 17, 34, 51, 68, 102];

    /// The legacy `set_preset_eq` state body from
    /// `lib/src/devices/soundcore/d1202.rs`, with the serial replaced by the
    /// synthetic `1202TEST00000000` value. The legacy vector is checked in with
    /// a fabricated serial, so no device identifier is committed.
    const LEGACY_EQ_STATE: [u8; 152] = [
        1, 1, 9, 9, 0, 0, 48, 49, 46, 56, 51, 48, 49, 46, 56, 51, 49, 50, 48, 50, 84, 69, 83, 84,
        48, 48, 48, 48, 48, 48, 48, 48, 48, 49, 46, 56, 51, 3, 0, 0, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 0,
        0, 0, 2, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 0, 0, 10, 255, 255, 99, 102, 255, 255, 68, 68, 51, 0, 80, 0, 2, 0, 0,
        0, 0, 50, 1, 1, 0, 1, 1, 2, 0, 90, 0, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255,
        255,
    ];
    /// The legacy `enable_spatial_audio` state body, masked like
    /// [`LEGACY_EQ_STATE`]. Spatial audio is disabled in this vector.
    const LEGACY_SPATIAL_OFF_STATE: [u8; 152] = [
        1, 1, 9, 9, 0, 0, 48, 49, 46, 56, 51, 48, 49, 46, 56, 51, 49, 50, 48, 50, 84, 69, 83, 84,
        48, 48, 48, 48, 48, 48, 48, 48, 48, 49, 46, 56, 51, 3, 0, 0, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 0,
        0, 0, 2, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 0, 0, 10, 255, 255, 99, 102, 255, 255, 68, 68, 51, 0, 80, 0, 2, 0, 0,
        0, 0, 50, 1, 1, 0, 1, 1, 2, 0, 90, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255,
        255,
    ];
    /// The `set_preset_eq` expected `03 87` body from the legacy unit test.
    const LEGACY_EQ_WRITE: [u8; 114] = [
        1, 0, 0, 0, 160, 130, 140, 140, 160, 160, 160, 140, 120, 0, 160, 130, 140, 140, 160, 160,
        160, 140, 120, 0, 0, 0, 0, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 0, 0, 0, 0, 2, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 160, 0, 130, 0, 140, 0, 140, 0,
        160, 0, 160, 0, 160, 0, 140, 0, 120, 0, 0, 0, 160, 0, 130, 0, 140, 0, 140, 0, 160, 0, 160,
        0, 160, 0, 140, 0, 120, 0, 0, 0, 0, 0,
    ];
    /// The `disable_spatial_audio` expected `03 87` body from the legacy test.
    const LEGACY_SPATIAL_DISABLE_WRITE: [u8; 114] = [
        0, 0, 0, 0, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 0, 0, 0, 0, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 0, 0, 0, 0, 2, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 120, 0, 120, 0, 120, 0,
        120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 0, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120,
        0, 120, 0, 120, 0, 120, 0, 0, 0, 0, 0,
    ];
    /// The legacy builder example curve of the `set_preset_eq` test.
    const LEGACY_CURVE: [i16; 10] = [40, 10, 20, 20, 40, 40, 40, 20, 0, -120];

    #[tokio::test(start_paused = true)]
    async fn identification_uses_only_the_recorded_connection_metadata() {
        let identity = identity_body(b"1202TEST00000000");
        for (service, expected) in [
            (Some(D1202_SERVICE_ID), Some(ModelDriver::D1202)),
            (Some(D1202C_SERVICE_ID), Some(ModelDriver::D1202C)),
            (None, None),
            (Some([0xaa; 16]), None),
        ] {
            let script = Script::new(
                Some(identity.to_vec()),
                vec![frame_body(D1202_STATE).to_vec()],
                false,
            );
            let (handle, script) = start(script.clone(), service).await;
            let view = handle.confirmed_view().await.expect("confirmed view");
            match expected {
                Some(model) => {
                    let ConnectionState::Ready(state) = view.connection else {
                        panic!("{model:?} must be confirmed: {view:?}");
                    };
                    assert_eq!(state.model, model);
                }
                None => {
                    let ConnectionState::Unidentified(state) = view.connection else {
                        panic!("a missing discriminator must keep the session read-only");
                    };
                    assert_eq!(
                        state,
                        UnidentifiedState {
                            model: None,
                            reason: UnidentifiedReason::AmbiguousModel,
                        }
                    );
                    assert_eq!(
                        handle
                            .dispatch(SessionCommand::SetDualConnections(true))
                            .err(),
                        Some(DispatchError::ReadOnly)
                    );
                }
            }
            assert!(
                script.commands().iter().all(|command| matches!(
                    command,
                    &IDENTITY_COMMAND | &STATE_COMMAND | &PEERS_COMMAND
                )),
                "a read-only or probing session must not write: {:?}",
                script.commands()
            );
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn state_probe_without_metadata_stays_ambiguous() {
        // A device that never answers the identity probe is identified from its
        // state layout; the shared family serial still needs a discriminator.
        let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], false);
        let (handle, _) = start(script, None).await;
        let view = handle.confirmed_view().await.expect("confirmed view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: None,
                reason: UnidentifiedReason::AmbiguousModel,
            })
        );
        handle.close().await.expect("close the session");

        // The same state probe with the recorded UUID confirms the public code.
        let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], false);
        let (handle, _) = start(script, Some(D1202C_SERVICE_ID)).await;
        let view = handle.confirmed_view().await.expect("confirmed view");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("the recorded metadata selects the public code");
        };
        assert_eq!(state.model, ModelDriver::D1202C);
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_ambient_mode_write_from_fixed_states() {
        for (service, fixture) in family_fixtures() {
            let before = frame_body(fixture).to_vec();
            let target = if before[119] == 0 {
                SoundMode::Normal
            } else {
                SoundMode::NoiseCanceling
            };
            let mut expected_body = [0; 8];
            expected_body[0] = target_wire(target);
            expected_body[1..].copy_from_slice(&before[120..127]);
            let after = edited(&before, &[(119, target_wire(target))]);
            let script = Script::new(None, vec![before.clone(), before, after], true);
            let (handle, script) = start(script, Some(service)).await;
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetAmbientSoundMode(target))
                    .expect("queue the ambient mode"),
            )
            .await
            .expect("confirm the ambient mode") else {
                panic!("expected an applied outcome");
            };
            assert_eq!(state.sound_mode, Some(target));
            assert_eq!(
                script.outbound_bodies(&AMBIENT_MODE_COMMAND),
                vec![expected_body.to_vec()],
                "the outgoing ambient body is the legacy eight-byte format"
            );
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_equalizer_write_when_both_channels_match() {
        let setting = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: LEGACY_CURVE,
        };
        let applied = apply_equalizer(&LEGACY_EQ_STATE, &setting);
        let script = Script::new(
            None,
            vec![LEGACY_EQ_STATE.to_vec(), LEGACY_EQ_STATE.to_vec(), applied],
            true,
        );
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(setting),
                        ..Default::default()
                    },
                ))
                .expect("queue the curve"),
        )
        .await
        .expect("confirm the curve") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.equalizer, Some(setting));
        assert_eq!(state.equalizer_left, Some(setting));
        assert_eq!(state.equalizer_right, Some(setting));
        assert_eq!(
            script.outbound_bodies(&EQUALIZER_COMMAND),
            vec![LEGACY_EQ_WRITE.to_vec()],
            "the outgoing curve is the legacy golden body"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_confirm_an_equalizer_write_from_one_changed_channel() {
        let setting = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: LEGACY_CURVE,
        };
        // The requested curve reached the first channel only; the second one
        // still carries the absent marker.
        let mut first_only = LEGACY_EQ_STATE.to_vec();
        first_only[38..40].copy_from_slice(&1_u16.to_le_bytes());
        first_only[40..50].copy_from_slice(&[160, 130, 140, 140, 160, 160, 160, 140, 120, 0]);
        let script = Script::new(
            None,
            vec![
                LEGACY_EQ_STATE.to_vec(),
                LEGACY_EQ_STATE.to_vec(),
                first_only,
            ],
            true,
        );
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(setting),
                        ..Default::default()
                    },
                ))
                .expect("queue the curve"),
        )
        .await;
        assert!(
            matches!(
                result,
                Err(CommandError::PresetMismatch {
                    field: PresetFieldMismatch::Equalizer { .. },
                    ..
                })
            ),
            "a single-channel read-back must not confirm the write: {result:?}"
        );
        assert_eq!(script.outbound_bodies(&EQUALIZER_COMMAND).len(), 1);
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_an_equalizer_write_while_the_earbuds_are_disconnected() {
        let setting = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: LEGACY_CURVE,
        };
        let preset = openscl4_session::QuickPresetValues {
            equalizer: Some(setting),
            ..Default::default()
        };
        // The confirmed snapshot already reports a missing earbud, so the
        // command is rejected before any frame is read or written.
        let disconnected = edited(frame_body(D1202_STATE), &[(1, 0)]);
        let script = Script::new(None, vec![disconnected], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(preset))
                .err(),
            Some(DispatchError::EqualizerUnavailable),
            "the confirmed snapshot already reports the missing earbud"
        );
        assert!(script.outbound_bodies(&EQUALIZER_COMMAND).is_empty());
        handle.close().await.expect("close the session");

        // TWS disconnects between the accepted command and the fresh state read
        // before the write: the frame must not be sent.
        let connected = frame_body(D1202_STATE).to_vec();
        let disconnected = edited(&connected, &[(1, 0)]);
        let script = Script::new(None, vec![connected, disconnected], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(preset))
                .expect("queue the curve"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::EqualizerUnavailable))
        );
        assert!(
            script.outbound_bodies(&EQUALIZER_COMMAND).is_empty(),
            "a rejected write must not reach the transport"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_an_equalizer_write_when_the_tws_status_is_unknown() {
        let setting = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: LEGACY_CURVE,
        };
        let preset = openscl4_session::QuickPresetValues {
            equalizer: Some(setting),
            ..Default::default()
        };

        // The confirmed snapshot reports an unrecognized TWS byte. Only a
        // confirmed connection admits the equalizer write, so the command is
        // rejected before the fresh state read.
        let unknown = edited(frame_body(D1202_STATE), &[(1, 2)]);
        let script = Script::new(None, vec![unknown], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(preset))
                .err(),
            Some(DispatchError::EqualizerUnavailable),
            "an unknown confirmed TWS status cannot admit the write"
        );
        assert_eq!(
            state_reads(&script),
            1,
            "an unknown confirmed TWS status must reject before the fresh read"
        );
        assert!(script.outbound_bodies(&EQUALIZER_COMMAND).is_empty());
        handle.close().await.expect("close the session");

        // TWS status becomes unknown between the accepted command and the fresh
        // state read before the write: the frame must not be sent.
        let connected = frame_body(D1202_STATE).to_vec();
        let unknown = edited(&connected, &[(1, 2)]);
        let script = Script::new(None, vec![connected, unknown], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(preset))
                .expect("queue the curve"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::EqualizerUnavailable))
        );
        assert!(
            script.outbound_bodies(&EQUALIZER_COMMAND).is_empty(),
            "a rejected write must not reach the transport"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_confirm_dual_connections_from_an_unknown_flag() {
        // Requesting the disabled flag must not be confirmed by an unrecognized
        // `0B84` byte that decodes to the same value as disabled.
        let disabled = edited(frame_body(D1202_STATE), &[(131, 0)]);
        let unknown = edited(&disabled, &[(131, 2)]);
        let script = Script::new(None, vec![disabled.clone(), disabled, unknown], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(false))
                .expect("queue the multipoint disable"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::DualConnectionsMismatch {
                requested: false,
                observed: None,
            })
        );
        assert_eq!(
            script.outbound_bodies(&DUAL_CONNECTIONS_WRITE_COMMAND),
            vec![vec![0]],
            "the legacy multipoint body is the disabled flag"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_confirm_spatial_audio_from_an_unknown_read_back() {
        // The state before the disable reports spatial audio enabled in Music.
        let before = edited(&LEGACY_EQ_STATE, &[(137, 1), (138, 0)]);
        let requested = SpatialAudioWrite {
            enabled: false,
            mode: Some(SpatialAudioMode::Music),
            music_mode: None,
        };
        // Both an unrecognized enabled flag and an unrecognized mode decode to
        // the value a confirmed disabled Music request would carry.
        for after in [
            edited(&before, &[(137, 2)]),
            edited(&before, &[(137, 0), (138, 1)]),
        ] {
            let script = Script::new(None, vec![before.clone(), before.clone(), after], true);
            let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
            ready(&handle).await;
            let result = wait(
                handle
                    .dispatch(SessionCommand::SetSpatialAudio(requested))
                    .expect("queue the disable"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::SpatialAudioMismatch {
                    requested,
                    observed: None,
                }),
                "an unknown spatial audio field must not confirm the write"
            );
            assert_eq!(script.outbound_bodies(&EQUALIZER_COMMAND).len(), 1);
            assert!(script.outbound_bodies(&SPATIAL_AUDIO_COMMAND).is_empty());
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn spatial_audio_disable_preserves_the_hear_id_on_replay() {
        // The reported state has HearID enabled and every hear-id field differs
        // from the legacy vector, so a body that drops a field cannot match.
        let mut before = LEGACY_EQ_STATE.to_vec();
        before[61] = 1;
        let hear_id_volume: [u8; 20] = std::array::from_fn(|index| 121 + index as u8);
        let hear_id_time: [u8; 4] = [1, 2, 3, 4];
        let hear_id_genre: [u8; 2] = [7, 0];
        before[62..82].copy_from_slice(&hear_id_volume);
        before[82..86].copy_from_slice(&hear_id_time);
        before[107..109].copy_from_slice(&hear_id_genre);
        let after = edited(&before, &[(137, 0)]);
        let script = Script::new(None, vec![before.clone(), before, after], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
                }))
                .expect("queue the disable"),
        )
        .await
        .expect("confirm the disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Gaming,
                music_mode: None,
            })
        );

        // The legacy disable path keeps the reported HearID fields enabled and
        // uses the hear-id curve as the active curve.
        let outbound = script.outbound_bodies(&EQUALIZER_COMMAND);
        assert_eq!(outbound.len(), 1);
        let mut expected = LEGACY_SPATIAL_DISABLE_WRITE.to_vec();
        expected[2..4].copy_from_slice(&hear_id_genre);
        expected[26] = 1;
        expected[27..47].copy_from_slice(&hear_id_volume);
        expected[47..51].copy_from_slice(&hear_id_time);
        for (index, band) in hear_id_volume.iter().enumerate() {
            expected[72 + index * 2] = *band;
        }
        assert_eq!(
            outbound[0], expected,
            "the disable frame must echo the enabled HearID fields"
        );
        assert!(script.outbound_bodies(&SPATIAL_AUDIO_COMMAND).is_empty());
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_composite_spatial_transition_as_a_typed_error() {
        // The legacy path changes the mode with a separate enabling frame before
        // the equalizer reset, so the one-frame disable cannot express both. The
        // session reports the typed model error and sends no write frame; the
        // two-step transition is recorded as a parity blocker.
        let before = LEGACY_EQ_STATE.to_vec();
        let script = Script::new(None, vec![before], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Movie),
                    music_mode: None,
                }))
                .expect("queue the composite transition"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidSpatialAudioWrite))
        );
        assert!(script.outbound_bodies(&EQUALIZER_COMMAND).is_empty());
        assert!(script.outbound_bodies(&SPATIAL_AUDIO_COMMAND).is_empty());
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn spatial_audio_enable_and_mode_selection_use_the_legacy_frames() {
        let before = LEGACY_SPATIAL_OFF_STATE.to_vec();
        let enabled_music = edited(&before, &[(137, 1), (138, 0)]);
        let enabled_movie = edited(&enabled_music, &[(138, 2)]);
        let script = Script::new(
            None,
            vec![
                before.clone(),
                before,
                enabled_music.clone(),
                enabled_music.clone(),
                enabled_movie,
            ],
            true,
        );
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: true,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                }))
                .expect("queue the enable"),
        )
        .await
        .expect("confirm the enable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: None,
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: true,
                    mode: Some(SpatialAudioMode::Movie),
                    music_mode: None,
                }))
                .expect("queue the mode change"),
        )
        .await
        .expect("confirm the mode change") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Movie,
                music_mode: None,
            })
        );
        assert_eq!(
            script.outbound_bodies(&SPATIAL_AUDIO_COMMAND),
            vec![vec![1, 0, 0], vec![1, 0, 2]],
            "mode selection uses the same enabling frame with the model mode"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn spatial_audio_disable_uses_the_legacy_equalizer_path() {
        let before = LEGACY_EQ_STATE.to_vec();
        let after = edited(&before, &[(137, 0)]);
        let script = Script::new(None, vec![before.clone(), before, after], true);
        let (handle, script) = start(script, Some(D1202C_SERVICE_ID)).await;
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
                }))
                .expect("queue the disable"),
        )
        .await
        .expect("confirm the disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Gaming,
                music_mode: None,
            })
        );
        assert_eq!(
            script.outbound_bodies(&EQUALIZER_COMMAND),
            vec![LEGACY_SPATIAL_DISABLE_WRITE.to_vec()],
            "the disable frame is the legacy equalizer path, not 10 81"
        );
        assert!(script.outbound_bodies(&SPATIAL_AUDIO_COMMAND).is_empty());
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_dual_connections_from_a_fresh_read_back() {
        let mut disabled = frame_body(D1202_STATE).to_vec();
        disabled[131] = 0;
        let enabled = edited(&disabled, &[(131, 1)]);
        let script = Script::new(None, vec![disabled.clone(), disabled, enabled], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(true))
                .expect("queue the multipoint enable"),
        )
        .await
        .expect("confirm the multipoint enable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.dual_connections_enabled(), Some(true));
        assert_eq!(
            script.outbound_bodies(&DUAL_CONNECTIONS_WRITE_COMMAND),
            vec![vec![1]],
            "the legacy multipoint body is the enabled flag"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_auto_power_off_from_a_fresh_read_back() {
        for (service, fixture) in family_fixtures() {
            let before = frame_body(fixture).to_vec();
            let duration = before[133];
            let disabled = edited(&before, &[(132, 0)]);
            let enabled = edited(&disabled, &[(132, 1), (133, 3)]);
            let script = Script::new(
                None,
                vec![before.clone(), before, disabled.clone(), disabled, enabled],
                true,
            );
            let (handle, script) = start(script, Some(service)).await;
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        openscl4_session::AutoPowerOffSetting::Disabled,
                    ))
                    .expect("queue disable"),
            )
            .await
            .expect("confirm disable") else {
                panic!("expected an applied outcome");
            };
            assert_eq!(
                state.auto_power_off,
                Some(openscl4_session::AutoPowerOff {
                    enabled: false,
                    duration,
                })
            );
            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        openscl4_session::AutoPowerOffSetting::Enabled(3),
                    ))
                    .expect("queue enable"),
            )
            .await
            .expect("confirm enable") else {
                panic!("expected an applied outcome");
            };
            assert_eq!(
                state.auto_power_off,
                Some(openscl4_session::AutoPowerOff {
                    enabled: true,
                    duration: 3,
                })
            );
            assert_eq!(
                script.outbound_bodies(&AUTO_POWER_OFF_COMMAND),
                vec![vec![0, duration], vec![1, 3]]
            );
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_spatial_audio_on_a_model_without_the_capability() {
        let handle = SessionRunner::start(VirtualA3028, target(None));
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3028);
        let result = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: true,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                }))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidSpatialAudioWrite))
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_every_write_when_the_family_state_is_incompatible() {
        let identity = identity_body(b"1202TEST00000000");
        let mut body = frame_body(D1202_STATE).to_vec();
        // An airplane-mode byte cannot belong to this family's state.
        body[119] = 3;
        let script = Script::new(Some(identity.to_vec()), vec![body], false);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("identity and state deadline")
            .expect("read-only view");
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::D1202),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetAmbientSoundMode(
                    SoundMode::NoiseCanceling
                ))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: true,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                }))
                .err(),
            Some(DispatchError::ReadOnly)
        );
        assert!(script.outbound_bodies(&AMBIENT_MODE_COMMAND).is_empty());
        assert!(script.outbound_bodies(&SPATIAL_AUDIO_COMMAND).is_empty());
        handle.close().await.expect("close the read-only session");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_ldac_after_the_dedicated_read_and_an_agreeing_snapshot() {
        let before = frame_body(D1202_STATE).to_vec();
        assert_eq!(before[130], 0, "the measured state reports LDAC disabled");
        let applied = edited(&before, &[(130, 1)]);
        let script =
            Script::new(None, vec![before.clone(), before, applied], false).with_flag_reply(&[1]);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue the LDAC enable"),
        )
        .await
        .expect("confirm the LDAC enable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.ldac_enabled(), Some(true));
        assert_eq!(
            script.outbound_bodies(&LDAC_COMMAND),
            vec![vec![1]],
            "the legacy LDAC write body is the requested flag"
        );
        assert_eq!(
            script.outbound_bodies(&LDAC_STATE_COMMAND),
            vec![Vec::<u8>::new()],
            "the dedicated 01 7F request confirms the flag"
        );
        let commands = script.commands();
        let write = commands
            .iter()
            .position(|command| *command == LDAC_COMMAND)
            .expect("LDAC write");
        let targeted = commands
            .iter()
            .position(|command| *command == LDAC_STATE_COMMAND)
            .expect("dedicated LDAC read");
        assert!(
            write < targeted,
            "the dedicated read follows the write: {commands:?}"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_ldac_reply_does_not_confirm_the_write() {
        let before = frame_body(D1202_STATE).to_vec();
        let applied = edited(&before, &[(130, 1)]);
        // The dedicated request answers with an unrecognized byte, and the
        // snapshot would agree if it were allowed to confirm the write.
        let script = Script::new(None, vec![before.clone(), before, applied], false)
            .with_flag_reply(&[0xfe]);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue the LDAC enable"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::LdacMismatch {
                requested: true,
                observed: None,
            }),
            "an unknown 01 7F byte must not confirm either direction"
        );
        assert_eq!(
            script.outbound_bodies(&LDAC_COMMAND).len(),
            1,
            "the write is sent once"
        );
        assert_eq!(
            state_of(&handle).ldac_enabled(),
            Some(false),
            "the contradictory snapshot is never published as applied"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn a_contradicting_ldac_snapshot_is_unconfirmed() {
        let before = frame_body(D1202_STATE).to_vec();
        // The dedicated request confirms the flag, but the snapshot keeps the
        // old value: the snapshot is the source of truth, so the write must not
        // be reported as applied with an opposite state.
        let script = Script::new(None, vec![before.clone(), before], false).with_flag_reply(&[1]);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue the LDAC enable"),
        )
        .await;
        assert!(
            matches!(
                result,
                Err(CommandError::Unconfirmed(
                    openscl4_session::SessionError::Timeout(openscl4_session::IoStage::Receive)
                ))
            ),
            "a snapshot that never agrees leaves the write unconfirmed: {result:?}"
        );
        assert_eq!(
            state_of(&handle).ldac_enabled(),
            Some(false),
            "the published snapshot stays the source of truth"
        );
        assert!(
            state_reads(&script) > 1,
            "the contradicting snapshot is re-read until the deadline"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn ldac_write_from_an_unknown_state_is_rejected_before_a_frame() {
        let unknown = edited(frame_body(D1202_STATE), &[(130, 0xfe)]);
        let script = Script::new(None, vec![unknown], false);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue the LDAC enable"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidLdacWrite))
        );
        assert!(script.outbound_bodies(&LDAC_COMMAND).is_empty());
        assert!(script.outbound_bodies(&LDAC_STATE_COMMAND).is_empty());
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_touch_tone_and_low_battery_prompt_from_a_state_read() {
        let before = frame_body(D1202_STATE).to_vec();
        assert_eq!(before[128], 1, "the measured state reports touch tone on");
        assert_eq!(
            before[129], 1,
            "the measured state reports the low battery prompt on"
        );
        let touch_off = edited(&before, &[(128, 0)]);
        let both_off = edited(&touch_off, &[(129, 0)]);
        let script = Script::new(
            None,
            vec![
                before.clone(),
                before,
                touch_off.clone(),
                touch_off,
                both_off,
            ],
            false,
        );
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetTouchTone(false))
                .expect("queue the touch tone disable"),
        )
        .await
        .expect("confirm the touch tone disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.touch_tone, Some(false));

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLowBatteryPrompt(false))
                .expect("queue the prompt disable"),
        )
        .await
        .expect("confirm the prompt disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.settings.low_battery_prompt, Some(false));
        assert_eq!(
            script.outbound_bodies(&TOUCH_TONE_COMMAND),
            vec![vec![0]],
            "the legacy touch tone body is the flag byte"
        );
        assert_eq!(
            script.outbound_bodies(&LOW_BATTERY_PROMPT_COMMAND),
            vec![vec![0]],
            "the legacy prompt body is the flag byte"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn flag_writes_from_unknown_states_are_rejected_before_a_frame() {
        for (offset, wire_command, expected) in [
            (128, TOUCH_TONE_COMMAND, ModelError::InvalidTouchToneWrite),
            (
                129,
                LOW_BATTERY_PROMPT_COMMAND,
                ModelError::InvalidLowBatteryPromptWrite,
            ),
        ] {
            let unknown = edited(frame_body(D1202_STATE), &[(offset, 0xfe)]);
            let script = Script::new(None, vec![unknown], false);
            let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
            ready(&handle).await;
            if offset == 128 {
                assert_eq!(
                    handle.dispatch(SessionCommand::SetTouchTone(true)).err(),
                    Some(DispatchError::TouchToneUnavailable),
                    "the confirmed snapshot does not report the touch-tone flag"
                );
            } else {
                let result = wait(
                    handle
                        .dispatch(SessionCommand::SetLowBatteryPrompt(true))
                        .expect("queue the flag write"),
                )
                .await;
                assert_eq!(result, Err(CommandError::Model(expected)));
            }
            assert!(script.outbound_bodies(&wire_command).is_empty());
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_high_volume_write_and_its_refresh_rate_from_state_reads() {
        let before = frame_body(D1202_STATE).to_vec();
        assert_eq!(&before[134..137], &[0, 90, 0]);
        let limit_applied = edited(&before, &[(134, 1), (135, 95)]);
        let refresh_applied = edited(&limit_applied, &[(136, 1)]);
        let script = Script::new(
            None,
            vec![
                before.clone(),
                before,
                limit_applied.clone(),
                limit_applied,
                refresh_applied,
            ],
            false,
        );
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLimitHighVolume {
                    enabled: true,
                    db_limit: 95,
                })
                .expect("queue the limiter write"),
        )
        .await
        .expect("confirm the limiter write") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.settings.limit_high_volume,
            Some(openscl4_session::LimitHighVolume {
                enabled: true,
                db_limit: 95,
                refresh_rate: openscl4_session::VolumeLimitRefreshRate::RealTime,
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLimitHighVolumeRefreshRate(
                    openscl4_session::VolumeLimitRefreshRate::TenSeconds,
                ))
                .expect("queue the refresh rate write"),
        )
        .await
        .expect("confirm the refresh rate write") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.settings.limit_high_volume,
            Some(openscl4_session::LimitHighVolume {
                enabled: true,
                db_limit: 95,
                refresh_rate: openscl4_session::VolumeLimitRefreshRate::TenSeconds,
            })
        );
        assert_eq!(
            script.outbound_bodies(&LIMIT_HIGH_VOLUME_COMMAND),
            vec![vec![1, 95]],
            "20 82 carries the enable flag and the decibel limit"
        );
        assert_eq!(
            script.outbound_bodies(&LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND),
            vec![vec![1]],
            "20 81 carries the reading refresh rate"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn high_volume_write_from_an_unknown_state_is_rejected_before_a_frame() {
        for offset in [134, 136] {
            let unknown = edited(frame_body(D1202_STATE), &[(offset, 0xfe)]);
            let script = Script::new(None, vec![unknown], false);
            let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
            ready(&handle).await;
            for command in [
                SessionCommand::SetLimitHighVolume {
                    enabled: true,
                    db_limit: 95,
                },
                SessionCommand::SetLimitHighVolumeRefreshRate(
                    openscl4_session::VolumeLimitRefreshRate::RealTime,
                ),
            ] {
                let result = wait(handle.dispatch(command).expect("queue the limiter write")).await;
                assert_eq!(
                    result,
                    Err(CommandError::Model(ModelError::InvalidLimitHighVolumeWrite)),
                    "offset {offset}"
                );
            }
            assert!(
                script
                    .outbound_bodies(&LIMIT_HIGH_VOLUME_COMMAND)
                    .is_empty()
            );
            assert!(
                script
                    .outbound_bodies(&LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND)
                    .is_empty()
            );
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_peer_list_and_publishes_only_connection_flags() {
        let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], false);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let peers = handle
            .dual_connections_peers()
            .expect("the enabled multipoint flag starts the conditional read");
        assert_eq!(
            peers.iter().map(|peer| peer.connected).collect::<Vec<_>>(),
            [true, false]
        );
        // The public entry carries an opaque identity instead of an address or
        // a name, and each listed peer has its own.
        assert_ne!(peers[0].id, peers[1].id);
        let debug = format!("{peers:?}");
        assert_eq!(
            debug,
            "[DualConnectionsPeer { id: <redacted-peer-id>, connected: true }, DualConnectionsPeer { id: <redacted-peer-id>, connected: false }]",
            "the published form carries connection states and opaque identities only"
        );
        assert_eq!(
            script
                .commands()
                .iter()
                .filter(|command| **command == PEERS_COMMAND)
                .count(),
            1,
            "the list is read once for the connection"
        );
        handle.close().await.expect("close the session");
    }

    /// The opaque identity of the peer at `slot` of the confirmed list.
    fn peer_id(handle: &SessionHandle, slot: usize) -> PeerId {
        handle
            .dual_connections_peers()
            .expect("the confirmed peer list")
            .get(slot)
            .expect("the requested position")
            .id
    }

    /// The published connection flags of the current peer list.
    fn peer_flags(handle: &SessionHandle) -> Option<Vec<bool>> {
        handle
            .dual_connections_peers()
            .map(|peers| peers.iter().map(|peer| peer.connected).collect())
    }

    /// An opaque identity of a peer this session never confirmed.
    fn unlisted_peer_id() -> PeerId {
        let page = openscl4_models::decode_dual_connections_page(&[
            1, 1, 0x28, 1, 0x02, 0x17, 0x22, 0x33, 0x44, 0x99,
        ])
        .expect("a synthetic page with an unlisted peer");
        page.peers()[0].id
    }

    #[tokio::test(start_paused = true)]
    async fn collects_peer_pages_in_any_order_and_ignores_conflicts() {
        let conflicting = [
            3, 2, 40, 0, 2, 17, 34, 51, 68, 103, b'X', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        let malformed = [1, 1, 7, 1, 2, 17, 34, 51, 68, 85];
        for pages in [
            vec![&PEER_PAGE_TWO[..], &PEER_PAGE_ONE[..]],
            vec![
                &PEER_PAGE_ONE[..],
                &PEER_PAGE_ONE[..],
                &PEER_PAGE_TWO[..],
                &PEER_PAGE_TWO[..],
            ],
            vec![
                &PEER_PAGE_ONE[..],
                &conflicting[..],
                &malformed[..],
                &PEER_PAGE_TWO[..],
            ],
        ] {
            let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], false)
                .with_peer_pages(&pages);
            let (handle, _) = start(script, Some(D1202_SERVICE_ID)).await;
            ready(&handle).await;
            assert_eq!(
                peer_flags(&handle),
                Some(vec![true, false]),
                "pages {pages:?}"
            );
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_incomplete_peer_page_sequence_publishes_no_list() {
        let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], false)
            .with_peer_pages(&[&PEER_PAGE_ONE]);
        let (handle, _) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "an incomplete page sequence never publishes a partial list"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn refreshes_the_peer_list_after_a_confirmed_enable() {
        let mut disabled = frame_body(D1202_STATE).to_vec();
        disabled[131] = 0;
        let enabled = edited(&disabled, &[(131, 1)]);
        let script = Script::new(None, vec![disabled.clone(), disabled, enabled], true)
            .with_peer_pages(&[&PEER_PAGE_ONE, &PEER_PAGE_TWO]);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        assert_eq!(handle.dual_connections_peers(), None);

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(true))
                .expect("queue the multipoint enable"),
        )
        .await
        .expect("confirm the multipoint enable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.dual_connections_enabled(), Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true, false]),
            "the confirmed enable reports after the refreshed list is read"
        );
        assert_eq!(
            script
                .commands()
                .iter()
                .filter(|command| **command == PEERS_COMMAND)
                .count(),
            1
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn drops_the_peer_list_after_a_confirmed_disable() {
        let enabled = frame_body(D1202_STATE).to_vec();
        let disabled = edited(&enabled, &[(131, 0)]);
        let script = Script::new(None, vec![enabled.clone(), enabled, disabled], true);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        assert!(
            handle.dual_connections_peers().is_some(),
            "the initial enabled state reads the list"
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(false))
                .expect("queue the multipoint disable"),
        )
        .await
        .expect("confirm the multipoint disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.dual_connections_enabled(), Some(false));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "the list of the previous multipoint session is dropped"
        );
        assert_eq!(
            script
                .commands()
                .iter()
                .filter(|command| **command == PEERS_COMMAND)
                .count(),
            1,
            "a disable never starts another peer read"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn forgets_a_peer_and_confirms_it_from_a_fresh_list() {
        let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], true)
            .with_peer_pages(&[&PEER_PAGE_ONE, &PEER_PAGE_TWO])
            .with_peer_pages(&[&PEER_PAGE_AFTER_FORGET]);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        assert_eq!(
            handle.dual_connections_peers().map(|peers| peers.len()),
            Some(2)
        );
        let second = peer_id(&handle, 1);

        let CommandOutcome::Applied(_) = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the forget"),
        )
        .await
        .expect("confirm the forget") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            peer_flags(&handle),
            Some(vec![true]),
            "the re-read list confirms the removed peer"
        );
        assert_eq!(
            script.outbound_bodies(&FORGET_COMMAND),
            vec![SECOND_PEER_ADDRESS.to_vec()],
            "the forget body addresses the confirmed position"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_checks_the_list_when_the_ack_is_missing() {
        let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], false)
            .with_peer_pages(&[&PEER_PAGE_ONE, &PEER_PAGE_TWO])
            .with_peer_pages(&[&PEER_PAGE_AFTER_FORGET]);
        let (handle, _) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let CommandOutcome::Applied(_) = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the forget"),
        )
        .await
        .expect("a missing acknowledgement is replaced by the independent list read") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(peer_flags(&handle), Some(vec![true]));
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_reports_a_mismatch_when_the_peer_is_still_listed() {
        let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], true)
            .with_peer_pages(&[&PEER_PAGE_ONE, &PEER_PAGE_TWO])
            .with_peer_pages(&[&PEER_PAGE_ONE, &PEER_PAGE_TWO]);
        let (handle, _) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let result = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the forget"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::PeerListMismatch {
                position: 1,
                expected: 1,
                observed: 2,
            })
        );
        assert_eq!(
            handle.dual_connections_peers().map(|peers| peers.len()),
            Some(2),
            "the device's re-read list stays the source of truth"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn peer_actions_are_rejected_before_transmission_without_a_confirmed_list() {
        let mut disabled = frame_body(D1202_STATE).to_vec();
        disabled[131] = 0;
        let script = Script::new(None, vec![disabled], false);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerListUnavailable)
        );
        // Legacy sends connect and disconnect without a response and no
        // measured acknowledgement contract exists, so the session refuses.
        for command in [
            SessionCommand::ConnectPeer {
                id: unlisted_peer_id(),
            },
            SessionCommand::DisconnectPeer {
                id: unlisted_peer_id(),
            },
        ] {
            assert_eq!(
                handle.dispatch(command).err(),
                Some(DispatchError::UnconfirmedPeerAction)
            );
        }
        assert!(
            !script
                .commands()
                .iter()
                .any(|command| matches!(command, [0x0b, 0x81..=0x83])),
            "a refused peer action never reaches the transport"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn a_forget_with_an_unlisted_peer_id_is_rejected() {
        let script = Script::new(None, vec![frame_body(D1202_STATE).to_vec()], false);
        let (handle, script) = start(script, Some(D1202_SERVICE_ID)).await;
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerNotFound)
        );
        assert!(!script.commands().contains(&FORGET_COMMAND));
        handle.close().await.expect("close the session");
    }

    fn family_fixtures() -> [([u8; 16], &'static [u8]); 2] {
        [
            (D1202_SERVICE_ID, D1202_STATE),
            (D1202C_SERVICE_ID, D1202C_STATE),
        ]
    }

    fn frame_body(fixture: &[u8]) -> &[u8] {
        &fixture[9..fixture.len() - 1]
    }

    fn identity_body(serial: &[u8; 16]) -> [u8; 26] {
        let mut identity = [0u8; 26];
        identity[10..26].copy_from_slice(serial);
        identity
    }

    fn target_wire(mode: SoundMode) -> u8 {
        match mode {
            SoundMode::NoiseCanceling => 0,
            SoundMode::Transparency => 1,
            SoundMode::Normal => 2,
            SoundMode::AirplaneMode => 3,
        }
    }

    /// Applies the documented offsets of the measured D1202 state layout.
    fn edited(base: &[u8], offsets: &[(usize, u8)]) -> Vec<u8> {
        let mut body = base.to_vec();
        for &(offset, value) in offsets {
            body[offset] = value;
        }
        body
    }

    /// Number of fresh state reads the session requested from the script.
    fn state_reads(script: &Script) -> usize {
        script
            .commands()
            .iter()
            .filter(|command| **command == STATE_COMMAND)
            .count()
    }

    /// Builds the state a legacy `03 87` write should produce from
    /// [`LEGACY_EQ_STATE`]: both equalizer channels carry the requested curve.
    fn apply_equalizer(base: &[u8], setting: &EqualizerSetting) -> Vec<u8> {
        let bands = setting.volume_adjustments.map(|gain| (gain + 120) as u8);
        edited(
            base,
            &[
                (38, setting.preset_id.to_le_bytes()[0]),
                (39, setting.preset_id.to_le_bytes()[1]),
            ],
        )
        .into_iter()
        .enumerate()
        .map(|(index, byte)| match index {
            40..=49 => bands[index - 40],
            50..=59 => bands[index - 50],
            _ => byte,
        })
        .collect()
    }

    async fn start(script: Script, service: Option<[u8; 16]>) -> (SessionHandle, Script) {
        // Every script that syncs a multipoint-enabled state needs a fixed
        // peer-list response. A test that deliberately withholds or varies the
        // pages queues its own entry first and opts out of this default.
        let script = if script
            .inner
            .lock()
            .expect("script lock")
            .peer_pages
            .is_empty()
        {
            script.with_peer_pages(&[&PEER_PAGE_ONE, &PEER_PAGE_TWO])
        } else {
            script
        };
        let handle = SessionRunner::start(script.clone(), target(service));
        (handle, script)
    }

    fn target(service: Option<[u8; 16]>) -> ConnectTarget {
        match service {
            Some(service) => {
                ConnectTarget::from_mac(RedactedMac::from_octets([0; 6])).with_service(service)
            }
            None => ConnectTarget::from_mac(RedactedMac::from_octets([0; 6])),
        }
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = tokio::time::timeout(Duration::from_secs(10), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    async fn wait(
        pending: openscl4_session::PendingCommand,
    ) -> Result<CommandOutcome, CommandError> {
        tokio::time::timeout(Duration::from_secs(30), pending.wait())
            .await
            .expect("command deadline")
    }

    /// The current confirmed state, read from the published view.
    fn state_of(handle: &SessionHandle) -> DeviceState {
        let view = handle.subscribe();
        let view = view.borrow();
        match view.connection {
            ConnectionState::Ready(state) => state,
            other => panic!("expected a confirmed state: {other:?}"),
        }
    }

    /// The fixed response script one session test is allowed to use.
    ///
    /// Outgoing frames are recorded and compared against checked-in legacy
    /// goldens; incoming states and acknowledgements are fixed frames from this
    /// script, never derived from the codec under test.
    #[derive(Clone)]
    struct Script {
        inner: Arc<Mutex<ScriptInner>>,
    }

    struct ScriptInner {
        identity: Option<Vec<u8>>,
        states: VecDeque<Vec<u8>>,
        acknowledge_writes: bool,
        /// One entry per `0B 01` request: the page bodies concatenated into one
        /// response. An empty queue leaves the request unanswered.
        peer_pages: VecDeque<Vec<Vec<u8>>>,
        /// One entry per `01 7F` request: the fixed reply body.
        flag_replies: VecDeque<Vec<u8>>,
        outbound: Vec<[u8; 2]>,
        outbound_bodies: Vec<([u8; 2], Vec<u8>)>,
    }

    impl Script {
        fn new(identity: Option<Vec<u8>>, states: Vec<Vec<u8>>, acknowledge_writes: bool) -> Self {
            Self {
                inner: Arc::new(Mutex::new(ScriptInner {
                    identity,
                    states: states.into(),
                    acknowledge_writes,
                    peer_pages: VecDeque::new(),
                    flag_replies: VecDeque::new(),
                    outbound: Vec::new(),
                    outbound_bodies: Vec::new(),
                })),
            }
        }

        /// Answers the next `0B 01` request with the given fixed pages.
        fn with_peer_pages(self, pages: &[&[u8]]) -> Self {
            self.inner
                .lock()
                .expect("script lock")
                .peer_pages
                .push_back(pages.iter().map(|page| page.to_vec()).collect());
            self
        }

        /// Answers the next `01 7F` request with the given fixed body.
        fn with_flag_reply(self, body: &[u8]) -> Self {
            self.inner
                .lock()
                .expect("script lock")
                .flag_replies
                .push_back(body.to_vec());
            self
        }

        fn commands(&self) -> Vec<[u8; 2]> {
            self.inner.lock().expect("script lock").outbound.clone()
        }

        fn outbound_bodies(&self, command: &[u8; 2]) -> Vec<Vec<u8>> {
            self.inner
                .lock()
                .expect("script lock")
                .outbound_bodies
                .iter()
                .filter(|(recorded, _)| recorded == command)
                .map(|(_, body)| body.clone())
                .collect()
        }
    }

    #[async_trait]
    impl TransportProvider for Script {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            Ok(Box::new(ScriptLink {
                script: self.clone(),
                decoder: FrameDecoder::default(),
            }))
        }
    }

    struct ScriptLink {
        script: Script,
        decoder: FrameDecoder,
    }

    impl TransportLink for ScriptLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (replies, receiver) = mpsc::unbounded_channel();
            (
                Box::new(ScriptTx {
                    script: self.script,
                    decoder: self.decoder,
                    replies,
                }),
                Box::new(ScriptRx(receiver)),
            )
        }
    }

    struct ScriptTx {
        script: Script,
        decoder: FrameDecoder,
        replies: mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait]
    impl LinkTx for ScriptTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                if frame.direction != Direction::Outbound {
                    continue;
                }
                let reply = {
                    let mut inner = self.script.inner.lock().expect("script lock");
                    inner.outbound.push(frame.command);
                    inner
                        .outbound_bodies
                        .push((frame.command, frame.body.to_vec()));
                    if frame.command == IDENTITY_COMMAND && frame.body.is_empty() {
                        inner.identity.clone().map(|identity| {
                            encode_frame(Direction::Inbound, IDENTITY_COMMAND, &identity)
                                .expect("identity frame")
                        })
                    } else if frame.command == STATE_COMMAND && frame.body.is_empty() {
                        let body = if inner.states.len() > 1 {
                            inner.states.pop_front().expect("non-empty script")
                        } else {
                            inner.states.front().cloned().expect("scripted state")
                        };
                        Some(encode_frame(Direction::Inbound, STATE_COMMAND, &body).expect("state"))
                    } else if frame.command == PEERS_COMMAND && frame.body.is_empty() {
                        inner.peer_pages.pop_front().map(|pages| {
                            let mut bytes = Vec::new();
                            for page in pages {
                                bytes.extend_from_slice(
                                    &encode_frame(Direction::Inbound, PEERS_COMMAND, &page)
                                        .expect("peer page"),
                                );
                            }
                            Bytes::from(bytes)
                        })
                    } else if frame.command == LDAC_STATE_COMMAND && frame.body.is_empty() {
                        inner.flag_replies.pop_front().map(|body| {
                            encode_frame(Direction::Inbound, LDAC_STATE_COMMAND, &body)
                                .expect("flag reply")
                        })
                    } else if inner.acknowledge_writes {
                        Some(encode_frame(Direction::Inbound, frame.command, &[]).expect("ack"))
                    } else {
                        None
                    }
                };
                if let Some(reply) = reply {
                    self.replies
                        .send(reply)
                        .map_err(|_| TransportError::Closed)?;
                }
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    struct ScriptRx(mpsc::UnboundedReceiver<Bytes>);

    #[async_trait]
    impl LinkRx for ScriptRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.ok_or(TransportError::Closed)
        }
    }
}
