#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::time::Duration;

    use bytes::Bytes;
    use openscl4_models::{
        A3954_AUTO_POWER_OFF, A3954_CASE_FEATURES, A3954_CASE_LANGUAGE, A3954_EQUALIZER_BANDS,
        A3954_EQUALIZER_BANDS_SECOND, A3954_EQUALIZER_PRESET, A3954_EQUALIZER_WRITE_BANDS,
        A3954_HEAR_ID_ENABLED, A3954_SOUND_LEAK_COMPENSATION, A3954_SPATIAL_AUDIO, AutoPowerOff,
        AutoPowerOffSetting, CaseFeatures, CaseLanguage, EqualizerSetting, ModelDriver, SoundMode,
        SoundModeSetting, SpatialAudio, SpatialAudioMode, SpatialAudioMusicMode, SpatialAudioWrite,
    };
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandOutcome, ConnectionState, DeviceState, PendingCommand, SessionCommand,
        SessionHandle, SessionRunner,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};
    use openscl4_transport_mock::VirtualSoundcoreDevice;
    use tokio::time::timeout;

    use super::capture_replay::Replay;

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];
    const CASE_FEATURES_COMMAND: [u8; 2] = [0x07, 0x87];
    const CASE_LANGUAGE_COMMAND: [u8; 2] = [0x07, 0x8A];
    const SPATIAL_AUDIO_COMMAND: [u8; 2] = [0x10, 0x81];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const SOUND_LEAK_COMPENSATION_COMMAND: [u8; 2] = [0x10, 0x9A];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];

    const IDENTITY: &[u8] = b"04.2904.29A3954DEMO0000000";
    const REFERENCE_STATE: &[u8] = include_bytes!("../../../data/a3954-legacy-state.bin");

    /// The curve from the legacy driver's `set_eq_packet` example: eight visible
    /// bands plus the two fixed bands the shared curve keeps at zero.
    const REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
    };

    /// The exact `03 87` body asserted by the legacy `set_eq_packet` test for
    /// `REFERENCE_CURVE` over the reference state.
    const REFERENCE_EQUALIZER_WRITE: [u8; 114] = [
        0xfe, 0xfe, 0x00, 0x00, 0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78, 0xb4,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78, 0x00, 0x00, 0x00, 0x91, 0x93, 0x8b,
        0x8d, 0x7a, 0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x8d, 0x7a, 0x6f, 0x69, 0x64,
        0x3c, 0x3c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x91, 0x93, 0x8b, 0x82, 0x7a, 0x85, 0x85, 0x72,
        0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x82, 0x7a, 0x85, 0x85, 0x72, 0x3c, 0x3c, 0xb4, 0x00, 0x78,
        0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x3c, 0x00, 0x78, 0x00,
        0x78, 0x00, 0xb4, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78,
        0x00, 0x3c, 0x00, 0x78, 0x00, 0x78, 0x00, 0x00, 0x00,
    ];

    /// Wire bytes of the first measured equalizer channel in the hear-id replay.
    const HEAR_ID_LEFT_CURVE: [u8; 10] =
        [0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78];
    /// Wire bytes of the second measured channel, deliberately different from
    /// the first so that copying one curve to both channels cannot match.
    const HEAR_ID_RIGHT_CURVE: [u8; 10] =
        [0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0xb4];
    /// The decoded gains of [`HEAR_ID_LEFT_CURVE`].
    const HEAR_ID_LEFT_GAINS: [i16; 10] = [60, 0, 0, 0, 0, 0, 0, -60, 0, 0];
    /// The decoded gains of [`HEAR_ID_RIGHT_CURVE`].
    const HEAR_ID_RIGHT_GAINS: [i16; 10] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 60];

    /// Independent re-derivation of the legacy `set_equalizer_configuration`
    /// call in `handle_spatial_audio` for the hear-id-enabled replay state: the
    /// state's preset and genre, both of its different channel curves, the
    /// hear-id block with its enable flag, and the effective custom hear-id
    /// curve interleaved with zeroes.
    const HEAR_ID_EQUALIZER_RESEND: [u8; 114] = [
        0xfe, 0xfe, 0x00, 0x00, 0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0xb4, 0x00, 0x00, 0x01, 0x91, 0x93, 0x8b,
        0x8d, 0x7a, 0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x8d, 0x7a, 0x6f, 0x69, 0x64,
        0x3c, 0x3c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x91, 0x93, 0x8b, 0x82, 0x7a, 0x85, 0x85, 0x72,
        0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x82, 0x7a, 0x85, 0x85, 0x72, 0x3c, 0x3c, 0x91, 0x00, 0x93,
        0x00, 0x8b, 0x00, 0x82, 0x00, 0x7a, 0x00, 0x85, 0x00, 0x85, 0x00, 0x72, 0x00, 0x3c, 0x00,
        0x3c, 0x00, 0x91, 0x00, 0x93, 0x00, 0x8b, 0x00, 0x82, 0x00, 0x7a, 0x00, 0x85, 0x00, 0x85,
        0x00, 0x72, 0x00, 0x3c, 0x00, 0x3c, 0x00, 0x00, 0x00,
    ];

    #[tokio::test(start_paused = true)]
    async fn reads_the_legacy_reference_state() {
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&reference_body())),
            ),
        ]));
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3954);
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(state.battery.left, Some(99));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(100));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("03.29".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|version| version.to_string()),
            Some("03.29".to_owned())
        );
        assert_eq!(
            state.firmware_case.map(|version| version.to_string()),
            Some("02.58".to_owned())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(
            state.sound_mode_setting(),
            Some(openscl4_session::SoundModeSetting {
                mode: SoundMode::Normal,
                position: 6,
            })
        );
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        assert_eq!(state.case_features, Some(CaseFeatures::default()));
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );
        assert_eq!(state.sound_leak_compensation, Some(false));
        assert_eq!(state.case_language, Some(CaseLanguage::English));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_legacy_equalizer_write_from_a_fresh_state_reply() {
        let initial = reference_body();
        let mut applied = initial.clone();
        // The legacy state modifier writes the curve to both channels, disables
        // hear id, and disables spatial audio.
        applied[A3954_EQUALIZER_PRESET].copy_from_slice(&0xfefeu16.to_le_bytes());
        let bands = [0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78];
        applied[A3954_EQUALIZER_BANDS].copy_from_slice(&bands);
        applied[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&bands);
        applied[A3954_HEAR_ID_ENABLED] = 0;
        applied[A3954_SPATIAL_AUDIO.start] = 0;

        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(EQUALIZER_COMMAND, &REFERENCE_EQUALIZER_WRITE), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        assert_eq!(
            ready(&handle).await.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );

        handle
            .set_eq_live(REFERENCE_CURVE)
            .expect("accept live curve");
        let confirmed = wait_for_equalizer(&handle, REFERENCE_CURVE).await;
        assert_eq!(confirmed.equalizer, Some(REFERENCE_CURVE));
        // The write duplicates the curve, so both measured channels confirm it.
        assert_eq!(confirmed.equalizer_left, Some(REFERENCE_CURVE));
        assert_eq!(confirmed.equalizer_right, Some(REFERENCE_CURVE));
        assert_eq!(
            confirmed.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn applies_and_restores_the_reference_curve_on_the_virtual_device() {
        let handle = SessionRunner::start(VirtualSoundcoreDevice, target());
        let initial = ready(&handle).await;
        assert_eq!(
            initial.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [18, 8, 0, 0, 0, 0, 0, 0, 0, 0],
            })
        );
        handle
            .set_eq_live(REFERENCE_CURVE)
            .expect("accept live curve");
        let changed = wait_for_equalizer(&handle, REFERENCE_CURVE).await;
        assert_eq!(changed.equalizer, Some(REFERENCE_CURVE));

        let original = initial.equalizer.expect("initial curve");
        handle.set_eq_live(original).expect("accept restore curve");
        let restored = wait_for_equalizer(&handle, original).await;
        assert_eq!(restored.equalizer, Some(original));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_the_equalizer_write_when_one_earbud_is_disconnected() {
        let mut body = reference_body();
        body[1] = 0;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        assert_eq!(ready(&handle).await.equalizer, None);
        assert_eq!(
            handle.set_eq_live(REFERENCE_CURVE),
            Err(openscl4_session::DispatchError::UnsupportedEqualizer)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn case_settings_stay_writable_while_only_one_earbud_is_connected() {
        // The measured TWS flag gates the equalizer only: the legacy case
        // modules stay available with one earbud connected.
        let mut body = reference_body();
        body[1] = 0;
        let mut chinese = body.clone();
        chinese[A3954_CASE_LANGUAGE] = 2;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (request(CASE_LANGUAGE_COMMAND, &[0x02]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&chinese))),
        ]));
        let state = ready(&handle).await;
        assert_eq!(state.tws_connected, Some(false));
        assert_eq!(state.equalizer, None);
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetCaseLanguage(CaseLanguage::Chinese))
                .expect("queue the case language"),
        )
        .await
        .expect("confirm the case language");
        assert_eq!(state.case_language, Some(CaseLanguage::Chinese));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_case_feature_writes_from_reference_replies() {
        let initial = reference_body();
        let target = CaseFeatures {
            atmospheric: false,
            remote_camera: false,
            find_device: false,
            case_spatial_audio: true,
        };
        let mut enabled = initial.clone();
        enabled[A3954_CASE_FEATURES].copy_from_slice(&target.bytes());
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(CASE_FEATURES_COMMAND, &[0x00, 0x00, 0x00, 0x01]),
                None,
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetCaseFeatures(target))
                .expect("queue case features"),
        )
        .await
        .expect("confirm case features");
        assert_eq!(state.case_features, Some(target));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_spatial_audio_writes_from_reference_replies() {
        let initial = reference_body();
        let target = SpatialAudio {
            enabled: true,
            mode: SpatialAudioMode::Music,
            music_mode: SpatialAudioMusicMode::Fixed,
        };
        let mut enabled = initial.clone();
        enabled[A3954_SPATIAL_AUDIO].copy_from_slice(&target.bytes());
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(SPATIAL_AUDIO_COMMAND, &[0x01, 0x01, 0x00]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: true,
                    mode: SpatialAudioMode::Music,
                }))
                .expect("queue spatial audio"),
        )
        .await
        .expect("confirm spatial audio");
        assert_eq!(state.spatial_audio, Some(target));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn disables_spatial_audio_by_resending_the_current_equalizer() {
        // The legacy state modifier sends the current equalizer configuration
        // (`03 87`) when spatial audio is turned off, never a `10 81` with the
        // enable flag unset. The curve write itself is the legacy
        // `set_eq_packet` reference body.
        let initial = reference_body();
        let mut with_curve = initial.clone();
        with_curve[A3954_EQUALIZER_PRESET].copy_from_slice(&REFERENCE_EQUALIZER_WRITE[0..2]);
        with_curve[A3954_EQUALIZER_BANDS]
            .copy_from_slice(&REFERENCE_EQUALIZER_WRITE[A3954_EQUALIZER_WRITE_BANDS][..10]);
        with_curve[A3954_EQUALIZER_BANDS_SECOND]
            .copy_from_slice(&REFERENCE_EQUALIZER_WRITE[A3954_EQUALIZER_WRITE_BANDS][10..]);
        // The legacy equalizer write disables hear id while the curve is in
        // effect; the disable path then resends that state unchanged.
        with_curve[A3954_HEAR_ID_ENABLED] = 0;
        let mut enabled = with_curve.clone();
        enabled[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x01, 0x00]);

        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The live curve write first, confirmed by the reference reply.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(EQUALIZER_COMMAND, &REFERENCE_EQUALIZER_WRITE), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&with_curve))),
            // Enabling spatial audio uses the measured `10 81` controls.
            (request(STATE_COMMAND, &[]), Some(inbound(&with_curve))),
            (
                request(SPATIAL_AUDIO_COMMAND, &[0x01, 0x01, 0x00]),
                Some(acknowledgement(SPATIAL_AUDIO_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            // Disabling resends the current equalizer, not `10 81`; the ACK
            // must be matched against the resolved `03 87` command.
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (
                request(EQUALIZER_COMMAND, &REFERENCE_EQUALIZER_WRITE),
                Some(acknowledgement(EQUALIZER_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&with_curve))),
        ]));
        let state = ready(&handle).await;
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );

        handle
            .set_eq_live(REFERENCE_CURVE)
            .expect("accept the reference curve");
        wait_for_equalizer(&handle, REFERENCE_CURVE).await;

        let CommandOutcome::Applied(enabled_state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: true,
                    mode: SpatialAudioMode::Music,
                }))
                .expect("queue spatial audio enable"),
        )
        .await
        .expect("confirm spatial audio enable");
        assert_eq!(
            enabled_state.spatial_audio,
            Some(SpatialAudio {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );

        let CommandOutcome::Applied(disabled_state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                }))
                .expect("queue spatial audio disable"),
        )
        .await
        .expect("confirm spatial audio disable");
        assert_eq!(
            disabled_state.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );
        assert_eq!(disabled_state.equalizer, Some(REFERENCE_CURVE));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn disables_spatial_audio_without_resetting_hear_id_or_the_curves() {
        // The legacy disable resends the current equalizer configuration
        // unchanged: the hear-id block keeps its enable flag and both measured
        // channel curves stay as reported. The common equalizer writer would
        // reset the flag to zero and copy the first curve to both channels.
        let initial = hear_id_enabled_state();
        let mut disabled = initial.clone();
        disabled[A3954_SPATIAL_AUDIO.start] = 0;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The write resolves against a fresh state.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(EQUALIZER_COMMAND, &HEAR_ID_EQUALIZER_RESEND),
                Some(acknowledgement(EQUALIZER_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        let state = ready(&handle).await;
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudio {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                }))
                .expect("queue the spatial audio disable"),
        )
        .await
        .expect("confirm the spatial audio disable");
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );
        // Both measured curves survive the resend unchanged.
        assert_eq!(
            state.equalizer_left,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: HEAR_ID_LEFT_GAINS,
            })
        );
        assert_eq!(
            state.equalizer_right,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: HEAR_ID_RIGHT_GAINS,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn applies_a_spatial_audio_mode_change_and_disable_as_two_confirmed_writes() {
        // Legacy applies the requested mode with an enable write before it
        // disables spatial audio by resending the equalizer configuration.
        let initial = hear_id_enabled_state();
        let mut mode_applied = initial.clone();
        mode_applied[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x01, 0x03]);
        let mut disabled = mode_applied.clone();
        disabled[A3954_SPATIAL_AUDIO.start] = 0;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The composite transition resolves against a fresh state and
            // first sends the enable command with the requested mode.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(SPATIAL_AUDIO_COMMAND, &[0x01, 0x01, 0x03]),
                Some(acknowledgement(SPATIAL_AUDIO_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&mode_applied))),
            // The confirmed mode then lets the disable step resolve; it reads
            // the state again and resends the equalizer configuration.
            (request(STATE_COMMAND, &[]), Some(inbound(&mode_applied))),
            (
                request(EQUALIZER_COMMAND, &HEAR_ID_EQUALIZER_RESEND),
                Some(acknowledgement(EQUALIZER_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Gaming,
                }))
                .expect("queue the composite spatial audio change"),
        )
        .await
        .expect("confirm the composite spatial audio change");
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Gaming,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );
        assert_eq!(
            state.equalizer_left,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: HEAR_ID_LEFT_GAINS,
            })
        );
        assert_eq!(
            state.equalizer_right,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: HEAR_ID_RIGHT_GAINS,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn applies_the_composite_spatial_audio_transition_on_the_virtual_device() {
        // The virtual transport applies both documented writes of the composite
        // transition: the enable command with the requested mode, then the
        // equalizer resend that turns spatial audio off.
        let handle = SessionRunner::start(VirtualSoundcoreDevice, target());
        let initial = ready(&handle).await;
        assert_eq!(
            initial.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Gaming,
                }))
                .expect("queue the composite transition"),
        )
        .await
        .expect("confirm the composite transition");
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Gaming,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );
        assert_eq!(state.equalizer, initial.equalizer);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_spatial_audio_disable_when_the_state_reports_no_controls() {
        // Without recognized spatial-audio bytes there is no current mode to
        // keep and no typed request that can be confirmed.
        let mut body = hear_id_enabled_state();
        body[A3954_SPATIAL_AUDIO.start] = 2;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            // The write resolves against the fresh state and rejects it there.
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        assert_eq!(ready(&handle).await.spatial_audio, None);
        let result = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                }))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(openscl4_session::CommandError::Model(
                openscl4_models::ModelError::InvalidSpatialAudioWrite
            ))
        );
        // The replay's close checks that no write frame was transmitted.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_composite_spatial_audio_transition_before_writing_without_the_curve() {
        // The disable step resends the measured curve, so a state that does not
        // carry one refuses the whole composite transition before either write.
        let mut body = hear_id_enabled_state();
        body[1] = 0;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            // The write resolves against the fresh state and rejects it there.
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        let state = ready(&handle).await;
        assert_eq!(state.tws_connected, Some(false));
        assert_eq!(state.equalizer, None);
        let result = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Gaming,
                }))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(openscl4_session::CommandError::Model(
                openscl4_models::ModelError::InvalidSpatialAudioWrite
            ))
        );
        // The replay's close checks that not even the enable write ran.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_mixed_preset_is_rejected_before_any_frame_when_one_earbud_is_disconnected() {
        // The legacy driver makes the curve unavailable while one earbud is
        // connected. A preset that also changes the sound mode must be refused
        // as a whole: no field may reach the transport.
        let mut body = reference_body();
        body[1] = 0;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        assert_eq!(ready(&handle).await.equalizer, None);
        assert_eq!(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        sound_mode: Some(SoundModeSetting::NOISE_CANCELING),
                        equalizer: Some(REFERENCE_CURVE),
                        ..Default::default()
                    }
                ))
                .err(),
            Some(openscl4_session::DispatchError::UnsupportedEqualizer)
        );
        // The replay's close checks that not even the sound-mode field wrote.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_preset_stops_before_the_equalizer_when_tws_drops_after_acceptance() {
        let initial = reference_body();
        let mut mode_applied = initial.clone();
        mode_applied[125] = 0; // noise canceling
        mode_applied[126] = 11;
        let mut dropped = mode_applied.clone();
        dropped[1] = 0;

        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The first preset field reads a fresh state and writes the mode.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(SOUND_MODE_COMMAND, &[0x00, 0x0b, 0x00, 0x00]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&mode_applied))),
            // The equalizer field then reads a state with one earbud only.
            (request(STATE_COMMAND, &[]), Some(inbound(&dropped))),
        ]));
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        sound_mode: Some(SoundModeSetting::NOISE_CANCELING),
                        equalizer: Some(REFERENCE_CURVE),
                        ..Default::default()
                    },
                ))
                .expect("queue the mixed preset"),
        )
        .await;
        let Err(openscl4_session::CommandError::PresetInterrupted {
            error,
            may_have_written,
            confirmed,
        }) = result
        else {
            panic!("expected a typed partial preset result, got {result:?}");
        };
        assert_eq!(
            error,
            openscl4_session::SessionError::Model(
                openscl4_models::ModelError::InvalidEqualizerWrite
            )
        );
        assert!(!may_have_written);
        assert_eq!(
            confirmed.sound_mode_setting(),
            Some(SoundModeSetting::NOISE_CANCELING)
        );
        // The replay's close checks that no equalizer frame was transmitted.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_sound_leak_compensation_writes_from_reference_replies() {
        let initial = reference_body();
        let mut enabled = initial.clone();
        enabled[A3954_SOUND_LEAK_COMPENSATION] = 1;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(SOUND_LEAK_COMPENSATION_COMMAND, &[0x01]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSoundLeakCompensation(true))
                .expect("queue sound leak compensation"),
        )
        .await
        .expect("confirm sound leak compensation");
        assert_eq!(state.sound_leak_compensation, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_case_language_writes_from_reference_replies() {
        let initial = reference_body();
        let mut chinese = initial.clone();
        chinese[A3954_CASE_LANGUAGE] = 2;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(CASE_LANGUAGE_COMMAND, &[0x02]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&chinese))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetCaseLanguage(CaseLanguage::Chinese))
                .expect("queue case language"),
        )
        .await
        .expect("confirm case language");
        assert_eq!(state.case_language, Some(CaseLanguage::Chinese));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_auto_power_off_writes_from_reference_replies() {
        let initial = reference_body();
        let mut disabled = initial.clone();
        disabled[A3954_AUTO_POWER_OFF].copy_from_slice(&[0, 3]);
        let mut enabled = initial.clone();
        enabled[A3954_AUTO_POWER_OFF].copy_from_slice(&[1, 3]);
        // Disabling keeps the device's previous duration index and the enable
        // write carries the requested half-hour table index.
        let mut disabled_from_three = disabled.clone();
        disabled_from_three[A3954_AUTO_POWER_OFF].copy_from_slice(&[0, 3]);
        let replay = Replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(AUTO_POWER_OFF_COMMAND, &[0x01, 0x03]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (request(AUTO_POWER_OFF_COMMAND, &[0x00, 0x03]), None),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&disabled_from_three)),
            ),
        ]));
        let handle = SessionRunner::start(replay, target());
        let state = ready(&handle).await;
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );

        let CommandOutcome::Applied(enabled_state) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(3),
                ))
                .expect("queue enable"),
        )
        .await
        .expect("confirm enable");
        assert_eq!(
            enabled_state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );

        let CommandOutcome::Applied(disabled_state) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue disable"),
        )
        .await
        .expect("confirm disable");
        assert_eq!(
            disabled_state.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 3,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_case_feature_write_that_the_device_ignores_is_not_confirmed() {
        // The device acknowledges and keeps returning the reference state: the
        // write must stay unconfirmed instead of reporting Applied.
        struct StaticReference;
        #[async_trait::async_trait]
        impl openscl4_transport::TransportProvider for StaticReference {
            async fn connect(
                &self,
                _target: &ConnectTarget,
            ) -> Result<
                Box<dyn openscl4_transport::TransportLink>,
                openscl4_transport::TransportError,
            > {
                Ok(Box::new(StaticLink {
                    decoder: FrameDecoder::default(),
                    body: reference_body(),
                }))
            }
        }
        struct StaticLink {
            decoder: FrameDecoder,
            body: Vec<u8>,
        }
        impl openscl4_transport::TransportLink for StaticLink {
            fn split(
                self: Box<Self>,
            ) -> (
                Box<dyn openscl4_transport::LinkTx>,
                Box<dyn openscl4_transport::LinkRx>,
            ) {
                let (replies, incoming) = tokio::sync::mpsc::unbounded_channel();
                (
                    Box::new(StaticTx {
                        decoder: self.decoder,
                        body: self.body,
                        replies,
                    }),
                    Box::new(StaticRx(incoming)),
                )
            }
        }
        struct StaticTx {
            decoder: FrameDecoder,
            body: Vec<u8>,
            replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
        }
        #[async_trait::async_trait]
        impl openscl4_transport::LinkTx for StaticTx {
            async fn send(
                &mut self,
                request: Bytes,
            ) -> Result<(), openscl4_transport::TransportError> {
                self.decoder.push(&request);
                while let Ok(Some(frame)) = self.decoder.next_frame() {
                    let reply = match frame.command {
                        IDENTITY_COMMAND if frame.body.is_empty() => {
                            encode_frame(Direction::Inbound, IDENTITY_COMMAND, IDENTITY)
                        }
                        STATE_COMMAND if frame.body.is_empty() => {
                            encode_frame(Direction::Inbound, STATE_COMMAND, &self.body)
                        }
                        CASE_FEATURES_COMMAND => {
                            encode_frame(Direction::Inbound, CASE_FEATURES_COMMAND, &[])
                        }
                        _ => continue,
                    }
                    .map_err(|_| openscl4_transport::TransportError::Closed)?;
                    self.replies
                        .send(reply)
                        .map_err(|_| openscl4_transport::TransportError::Closed)?;
                }
                Ok(())
            }

            async fn close(&mut self) {}
        }
        struct StaticRx(tokio::sync::mpsc::UnboundedReceiver<Bytes>);
        #[async_trait::async_trait]
        impl openscl4_transport::LinkRx for StaticRx {
            async fn recv(&mut self) -> Result<Bytes, openscl4_transport::TransportError> {
                self.0
                    .recv()
                    .await
                    .ok_or(openscl4_transport::TransportError::Closed)
            }
        }

        let handle = SessionRunner::start(StaticReference, target());
        ready(&handle).await;
        let target_features = CaseFeatures {
            case_spatial_audio: true,
            ..CaseFeatures::default()
        };
        let result = wait(
            handle
                .dispatch(SessionCommand::SetCaseFeatures(target_features))
                .expect("queue case features"),
        )
        .await;
        assert_eq!(
            result,
            Err(openscl4_session::CommandError::CaseFeaturesMismatch {
                requested: target_features,
                observed: Some(CaseFeatures::default()),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_case_settings_on_a_model_that_does_not_report_them() {
        // The A3949 state carries none of the A3954 case fields.
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let mut decoder = FrameDecoder::default();
        decoder.push(state);
        let body = decoder.next_frame().expect("frame").expect("state").body;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        assert_eq!(ready(&handle).await.model, ModelDriver::A3949);
        let result = wait(
            handle
                .dispatch(SessionCommand::SetCaseFeatures(CaseFeatures::default()))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(openscl4_session::CommandError::Model(
                openscl4_models::ModelError::InvalidCaseFeaturesWrite
            ))
        );
        handle.close().await.expect("close virtual link");
    }

    fn reference_body() -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(REFERENCE_STATE);
        decoder
            .next_frame()
            .expect("decoded reference frame")
            .expect("complete reference frame")
            .body
            .to_vec()
    }

    /// The measured legacy reference state with hear id enabled and two
    /// different measured equalizer channels, so a frame that resets the
    /// hear-id flag or copies one curve to both channels cannot match the
    /// legacy resend. Only the two channel curves and the spatial-audio enable
    /// flag differ from the checked-in fixture; its hear-id block stays as
    /// captured.
    fn hear_id_enabled_state() -> Vec<u8> {
        let mut body = reference_body();
        body[A3954_EQUALIZER_BANDS].copy_from_slice(&HEAR_ID_LEFT_CURVE);
        body[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&HEAR_ID_RIGHT_CURVE);
        body[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x01, 0x00]);
        body
    }

    fn identity() -> Bytes {
        encode_frame(Direction::Inbound, IDENTITY_COMMAND, IDENTITY).expect("identity frame")
    }

    fn inbound(body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, STATE_COMMAND, body).expect("inbound state frame")
    }

    /// The device acknowledgement for one write command.
    fn acknowledgement(command: [u8; 2]) -> Bytes {
        encode_frame(Direction::Inbound, command, &[]).expect("inbound acknowledgement")
    }

    fn request(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("outbound frame")
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn start_replay(exchanges: VecDeque<(Bytes, Option<Bytes>)>) -> SessionHandle {
        SessionRunner::start(Replay(exchanges), target())
    }

    async fn ready(handle: &SessionHandle) -> DeviceState {
        let view = timeout(Duration::from_secs(3), handle.confirmed_view())
            .await
            .expect("sync deadline")
            .expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
    }

    async fn wait(pending: PendingCommand) -> openscl4_session::CommandResult {
        timeout(Duration::from_secs(10), pending.wait())
            .await
            .expect("command deadline")
    }

    async fn wait_for_equalizer(
        handle: &SessionHandle,
        requested: EqualizerSetting,
    ) -> DeviceState {
        let mut view = handle.subscribe();
        let snapshot = timeout(
            Duration::from_secs(3),
            view.wait_for(|view| {
                matches!(view.connection, ConnectionState::Ready(state) if state.equalizer == Some(requested))
            }),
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
