#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
#[path = "support/delayed_replay.rs"]
mod delayed_replay;

#[cfg(test)]
#[path = "support/recording.rs"]
mod recording;

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::time::Duration;

    use bytes::Bytes;
    use openscl4_models::{
        A3954_AIR_PRESSURE, A3954_AUTO_POWER_OFF, A3954_BUTTONS_MAIN, A3954_CASE_FEATURES,
        A3954_CASE_LANGUAGE, A3954_DUAL_CONNECTIONS, A3954_EASY_CHAT_ENABLED,
        A3954_EASY_CHAT_WAIT_TIME, A3954_EQUALIZER_BANDS, A3954_EQUALIZER_BANDS_SECOND,
        A3954_EQUALIZER_PRESET, A3954_EQUALIZER_WRITE_BANDS, A3954_HEAR_ID_ENABLED,
        A3954_SOUND_LEAK_COMPENSATION, A3954_SPATIAL_AUDIO, AirPressure, AmbientSoundModeCycle,
        AutoPowerOff, AutoPowerOffSetting, CaseFeatures, CaseLanguage, EasyChat, EasyChatSetting,
        EasyChatWaitTime, EqualizerSetting, FamilyButton, FamilyButtonStatus, LimitHighVolume,
        ModelDriver, SoundMode, SoundModeSetting, SpatialAudioMode, SpatialAudioMusicMode,
        SpatialAudioState, SpatialAudioWrite, VolumeLimitRefreshRate,
    };
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError, PeerId,
        PendingCommand, SessionCommand, SessionError, SessionHandle, SessionRunner,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};
    use openscl4_transport_mock::{VirtualA3062, VirtualSoundcoreDevice};
    use tokio::time::timeout;

    use super::capture_replay::Replay;
    use super::delayed_replay::DelayedReplay;

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];
    const CASE_FEATURES_COMMAND: [u8; 2] = [0x07, 0x87];
    const CASE_LANGUAGE_COMMAND: [u8; 2] = [0x07, 0x8A];
    const SPATIAL_AUDIO_COMMAND: [u8; 2] = [0x10, 0x81];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const SOUND_LEAK_COMPENSATION_COMMAND: [u8; 2] = [0x10, 0x9A];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const EASY_CHAT_COMMAND: [u8; 2] = [0x10, 0x9D];
    const BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];
    const RESET_BUTTONS_COMMAND: [u8; 2] = [0x04, 0x82];
    const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];
    const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];
    const FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];

    const IDENTITY: &[u8] = b"04.2904.29A3954DEMO0000000";
    const REFERENCE_STATE: &[u8] = include_bytes!("../../../data/a3954-legacy-state.bin");
    /// Fixed masked peer-list pages. The record layout is the A3954 capture in
    /// the legacy parser test; the identifiers are synthetic placeholders and
    /// the page split exercises page reassembly.
    const PEERS_PAGE_1: &[u8] = include_bytes!("../../../data/a3954-peers-page-1.bin");
    const PEERS_PAGE_2: &[u8] = include_bytes!("../../../data/a3954-peers-page-2.bin");
    const PEERS_AFTER_FORGET: &[u8] = include_bytes!("../../../data/a3954-peers-after-forget.bin");
    /// Synthetic peer identifiers carried by the fixed pages; none is published.
    const PEER_ADDRESSES: [[u8; 6]; 4] = [
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x77],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x88],
    ];
    const PEER_NAMES: [&str; 4] = [
        "Synthetic Peer One",
        "Synthetic Peer Two",
        "Synthetic Peer Three",
        "Synthetic Peer Four",
    ];
    const PEER_FLAGS: [bool; 4] = [true, true, false, false];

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
    /// A second measured channel that differs from every pre-written snapshot;
    /// a composite disable frame built before the enable step cannot match it.
    const REFRESHED_RIGHT_CURVE: [u8; 10] =
        [0x3c, 0x78, 0x3c, 0x78, 0x3c, 0x78, 0x3c, 0x78, 0x3c, 0x78];
    /// The decoded gains of [`REFRESHED_RIGHT_CURVE`].
    const REFRESHED_RIGHT_GAINS: [i16; 10] = [-60, 0, -60, 0, -60, 0, -60, 0, -60, 0];

    /// Wire bytes of `REFERENCE_CURVE` on one channel, taken from the legacy
    /// `set_eq_packet` golden body (`REFERENCE_EQUALIZER_WRITE[4..14]`).
    const REFERENCE_CURVE_BANDS: [u8; 10] =
        [0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78];
    /// The curve the measured A3954 capture reports on its first channel.
    const CAPTURED_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [18, 8, 0, 0, 0, 0, 0, 0, 0, 0],
    };
    /// The flat curve of a present second channel that contradicts the request.
    const CONTRADICTORY_SECOND_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [0; 10],
    };
    /// Wire bytes of `CONTRADICTORY_SECOND_CURVE`.
    const CONTRADICTORY_SECOND_BANDS: [u8; 10] = [0x78; 10];
    /// Independent `03 87` body for `REFERENCE_CURVE` over the measured
    /// state, assembled from the documented write layout and the captured bytes:
    /// the preset, the state's genre, the requested curve on both channels, the
    /// state's hear-id fields with hear-id disabled, and the interleaved active
    /// curve.
    const EXPECTED_EQUALIZER_WRITE: [u8; 114] = [
        0xfe, 0xfe, 0x00, 0x00, 0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78, 0xb4,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xb4, 0x00, 0x78,
        0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x3c, 0x00, 0x78, 0x00,
        0x78, 0x00, 0xb4, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78,
        0x00, 0x3c, 0x00, 0x78, 0x00, 0x78, 0x00, 0x00, 0x00,
    ];
    /// Number of state replies a mismatching read-back polls before the
    /// confirmation deadline (1500 ms at 100 ms intervals).
    const RETRIES_UNTIL_DEADLINE: usize = 15;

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

    /// Independent re-derivation of the 114-byte `03 87` resend the legacy
    /// spatial-audio disable produces from the legacy reference state: the
    /// state's preset and genre, both measured channel curves (the second is
    /// absent), the hear-id block with its enable flag and the effective
    /// hear-id volume curve interleaved with zeroes.
    const REFERENCE_EQUALIZER_RESEND: [u8; 114] = [
        0xfe, 0xfe, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x01, 0x91, 0x93, 0x8b,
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
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );
        assert_eq!(state.sound_leak_compensation, Some(false));
        assert_eq!(state.case_language, Some(CaseLanguage::English));
        assert_eq!(
            state.settings.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: false,
            })
        );
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: true,
                db_limit: 95,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );
        assert_eq!(state.settings.low_battery_prompt, Some(false));
        assert_eq!(state.settings.ldac, Some(false));
        assert_eq!(state.wearing_detection, Some(false));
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
            .set_live_equalizer(REFERENCE_CURVE)
            .expect("accept live curve");
        let confirmed = wait_for_equalizer(&handle, REFERENCE_CURVE).await;
        assert_eq!(confirmed.equalizer, Some(REFERENCE_CURVE));
        // The write duplicates the curve, so both measured channels confirm it.
        assert_eq!(confirmed.equalizer_left, Some(REFERENCE_CURVE));
        assert_eq!(confirmed.equalizer_right, Some(REFERENCE_CURVE));
        assert_eq!(
            confirmed.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    /// The measured state with the requested curve applied to the first
    /// channel and the second block left absent (`FF`).
    fn applied_equalizer_state(initial: &[u8]) -> Vec<u8> {
        let mut applied = initial.to_vec();
        applied[A3954_EQUALIZER_PRESET].copy_from_slice(&EXPECTED_EQUALIZER_WRITE[0..2]);
        applied[A3954_EQUALIZER_BANDS].copy_from_slice(&REFERENCE_CURVE_BANDS);
        assert!(
            applied[A3954_EQUALIZER_BANDS_SECOND]
                .iter()
                .all(|&byte| byte == 0xff)
        );
        applied
    }

    fn equalizer_exchanges(initial: &[u8], read_back: &[u8]) -> VecDeque<(Bytes, Option<Bytes>)> {
        let mut exchanges = VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(initial))),
            // ApplyQuickPreset resolves its single equalizer field against a
            // fresh current state before sending the frame.
            (request(STATE_COMMAND, &[]), Some(inbound(initial))),
            (request(EQUALIZER_COMMAND, &EXPECTED_EQUALIZER_WRITE), None),
        ]);
        exchanges.extend(
            std::iter::repeat_with(|| (request(STATE_COMMAND, &[]), Some(inbound(read_back))))
                .take(RETRIES_UNTIL_DEADLINE),
        );
        exchanges
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_measured_one_channel_a3954_equalizer_read_back() {
        // The reply is a reconstruction of the measured pre-write 04.29
        // state with the documented preset and first-curve offsets patched and
        // the second channel block left absent (`FF`), as in the capture; no
        // post-write capture exists. The write frame still carries both blocks,
        // but confirmation requires only the measured first channel. The
        // expected reply and outbound body are independent literals, not
        // production codec output.
        let mut initial = captured_body();
        initial[A3954_DUAL_CONNECTIONS] = 0;
        let applied = applied_equalizer_state(&initial);
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // ApplyQuickPreset resolves its single equalizer field against a
            // fresh current state before sending the frame.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(EQUALIZER_COMMAND, &EXPECTED_EQUALIZER_WRITE), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        let ready_state = ready(&handle).await;
        assert_eq!(ready_state.equalizer_left, Some(CAPTURED_CURVE));
        assert_eq!(ready_state.equalizer_right, None);

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(REFERENCE_CURVE),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .expect("queue the measured equalizer preset"),
        )
        .await
        .expect("confirm the measured equalizer read-back") else {
            panic!("expected the measured first channel to confirm the write");
        };
        assert_eq!(state.equalizer_left, Some(REFERENCE_CURVE));
        assert_eq!(state.equalizer_right, None);
        assert_eq!(handle.dual_connections_peers(), None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_contradictory_second_channel_in_the_a3954_read_back() {
        // The request reached the measured first channel, but a present second
        // channel reports a different curve. The absent marker is not the same
        // as a contradictory channel, so the write must not be confirmed.
        let mut initial = captured_body();
        initial[A3954_DUAL_CONNECTIONS] = 0;
        let mut contradictory = applied_equalizer_state(&initial);
        contradictory[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&CONTRADICTORY_SECOND_BANDS);
        let handle = start_replay(equalizer_exchanges(&initial, &contradictory));
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(
                    openscl4_session::QuickPresetValues {
                        equalizer: Some(REFERENCE_CURVE),
                        ..openscl4_session::QuickPresetValues::default()
                    },
                ))
                .expect("queue the measured equalizer preset"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::EqualizerMismatch {
                requested: REFERENCE_CURVE,
                observed_left: Some(REFERENCE_CURVE),
                observed_right: Some(CONTRADICTORY_SECOND_CURVE),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_stale_first_channel_in_the_a3954_read_back() {
        // A stale first channel is not confirmed, whether the second block is
        // absent or carries the requested curve.
        let mut initial = captured_body();
        initial[A3954_DUAL_CONNECTIONS] = 0;
        let mut stale_absent = initial.clone();
        stale_absent[A3954_EQUALIZER_PRESET].copy_from_slice(&EXPECTED_EQUALIZER_WRITE[0..2]);
        assert!(
            stale_absent[A3954_EQUALIZER_BANDS_SECOND]
                .iter()
                .all(|&byte| byte == 0xff)
        );
        let mut stale_with_second = stale_absent.clone();
        stale_with_second[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&REFERENCE_CURVE_BANDS);

        for (read_back, observed_right) in [
            (&stale_absent, None),
            (&stale_with_second, Some(REFERENCE_CURVE)),
        ] {
            let handle = start_replay(equalizer_exchanges(&initial, read_back));
            ready(&handle).await;
            let result = wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(
                        openscl4_session::QuickPresetValues {
                            equalizer: Some(REFERENCE_CURVE),
                            ..openscl4_session::QuickPresetValues::default()
                        },
                    ))
                    .expect("queue the measured equalizer preset"),
            )
            .await;
            assert_eq!(
                result,
                Err(CommandError::EqualizerMismatch {
                    requested: REFERENCE_CURVE,
                    observed_left: Some(CAPTURED_CURVE),
                    observed_right,
                })
            );
            handle.close().await.expect("close virtual link");
        }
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
            .set_live_equalizer(REFERENCE_CURVE)
            .expect("accept live curve");
        let changed = wait_for_equalizer(&handle, REFERENCE_CURVE).await;
        assert_eq!(changed.equalizer, Some(REFERENCE_CURVE));

        let original = initial.equalizer.expect("initial curve");
        handle
            .set_live_equalizer(original)
            .expect("accept restore curve");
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
            handle.set_live_equalizer(REFERENCE_CURVE),
            Err(openscl4_session::DispatchError::EqualizerUnavailable)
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
        .expect("confirm the case language") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.case_language, Some(CaseLanguage::Chinese));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn case_feature_write_uses_a_different_order_from_the_state_reply() {
        let mut initial = reference_body();
        initial[A3954_CASE_FEATURES].copy_from_slice(&[0x00, 0x01, 0x00, 0x00]);
        let target = CaseFeatures {
            atmospheric: true,
            remote_camera: false,
            find_device: false,
            case_spatial_audio: false,
        };
        let mut enabled = initial.clone();
        // The hardware state reports the barometer first. Soundcore's
        // ChargingBoxDisplayInfo command places it last in 07 87.
        enabled[A3954_CASE_FEATURES].copy_from_slice(&[0x01, 0x00, 0x00, 0x00]);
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
        .expect("confirm case features") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.case_features, Some(target));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_spatial_audio_writes_from_reference_replies() {
        let initial = reference_body();
        let target = SpatialAudioState {
            enabled: true,
            mode: SpatialAudioMode::Music,
            music_mode: Some(SpatialAudioMusicMode::Fixed),
        };
        let mut enabled = initial.clone();
        enabled[A3954_SPATIAL_AUDIO].copy_from_slice(&spatial_bytes(target));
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
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                }))
                .expect("queue spatial audio"),
        )
        .await
        .expect("confirm spatial audio") else {
            panic!("expected an applied outcome");
        };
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
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );

        handle
            .set_live_equalizer(REFERENCE_CURVE)
            .expect("accept the reference curve");
        wait_for_equalizer(&handle, REFERENCE_CURVE).await;

        let CommandOutcome::Applied(enabled_state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: true,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                }))
                .expect("queue spatial audio enable"),
        )
        .await
        .expect("confirm spatial audio enable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            enabled_state.spatial_audio,
            Some(SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );

        let CommandOutcome::Applied(disabled_state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                }))
                .expect("queue spatial audio disable"),
        )
        .await
        .expect("confirm spatial audio disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            disabled_state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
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
            Some(SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                }))
                .expect("queue the spatial audio disable"),
        )
        .await
        .expect("confirm the spatial audio disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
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
        // disables spatial audio by resending the equalizer configuration. The
        // second frame is built from the state the device reports after the
        // enable step, not from the state that predates it.
        let initial = hear_id_enabled_state();
        let mut mode_applied = initial.clone();
        mode_applied[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x01, 0x03]);
        // The confirming state reports a different second channel and a disabled
        // hear-id flag, so a resend built from the pre-write snapshot cannot
        // match the frame asserted here.
        mode_applied[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&REFRESHED_RIGHT_CURVE);
        mode_applied[A3954_HEAR_ID_ENABLED] = 0;
        let mut disabled = mode_applied.clone();
        disabled[A3954_SPATIAL_AUDIO.start] = 0;
        let resend = spatial_audio_disable_resend(&mode_applied);
        assert_eq!(
            spatial_audio_disable_resend(&initial),
            HEAR_ID_EQUALIZER_RESEND
        );
        assert_ne!(resend, HEAR_ID_EQUALIZER_RESEND);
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
            // The enable step is confirmed by a fresh state read, which also
            // supplies the equalizer configuration the disable frame resends.
            (request(STATE_COMMAND, &[]), Some(inbound(&mode_applied))),
            (
                request(EQUALIZER_COMMAND, &resend),
                Some(acknowledgement(EQUALIZER_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
                }))
                .expect("queue the composite spatial audio change"),
        )
        .await
        .expect("confirm the composite spatial audio change") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Gaming,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );
        assert_eq!(
            state.equalizer_left,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: HEAR_ID_LEFT_GAINS,
            })
        );
        // The confirming state reported this channel, so the resend kept it.
        assert_eq!(
            state.equalizer_right,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: REFRESHED_RIGHT_GAINS,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_stale_composite_enable_confirmation_is_a_typed_mismatch() {
        // The confirming state response still reports the pre-write controls.
        // The session must report the request instead of building the disable
        // frame from the stale answer and silently disabling spatial audio.
        let mut initial = hear_id_enabled_state();
        initial[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x00, 0x01, 0x00]);
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(SPATIAL_AUDIO_COMMAND, &[0x01, 0x01, 0x03]),
                Some(acknowledgement(SPATIAL_AUDIO_COMMAND)),
            ),
            // The enable step is not reflected: the device is still off in the
            // previous profile, so the composite cannot be built from it.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
        ]));
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                        enabled: false,
                        mode: Some(SpatialAudioMode::Gaming),
                        music_mode: None,
                    }))
                    .expect("queue the composite spatial audio change"),
            )
            .await,
            Err(CommandError::SpatialAudioMismatch {
                requested: SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
                },
                observed: Some(SpatialAudioState {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                    music_mode: Some(SpatialAudioMusicMode::Fixed),
                }),
            })
        );
        // The replay's close checks that no equalizer resend was transmitted.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_contradictory_composite_enable_confirmation_is_a_typed_mismatch() {
        // The confirming state response reports the requested profile but not
        // the enable flag of the enable step. The disable step could be rebuilt
        // from that answer, which would silently disable spatial audio without
        // the profile ever taking effect; the session reports the request
        // instead and sends no second frame.
        let mut initial = hear_id_enabled_state();
        initial[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x00, 0x01, 0x00]);
        let mut contradictory = initial.clone();
        contradictory[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x00, 0x01, 0x03]);
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(SPATIAL_AUDIO_COMMAND, &[0x01, 0x01, 0x03]),
                Some(acknowledgement(SPATIAL_AUDIO_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&contradictory))),
        ]));
        ready(&handle).await;

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                        enabled: false,
                        mode: Some(SpatialAudioMode::Gaming),
                        music_mode: None,
                    }))
                    .expect("queue the composite spatial audio change"),
            )
            .await,
            Err(CommandError::SpatialAudioMismatch {
                requested: SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
                },
                observed: Some(SpatialAudioState {
                    enabled: false,
                    mode: SpatialAudioMode::Gaming,
                    music_mode: Some(SpatialAudioMusicMode::Fixed),
                }),
            })
        );
        // The replay's close checks that no equalizer resend was transmitted.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn applies_a_content_profile_change_while_spatial_audio_is_disabled() {
        // A content-profile change while spatial audio is off is the same
        // two-step legacy transition as a control change: the enable frame
        // carries the requested profile and the disable frame resends the
        // equalizer configuration of the state the device reports after it.
        let mut initial = hear_id_enabled_state();
        initial[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x00, 0x01, 0x00]);
        let mut mode_applied = initial.clone();
        mode_applied[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x01, 0x02]);
        // The fresh snapshot carries a different second channel and a disabled
        // hear-id flag, so the disable frame must be built from it.
        mode_applied[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&REFRESHED_RIGHT_CURVE);
        mode_applied[A3954_HEAR_ID_ENABLED] = 0;
        let mut disabled = mode_applied.clone();
        disabled[A3954_SPATIAL_AUDIO.start] = 0;
        let resend = spatial_audio_disable_resend(&mode_applied);
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The write resolves against a fresh state.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(SPATIAL_AUDIO_COMMAND, &[0x01, 0x01, 0x02]),
                Some(acknowledgement(SPATIAL_AUDIO_COMMAND)),
            ),
            // The enable step is confirmed by a fresh state read, which also
            // supplies the equalizer and hear-id configuration to resend.
            (request(STATE_COMMAND, &[]), Some(inbound(&mode_applied))),
            (
                request(EQUALIZER_COMMAND, &resend),
                Some(acknowledgement(EQUALIZER_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudioContent(
                    SpatialAudioMode::Movie,
                ))
                .expect("queue the content profile change"),
        )
        .await
        .expect("confirm the content profile change") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Movie,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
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
                volume_adjustments: REFRESHED_RIGHT_GAINS,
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
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
                }))
                .expect("queue the composite transition"),
        )
        .await
        .expect("confirm the composite transition") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Gaming,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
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
        ]));
        assert_eq!(ready(&handle).await.spatial_audio, None);
        let result = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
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
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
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
            Some(openscl4_session::DispatchError::EqualizerUnavailable)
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
                openscl4_models::ModelError::EqualizerUnavailable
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
        .expect("confirm sound leak compensation") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.sound_leak_compensation, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_airplane_mode_read_back_mismatch_is_typed_and_keeps_the_confirmed_controls() {
        // The scripted virtual responder acknowledges the first sound-mode write
        // but keeps the previous airplane byte (ManualUpdate = false). The fixed
        // state starts NoiseCanceling at position 11, wind suppression on
        // and wind detection off, so all three neighbouring control bytes are
        // observable in both the sent frame and the retained state.
        let recorder = crate::recording::Recorder::new();
        let handle = recorder.start(VirtualSoundcoreDevice::with_first_airplane_mode_mismatch(
            false,
        ));
        let state = ready(&handle).await;
        assert_eq!(state.a3954_airplane_mode(), Some(0));
        assert_eq!(
            state.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 11,
            })
        );
        assert_eq!(state.a3954_wind_noise_suppression(), Some(true));
        assert_eq!(state.legacy_wind_noise_detected(), Some(false));

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAirplaneMode(true))
                    .expect("queue the airplane update")
            )
            .await,
            Err(CommandError::AirplaneModeMismatch {
                requested: true,
                observed: Some(false),
            }),
            "an acknowledged frame whose read-back still reports the old airplane byte is a typed mismatch"
        );
        assert_eq!(
            recorder.bodies(SOUND_MODE_COMMAND),
            vec![vec![0x00, 0x0b, 0x01, 0x01]],
            "the airplane frame really left with the requested byte and all three confirmed neighbours"
        );
        let confirmed = handle.confirmed_view().await.expect("last confirmed view");
        let ConnectionState::Ready(state) = confirmed.connection else {
            panic!("the mismatching read-back stays a confirmed snapshot");
        };
        assert_eq!(
            state.a3954_airplane_mode(),
            Some(0),
            "the confirmed state keeps the old airplane byte"
        );
        assert_eq!(
            state.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 11,
            })
        );
        assert_eq!(state.a3954_wind_noise_suppression(), Some(true));
        assert_eq!(state.legacy_wind_noise_detected(), Some(false));

        // The scripted mismatch is consumed once; the next attempt applies.
        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAirplaneMode(true))
                .expect("queue the second airplane update"),
        )
        .await
        .expect("the next attempt is confirmed by fresh state") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.a3954_airplane_mode(), Some(1));
        assert_eq!(
            state.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 11,
            })
        );
        assert_eq!(state.a3954_wind_noise_suppression(), Some(true));
        assert_eq!(state.legacy_wind_noise_detected(), Some(false));
        assert_eq!(
            recorder.bodies(SOUND_MODE_COMMAND),
            vec![vec![0x00, 0x0b, 0x01, 0x01], vec![0x00, 0x0b, 0x01, 0x01],],
            "both airplane frames are the same measured four-byte body"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_airplane_mode_write_on_an_unwritable_measured_state_is_rejected_before_a_frame() {
        // NoiseCanceling at position 6 is not a writable measured pair. The
        // state decodes, but the session refuses the airplane write before it
        // builds or sends a frame.
        let recorder = crate::recording::Recorder::new();
        let handle = recorder.start(VirtualSoundcoreDevice::with_a3954_sound_mode_controls([
            0x00, 0x06, 0x01, 0x03,
        ]));
        let state = ready(&handle).await;
        assert_eq!(state.a3954_airplane_mode(), Some(1));
        assert_eq!(
            state.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 6,
            }),
            "the fixed state decodes although its mode/position pair is not writable"
        );
        let pending = handle
            .dispatch(SessionCommand::SetAirplaneMode(false))
            .expect("queue the airplane update against the unwritable state");
        let result = timeout(Duration::from_secs(10), pending.wait_with_admission())
            .await
            .expect("command deadline");
        assert_eq!(
            result,
            Err(CommandError::RejectedBeforeWrite(
                openscl4_models::ModelError::InvalidSoundModeWrite
            )),
            "an invalid state is refused before transmission, distinct from a read-back mismatch"
        );
        assert!(
            recorder.bodies(SOUND_MODE_COMMAND).is_empty(),
            "the pre-write refusal sends no sound-mode write frame"
        );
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
        .expect("confirm case language") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.case_language, Some(CaseLanguage::Chinese));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_air_pressure_and_easy_chat_from_the_measured_states() {
        // The capture reports 0x62 hundredths of a standard
        // atmosphere and Easy Chat disabled with the five-second wait time; the
        // legacy reference reports 0x5E and the same Easy Chat value.
        let captured_state = captured_body();
        assert_eq!(
            captured_state[A3954_AIR_PRESSURE], 0x62,
            "measured pressure"
        );
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&captured_state))),
        ]));
        let measured = ready(&handle).await;
        assert_eq!(
            measured.air_pressure,
            Some(AirPressure::from_hundredths(0x62))
        );
        assert_eq!(
            measured.air_pressure.map(|pressure| pressure.to_string()),
            Some("0.98".to_owned())
        );
        assert_eq!(
            measured.easy_chat,
            Some(EasyChat {
                enabled: false,
                wait_time: EasyChatWaitTime::FiveSeconds,
            })
        );
        handle.close().await.expect("close virtual link");

        let reference_state = reference_body();
        assert_eq!(
            reference_state[A3954_AIR_PRESSURE], 0x5E,
            "reference pressure"
        );
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&reference_state))),
        ]));
        let reference = ready(&handle).await;
        assert_eq!(
            reference.air_pressure,
            Some(AirPressure::from_hundredths(0x5E))
        );
        assert_eq!(
            reference.air_pressure.map(|pressure| pressure.to_string()),
            Some("0.94".to_owned())
        );
        // The legacy known-packet test expects these exact strings for the same
        // body (`parses_known_packet`: AirPressure 0.94, EasyChat false, 5s).
        assert_eq!(
            reference.easy_chat,
            Some(EasyChat {
                enabled: false,
                wait_time: EasyChatWaitTime::FiveSeconds,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_easy_chat_enable_and_disable_with_the_preserved_wait_time() {
        let initial = reference_body();
        let mut enabled = initial.clone();
        enabled[A3954_EASY_CHAT_ENABLED] = 1;
        let disabled = initial.clone();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(EASY_CHAT_COMMAND, &[0x01, 0x00]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (request(EASY_CHAT_COMMAND, &[0x00, 0x00]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetEasyChat(EasyChatSetting::Enabled(true)))
                .expect("queue the Easy Chat enable"),
        )
        .await
        .expect("confirm the Easy Chat enable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.easy_chat,
            Some(EasyChat {
                enabled: true,
                wait_time: EasyChatWaitTime::FiveSeconds,
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetEasyChat(EasyChatSetting::Enabled(false)))
                .expect("queue the Easy Chat disable"),
        )
        .await
        .expect("confirm the Easy Chat disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.easy_chat,
            Some(EasyChat {
                enabled: false,
                wait_time: EasyChatWaitTime::FiveSeconds,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_an_easy_chat_wait_time_change_with_the_enable_preserved() {
        let mut initial = reference_body();
        initial[A3954_EASY_CHAT_ENABLED] = 1;
        let mut changed = initial.clone();
        changed[A3954_EASY_CHAT_WAIT_TIME] = 1;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The enable field the change keeps is the fresh state's enabled flag.
            (request(EASY_CHAT_COMMAND, &[0x01, 0x01]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&changed))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetEasyChat(EasyChatSetting::WaitTime(
                    EasyChatWaitTime::TenSeconds,
                )))
                .expect("queue the Easy Chat wait time"),
        )
        .await
        .expect("confirm the Easy Chat wait time") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.easy_chat,
            Some(EasyChat {
                enabled: true,
                wait_time: EasyChatWaitTime::TenSeconds,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_easy_chat_write_that_the_device_ignores_is_not_confirmed() {
        // The device acknowledges and keeps returning the reference state: the
        // write must stay unconfirmed instead of reporting Applied.
        let handle = SessionRunner::start(
            StaticReference {
                body: reference_body(),
                acknowledged: EASY_CHAT_COMMAND,
            },
            target(),
        );
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetEasyChat(EasyChatSetting::Enabled(true)))
                .expect("queue the Easy Chat enable"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::EasyChatMismatch {
                requested: EasyChatSetting::Enabled(true),
                observed: Some(EasyChat {
                    enabled: false,
                    wait_time: EasyChatWaitTime::FiveSeconds,
                }),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_one_field_easy_chat_change_when_the_state_value_is_unknown() {
        // A one-field change writes both measured bytes, so an unrecognized
        // value for either field is refused before the fresh read or any frame.
        for (offset, value) in [
            (A3954_EASY_CHAT_ENABLED, 0x02),
            (A3954_EASY_CHAT_WAIT_TIME, 0x03),
        ] {
            let mut unknown = reference_body();
            unknown[offset] = value;
            let handle = start_replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), Some(identity())),
                (request(STATE_COMMAND, &[]), Some(inbound(&unknown))),
            ]));
            ready(&handle).await;
            assert_eq!(
                wait(
                    handle
                        .dispatch(SessionCommand::SetEasyChat(EasyChatSetting::Enabled(true)))
                        .expect("queue the typed rejection"),
                )
                .await,
                Err(CommandError::Model(
                    openscl4_models::ModelError::InvalidEasyChatWrite
                ))
            );
            handle.close().await.expect("close virtual link");
        }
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
        .expect("confirm enable") else {
            panic!("expected an applied outcome");
        };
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
        .expect("confirm disable") else {
            panic!("expected an applied outcome");
        };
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
        let handle = SessionRunner::start(
            StaticReference {
                body: reference_body(),
                acknowledged: CASE_FEATURES_COMMAND,
            },
            target(),
        );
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
        let state = include_bytes!("../../../data/a3949-state.bin");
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

    #[tokio::test(start_paused = true)]
    async fn confirms_a_spatial_audio_tracking_change_with_the_measured_command() {
        // The tracking control is the second byte of the measured `10 81`
        // body; enabling keeps the playback mode and the enable flag.
        let mut initial = reference_body();
        initial[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x01, 0x00]);
        let mut head_tracking = initial.clone();
        head_tracking[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x02, 0x00]);
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(SPATIAL_AUDIO_COMMAND, &[0x01, 0x02, 0x00]),
                Some(acknowledgement(SPATIAL_AUDIO_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&head_tracking))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudioTracking(
                    SpatialAudioMusicMode::HeadTracking,
                ))
                .expect("queue the tracking change"),
        )
        .await
        .expect("confirm the tracking change") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::HeadTracking),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn changes_the_tracking_of_disabled_spatial_audio_in_two_confirmed_writes() {
        // The legacy handler first enables spatial audio with the requested
        // tracking and then disables it by resending the equalizer, because the
        // disable frame carries no tracking byte.
        let initial = reference_body();
        let mut mode_applied = initial.clone();
        mode_applied[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x02, 0x00]);
        let mut disabled = mode_applied.clone();
        disabled[A3954_SPATIAL_AUDIO.start] = 0;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The composite transition resolves against a fresh state and
            // first sends the enable command with the requested tracking.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(SPATIAL_AUDIO_COMMAND, &[0x01, 0x02, 0x00]),
                Some(acknowledgement(SPATIAL_AUDIO_COMMAND)),
            ),
            // The enable step is confirmed by a fresh state read, which also
            // supplies the equalizer configuration the disable frame resends.
            (request(STATE_COMMAND, &[]), Some(inbound(&mode_applied))),
            (
                request(EQUALIZER_COMMAND, &REFERENCE_EQUALIZER_RESEND),
                Some(acknowledgement(EQUALIZER_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudioTracking(
                    SpatialAudioMusicMode::HeadTracking,
                ))
                .expect("queue the composite tracking change"),
        )
        .await
        .expect("confirm the composite tracking change") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::HeadTracking),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_tracking_change_that_needs_the_equalizer_without_a_confirmed_curve() {
        // The disable step of the legacy tracking transition resends the
        // equalizer, so a state that does not carry the curve refuses the whole
        // transition before either write.
        let mut body = reference_body();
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
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetSpatialAudioTracking(
                        SpatialAudioMusicMode::HeadTracking,
                    ))
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidSpatialAudioWrite
            ))
        );
        // The replay's close checks that not even the enable write ran.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_tracking_change_when_the_state_reports_no_recognized_tracking_byte() {
        // The tracking byte is part of the spatial-audio controls; an
        // unrecognized value makes the whole control unknown, so it cannot
        // confirm a tracking write.
        let mut body = reference_body();
        body[A3954_SPATIAL_AUDIO.start + 1] = 3;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        assert_eq!(ready(&handle).await.spatial_audio, None);
        let result = wait(
            handle
                .dispatch(SessionCommand::SetSpatialAudioTracking(
                    SpatialAudioMusicMode::Fixed,
                ))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidSpatialAudioWrite
            ))
        );
        // The replay's close checks that no write frame was transmitted.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_planned_button_half_is_rechecked_before_writing() {
        let both = reference_body();
        let mut one = both.clone();
        one[1] = 0;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&both))),
            (request(STATE_COMMAND, &[]), Some(inbound(&one))),
        ]));
        assert_eq!(ready(&handle).await.tws_connected, Some(true));
        let result = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonActionForTws {
                    button: FamilyButton::LeftDoublePress,
                    action: Some(0),
                    tws_connected: true,
                })
                .expect("queue while the selected half is current"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(
                openscl4_models::ModelError::ButtonTwsChanged {
                    expected: true,
                    observed: Some(false),
                }
            ))
        );
        handle.close().await.expect("no button frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a_button_action_from_a_fresh_state_reply() {
        // The measured left double press byte is `32` (connected 2, separated
        // 3). Both earbuds are connected, so the write changes the low nibble
        // and keeps the high one: `04 81` body `00 00 30`.
        let initial = reference_body();
        let mut applied = initial.clone();
        applied[A3954_BUTTONS_MAIN.start + 2] = 0x30;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(BUTTON_COMMAND, &[0x00, 0x00, 0x30]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftDoublePress,
                    action: Some(0),
                })
                .expect("queue the button action"),
        )
        .await
        .expect("confirm the button action") else {
            panic!("expected an applied outcome");
        };
        let buttons = state.family_buttons.expect("measured button configuration");
        assert_eq!(
            buttons.status(FamilyButton::LeftDoublePress),
            Some(FamilyButtonStatus {
                connected_action: 0,
                enabled: None,
                tws_enabled: None,
                disconnected_action: 3,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_button_write_that_the_device_ignores_is_not_confirmed() {
        let initial = reference_body();
        let handle = SessionRunner::start(
            StaticReference {
                body: initial,
                acknowledged: BUTTON_COMMAND,
            },
            target(),
        );
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftDoublePress,
                    action: Some(0),
                })
                .expect("queue the button action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::FamilyButtonMismatch {
                button: FamilyButton::LeftDoublePress,
                requested: Some(0),
                observed: Some(2),
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_other_buttons_writable_when_one_button_action_is_unknown() {
        // The measured left single press byte `66` becomes `69`: action 9 is
        // outside the legacy table. Only that button's setting is unavailable;
        // the rest of the configuration stays readable and writable, matching
        // the legacy driver, which reports the reason and availability of each
        // button instead of hiding the whole block.
        let mut initial = reference_body();
        initial[A3954_BUTTONS_MAIN.start] = 0x69;
        let mut applied = initial.clone();
        applied[A3954_BUTTONS_MAIN.start + 2] = 0x30;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The untouched button write resolves against a fresh state.
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The device does not acknowledge; the read-back confirms the write.
            (request(BUTTON_COMMAND, &[0x00, 0x00, 0x30]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        let state = ready(&handle).await;
        let buttons = state.family_buttons.expect(
            "one unrecognized action must not make the whole button configuration unavailable",
        );
        assert_eq!(buttons.status(FamilyButton::LeftSinglePress), None);
        assert_eq!(
            buttons.status(FamilyButton::LeftDoublePress),
            Some(FamilyButtonStatus {
                connected_action: 2,
                enabled: None,
                tws_enabled: None,
                disconnected_action: 3,
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftDoublePress,
                    action: Some(0),
                })
                .expect("queue the untouched button action"),
        )
        .await
        .expect("confirm the untouched button action") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state
                .family_buttons
                .expect("the applied read-back carries the configuration")
                .status(FamilyButton::LeftDoublePress),
            Some(FamilyButtonStatus {
                connected_action: 0,
                enabled: None,
                tws_enabled: None,
                disconnected_action: 3,
            })
        );

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftSinglePress,
                        action: Some(2),
                    })
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidButtonWrite
            ))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_button_action_outside_the_legacy_table_before_any_frame() {
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&reference_body())),
            ),
        ]));
        ready(&handle).await;
        // Gaming mode (9) is not in the A3954 `COMMON_ACTIONS` table; the
        // command is refused before the write pipeline reads or transmits.
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftSinglePress,
                        action: Some(9),
                    })
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidButtonWrite
            ))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_button_write_when_the_tws_state_is_unknown() {
        // The write half is selected by the TWS status; an unrecognized status
        // byte cannot select it, so the write is refused before transmission.
        let mut body = reference_body();
        body[1] = 2;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        assert_eq!(ready(&handle).await.tws_connected, None);
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftSinglePress,
                        action: Some(2),
                    })
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidButtonWrite
            ))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_reset_buttons_only_from_a_device_acknowledgement() {
        // The reset has no readable post-reset value, so the fresh state read
        // only refreshes the snapshot; the device acknowledgement is the
        // confirmation.
        let initial = reference_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(RESET_BUTTONS_COMMAND, &[]),
                Some(acknowledgement(RESET_BUTTONS_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
        ]));
        ready(&handle).await;
        let CommandOutcome::Accepted(state) = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the button reset"),
        )
        .await
        .expect("confirm the button reset") else {
            panic!("expected an acknowledged outcome");
        };
        assert!(state.family_buttons.is_some());
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reset_buttons_without_an_acknowledgement_is_unconfirmed() {
        let initial = reference_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            // The write is sent but never acknowledged. A missed
            // acknowledgement is not reconciled with a fallback state read.
            (request(RESET_BUTTONS_COMMAND, &[]), None),
        ]));
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ResetButtons)
                    .expect("queue the button reset"),
            )
            .await,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                openscl4_session::IoStage::Receive
            )))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_button_writes_on_a_model_without_the_capability() {
        // The A3062 driver registers neither a per-button action setting nor
        // the reset module. The D1301 gained both in the residual parity work,
        // and its coverage lives in d1301_remaining.rs.
        let handle = SessionRunner::start(VirtualA3062, target());
        assert_eq!(ready(&handle).await.model, ModelDriver::A3062);
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetFamilyButtonAction {
                        button: FamilyButton::LeftSinglePress,
                        action: None,
                    })
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidButtonWrite
            ))
        );
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ResetButtons)
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidButtonReset
            ))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_multipoint_peer_list_when_the_state_enables_it() {
        // The measured state enables multipoint, so the session reads the
        // conditional `0B 01` list and publishes only connection flags.
        let body = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
        ]));
        let state = ready(&handle).await;
        assert_eq!(state.dual_connections, Some(true));
        let peers = handle
            .dual_connections_peers()
            .expect("the enabled flag starts the conditional peer read");
        assert_eq!(
            peers.iter().map(|peer| peer.connected).collect::<Vec<_>>(),
            PEER_FLAGS
        );
        assert_peer_identifiers_absent(&format!("{peers:?}"));
        assert_peer_identifiers_absent(&format!("{state:?}"));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn skips_the_peer_read_when_multipoint_is_disabled() {
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&reference_body())),
            ),
        ]));
        assert_eq!(ready(&handle).await.dual_connections, Some(false));
        assert_eq!(
            handle.dual_connections_peers(),
            None,
            "a disabled flag never starts the peer read"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn collects_peer_pages_at_their_reported_position_in_any_order() {
        let body = multipoint_body();
        for pages in [
            vec![PEERS_PAGE_2, PEERS_PAGE_1],
            vec![PEERS_PAGE_1, PEERS_PAGE_1, PEERS_PAGE_2],
            vec![PEERS_PAGE_1, PEERS_PAGE_2, PEERS_PAGE_2],
        ] {
            let handle = start_replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), Some(identity())),
                (request(STATE_COMMAND, &[]), Some(inbound(&body))),
                (request(PEERS_COMMAND, &[]), Some(peer_pages(&pages))),
            ]));
            ready(&handle).await;
            assert_eq!(
                peer_flags(&handle),
                Some(PEER_FLAGS.to_vec()),
                "pages {pages:?}"
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn collects_the_peer_list_when_the_second_page_arrives_two_seconds_late() {
        // The legacy `send_with_multi_response` waits up to five seconds for
        // the whole `0B 01` exchange and up to two seconds for each packet. A
        // second page that arrives after the single-reply deadline must still
        // complete the list instead of declaring it unavailable.
        let body = multipoint_body();
        let handle = SessionRunner::start(
            DelayedReplay(VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(vec![(Duration::ZERO, identity())]),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(vec![(Duration::ZERO, inbound(&body))]),
                ),
                (
                    request(PEERS_COMMAND, &[]),
                    Some(vec![
                        (Duration::ZERO, Bytes::from_static(PEERS_PAGE_1)),
                        (Duration::from_secs(2), Bytes::from_static(PEERS_PAGE_2)),
                    ]),
                ),
            ])),
            target(),
        );
        let state = ready(&handle).await;
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(
            peer_flags(&handle),
            Some(PEER_FLAGS.to_vec()),
            "the delayed second page must complete the list, not hide it"
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn drops_the_peer_list_when_a_confirmed_toggle_disables_multipoint() {
        let enabled = multipoint_body();
        let mut disabled = enabled.clone();
        disabled[A3954_DUAL_CONNECTIONS] = 0;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            // The write resolves against a fresh state and sends `0B 84`.
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (
                request(DUAL_CONNECTIONS_COMMAND, &[0x00]),
                Some(acknowledgement(DUAL_CONNECTIONS_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        ready(&handle).await;
        assert_eq!(peer_flags(&handle), Some(PEER_FLAGS.to_vec()));

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetDualConnections(false))
                .expect("queue the multipoint disable"),
        )
        .await
        .expect("confirm the multipoint disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.dual_connections, Some(false));
        assert_eq!(handle.dual_connections_peers(), None);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rereads_the_peer_list_after_a_confirmed_enable() {
        let disabled = reference_body();
        let enabled = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
            (
                request(DUAL_CONNECTIONS_COMMAND, &[0x01]),
                Some(acknowledgement(DUAL_CONNECTIONS_COMMAND)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&enabled))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
        ]));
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
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(peer_flags(&handle), Some(PEER_FLAGS.to_vec()));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn refreshes_the_peer_list_for_a_source_that_connected_later() {
        let initial = peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2]);
        let refreshed = with_extra_peer(&initial);
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&multipoint_body())),
            ),
            (request(PEERS_COMMAND, &[]), Some(initial)),
            (request(PEERS_COMMAND, &[]), Some(refreshed)),
        ]));
        ready(&handle).await;
        let before = peer_ids(&handle);
        assert_eq!(before.len(), 4);

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::RefreshPeers)
                .expect("queue the peer-list refresh"),
        )
        .await
        .expect("confirm the refreshed peer list") else {
            panic!("expected an applied peer-list refresh");
        };
        assert_eq!(state.dual_connections, Some(true));
        let peers = handle
            .dual_connections_peers()
            .expect("the refreshed list is published");
        assert_eq!(peers.len(), 5);
        assert_eq!(
            peers.iter().map(|peer| peer.connected).collect::<Vec<_>>(),
            vec![true, true, false, false, true]
        );
        // The previous remembered identities keep their opaque tokens.
        assert_eq!(&peer_ids(&handle)[..4], &before[..]);
        assert_ne!(peer_ids(&handle)[4], before[0]);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn peer_operations_are_refused_after_a_peer_list_timeout() {
        let initial = with_extra_peer(&peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2]));
        let handle = SessionRunner::start(
            DelayedReplay(VecDeque::from([
                (
                    request(IDENTITY_COMMAND, &[]),
                    Some(vec![(Duration::ZERO, identity())]),
                ),
                (
                    request(STATE_COMMAND, &[]),
                    Some(vec![(Duration::ZERO, inbound(&multipoint_body()))]),
                ),
                (
                    request(PEERS_COMMAND, &[]),
                    Some(vec![(Duration::ZERO, initial)]),
                ),
                (
                    request(PEERS_COMMAND, &[]),
                    Some(vec![
                        (Duration::ZERO, Bytes::from_static(PEERS_PAGE_1)),
                        (Duration::from_secs(8), Bytes::from_static(PEERS_PAGE_2)),
                    ]),
                ),
            ])),
            target(),
        );
        ready(&handle).await;
        let before = peer_ids(&handle);
        assert_eq!(before.len(), 5);
        let id = before[1];
        assert!(!handle.subscribe().borrow().peer_read_requires_reconnect);

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::RefreshPeers)
                    .expect("queue the refresh")
            )
            .await,
            Err(CommandError::ReadTimeout(SessionError::Timeout(
                openscl4_session::IoStage::Receive,
            ))),
        );
        let view = handle.subscribe().borrow().clone();
        assert!(view.peer_read_requires_reconnect);
        for command in [
            SessionCommand::ForgetPeer { id },
            SessionCommand::ConnectPeer { id },
            SessionCommand::DisconnectPeer { id },
            SessionCommand::RefreshPeers,
        ] {
            assert_eq!(
                wait(
                    handle
                        .dispatch(command)
                        .expect("admit the command for execution")
                )
                .await,
                Err(CommandError::PeerListUnavailable),
                "the session refuses the command before transmitting any frame",
            );
        }
        tokio::time::sleep(Duration::from_secs(8)).await;
        assert_eq!(
            peer_ids(&handle),
            before,
            "a late page cannot replace the confirmed list"
        );
        assert_eq!(handle.subscribe().borrow().revision, view.revision);
        assert!(handle.subscribe().borrow().peer_read_requires_reconnect);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_is_confirmed_when_a_new_source_appeared_during_the_action() {
        let initial = peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2]);
        let fresh = with_extra_peer(&peer_pages(&[PEERS_AFTER_FORGET]));
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&multipoint_body())),
            ),
            (request(PEERS_COMMAND, &[]), Some(initial)),
            (
                request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                Some(acknowledgement(FORGET_COMMAND)),
            ),
            (request(PEERS_COMMAND, &[]), Some(fresh)),
        ]));
        ready(&handle).await;
        let before = peer_ids(&handle);
        let second = before[1];

        let CommandOutcome::Applied(_) = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the peer forget"),
        )
        .await
        .expect("confirm the removal despite the newly connected source") else {
            panic!("expected an applied peer forget");
        };
        let peers = handle
            .dual_connections_peers()
            .expect("the fresh list is published");
        assert_eq!(
            peers.iter().map(|peer| peer.connected).collect::<Vec<_>>(),
            vec![true, false, false, true]
        );
        let after = peer_ids(&handle);
        assert_eq!(&after[..3], &[before[0], before[2], before[3]]);
        assert_ne!(after[3], second);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn disconnect_confirms_the_addressed_source_when_a_new_source_appears() {
        let initial = peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2]);
        let pre_read = with_extra_peer(&peer_pages_with_flags(PEER_FLAGS));
        let confirmation = with_extra_peer(&peer_pages_with_flags([false, true, false, false]));
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (
                request(STATE_COMMAND, &[]),
                Some(inbound(&multipoint_body())),
            ),
            (request(PEERS_COMMAND, &[]), Some(initial)),
            (request(PEERS_COMMAND, &[]), Some(pre_read)),
            (request([0x0b, 0x81], &PEER_ADDRESSES[0]), None),
            (request(PEERS_COMMAND, &[]), Some(confirmation)),
        ]));
        ready(&handle).await;
        let first = peer_ids(&handle)[0];

        let CommandOutcome::Applied(_) = wait(
            handle
                .dispatch(SessionCommand::DisconnectPeer { id: first })
                .expect("queue the peer disconnect"),
        )
        .await
        .expect("confirm the addressed peer's disconnect") else {
            panic!("expected an applied peer disconnect");
        };
        assert_eq!(
            peer_flags(&handle),
            Some(vec![false, true, false, false, true])
        );
        assert_eq!(peer_ids(&handle)[0], first);
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn forgets_a_peer_and_confirms_it_from_a_fresh_list() {
        let body = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            // The second position carries the synthetic address of page one.
            (
                request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                Some(acknowledgement(FORGET_COMMAND)),
            ),
            // The acknowledgement is not the confirmation; the fresh list is.
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_AFTER_FORGET])),
            ),
        ]));
        ready(&handle).await;
        let second = peer_id(&handle, 1);

        let CommandOutcome::Applied(_) = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the peer forget"),
        )
        .await
        .expect("confirm the peer forget") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(peer_flags(&handle), Some(vec![true, false, false]));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn forget_without_a_response_is_confirmed_from_the_fresh_list() {
        // The legacy wait matches the command only; a missing response is not
        // by itself a failure, because the removal is confirmed independently
        // by re-reading the list.
        let body = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (request(FORGET_COMMAND, &PEER_ADDRESSES[1]), None),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_AFTER_FORGET])),
            ),
        ]));
        ready(&handle).await;
        let second = peer_id(&handle, 1);
        let CommandOutcome::Applied(_) = wait(
            handle
                .dispatch(SessionCommand::ForgetPeer { id: second })
                .expect("queue the peer forget"),
        )
        .await
        .expect("confirm the peer forget from the fresh list") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            handle.dual_connections_peers().map(|peers| peers.len()),
            Some(3)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_forget_that_does_not_remove_the_peer_is_not_confirmed() {
        let body = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(FORGET_COMMAND, &PEER_ADDRESSES[1]),
                Some(acknowledgement(FORGET_COMMAND)),
            ),
            // The device reports the unchanged list.
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
        ]));
        ready(&handle).await;
        let second = peer_id(&handle, 1);
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ForgetPeer { id: second })
                    .expect("queue the peer forget"),
            )
            .await,
            Err(CommandError::PeerListMismatch {
                position: 1,
                expected: 3,
                observed: 4,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_unknown_a3954_setting_values_before_the_write() {
        for (offset, command, expected) in [
            (
                140,
                SessionCommand::SetLowBatteryPrompt(true),
                openscl4_models::ModelError::InvalidLowBatteryPromptWrite,
            ),
            (
                141,
                SessionCommand::SetLdac(true),
                openscl4_models::ModelError::InvalidLdacWrite,
            ),
            (
                147,
                SessionCommand::SetLimitHighVolumeRefreshRate(VolumeLimitRefreshRate::TenSeconds),
                openscl4_models::ModelError::InvalidLimitHighVolumeWrite,
            ),
        ] {
            let mut unknown = reference_body();
            unknown[offset] = 0xff;
            let handle = start_replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), Some(identity())),
                (request(STATE_COMMAND, &[]), Some(inbound(&unknown))),
                (request(STATE_COMMAND, &[]), Some(inbound(&unknown))),
            ]));
            ready(&handle).await;
            assert_eq!(
                wait(handle.dispatch(command).expect("queue the checked write")).await,
                Err(CommandError::Model(expected))
            );
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_unknown_wearing_detection_and_unavailable_ldac_before_transmission() {
        let mut unknown_wearing = reference_body();
        unknown_wearing[159] = 0xff;
        let mut one_earbud = reference_body();
        one_earbud[1] = 0;
        let mut unknown_tws = reference_body();
        unknown_tws[1] = 0xff;
        for (body, command, expected) in [
            (
                unknown_wearing,
                SessionCommand::SetWearingDetection(true),
                DispatchError::WearingDetectionUnavailable,
            ),
            (
                one_earbud,
                SessionCommand::SetLdac(true),
                DispatchError::LdacUnavailable,
            ),
            (
                unknown_tws,
                SessionCommand::SetLdac(true),
                DispatchError::LdacUnavailable,
            ),
        ] {
            let handle = start_replay(VecDeque::from([
                (request(IDENTITY_COMMAND, &[]), Some(identity())),
                (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            ]));
            ready(&handle).await;
            assert_eq!(handle.dispatch(command).err(), Some(expected));
            handle.close().await.expect("close virtual link");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_ldac_when_the_fresh_state_no_longer_confirms_tws() {
        let initial = reference_body();
        let mut unknown_tws = initial.clone();
        unknown_tws[1] = 0xff;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&unknown_tws))),
        ]));
        ready(&handle).await;
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetLdac(true))
                    .expect("queue while TWS is confirmed")
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::LdacUnavailable
            ))
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_ldac_from_targeted_and_bulk_read_backs() {
        let initial = reference_body();
        let mut applied = initial.clone();
        applied[141] = 1;
        let write_command = [0x01, 0xff];
        let read_command = [0x01, 0x7f];
        let targeted =
            encode_frame(Direction::Inbound, read_command, &[1]).expect("targeted LDAC read-back");
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(write_command, &[1]), None),
            (request(read_command, &[]), Some(targeted)),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue LDAC"),
        )
        .await
        .expect("confirm LDAC") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.settings.ldac, Some(true));
        assert_eq!(state.ldac_enabled(), Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_wearing_detection_from_a_fresh_state_reply() {
        let initial = reference_body();
        let mut applied = initial.clone();
        applied[159] = 1;
        let command = [0x01, 0x81];
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(command, &[1]), Some(acknowledgement(command))),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetWearingDetection(true))
                .expect("queue wearing detection"),
        )
        .await
        .expect("confirm wearing detection") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.wearing_detection, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_low_battery_prompt_from_a_fresh_state_reply() {
        let initial = reference_body();
        let mut applied = initial.clone();
        applied[140] = 1;
        let command = [0x10, 0x82];
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(command, &[1]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLowBatteryPrompt(true))
                .expect("queue the low battery prompt"),
        )
        .await
        .expect("confirm the low battery prompt") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.settings.low_battery_prompt, Some(true));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_both_high_volume_limiter_writes_from_fresh_state_replies() {
        let initial = reference_body();
        let mut limited = initial.clone();
        // The legacy LimitHighVolume block is enabled, dB, refresh at 145..148.
        limited[145..148].copy_from_slice(&[0, 85, 0]);
        let mut refreshed = limited.clone();
        refreshed[147] = 1;
        let level_command = [0x20, 0x82];
        let refresh_command = [0x20, 0x81];
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (
                request(level_command, &[0, 85]),
                Some(acknowledgement(level_command)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&limited))),
            (request(STATE_COMMAND, &[]), Some(inbound(&limited))),
            (
                request(refresh_command, &[1]),
                Some(acknowledgement(refresh_command)),
            ),
            (request(STATE_COMMAND, &[]), Some(inbound(&refreshed))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLimitHighVolume {
                    enabled: false,
                    db_limit: 85,
                })
                .expect("queue the volume limit"),
        )
        .await
        .expect("confirm the volume limit") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: false,
                db_limit: 85,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetLimitHighVolumeRefreshRate(
                    VolumeLimitRefreshRate::TenSeconds,
                ))
                .expect("queue the refresh rate"),
        )
        .await
        .expect("confirm the refresh rate") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: false,
                db_limit: 85,
                refresh_rate: VolumeLimitRefreshRate::TenSeconds,
            })
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_ambient_sound_mode_cycle_from_a_fresh_state_reply() {
        let initial = reference_body();
        let mut applied = initial.clone();
        // The legacy AmbientSoundModeCycle occupies body byte 124: ANC,
        // transparency and normal are bits 0, 1 and 2 respectively.
        applied[124] = 0x07;
        let command = [0x06, 0x82];
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(STATE_COMMAND, &[]), Some(inbound(&initial))),
            (request(command, &[0x07]), Some(acknowledgement(command))),
            (request(STATE_COMMAND, &[]), Some(inbound(&applied))),
        ]));
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAmbientSoundModeCycle(
                    AmbientSoundModeCycle {
                        noise_canceling: true,
                        transparency: true,
                        normal: true,
                    },
                ))
                .expect("queue the ambient sound mode cycle"),
        )
        .await
        .expect("confirm the ambient sound mode cycle") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state
                .settings
                .ambient_sound_mode_cycle
                .map(|cycle| cycle.encode()),
            Some(7)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3954_connect_from_an_independent_fresh_peer_list() {
        const CONNECT_COMMAND: [u8; 2] = [0x0b, 0x82];
        let body = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            // The second source disconnected after startup. This fresh list,
            // not the cached two-active-peer snapshot, admits the connect.
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages_with_flags([true, false, false, false])),
            ),
            (request(CONNECT_COMMAND, &PEER_ADDRESSES[2]), None),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages_with_flags([true, false, true, false])),
            ),
        ]));
        ready(&handle).await;
        let third = peer_id(&handle, 2);

        let CommandOutcome::Applied(_) = wait(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: third })
                .expect("queue the A3954 peer connect"),
        )
        .await
        .expect("confirm the connect from the same PeerId on a fresh list") else {
            panic!("expected an applied peer connect");
        };
        assert_eq!(peer_flags(&handle), Some(vec![true, false, true, false]));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3954_disconnect_from_an_independent_fresh_peer_list() {
        const DISCONNECT_COMMAND: [u8; 2] = [0x0b, 0x81];
        let body = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages_with_flags(PEER_FLAGS)),
            ),
            // No ACK is required: only the addressed flag on the next complete
            // list can confirm the action.
            (request(DISCONNECT_COMMAND, &PEER_ADDRESSES[0]), None),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages_with_flags([false, true, false, false])),
            ),
        ]));
        ready(&handle).await;
        let first = peer_id(&handle, 0);

        let CommandOutcome::Applied(_) = wait(
            handle
                .dispatch(SessionCommand::DisconnectPeer { id: first })
                .expect("queue the A3954 peer disconnect"),
        )
        .await
        .expect("confirm the disconnect from the same PeerId on a fresh list") else {
            panic!("expected an applied peer disconnect");
        };
        assert_eq!(peer_flags(&handle), Some(vec![false, true, false, false]));
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a3954_connect_when_the_fresh_list_has_two_connected_peers() {
        let body = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages_with_flags(PEER_FLAGS)),
            ),
        ]));
        ready(&handle).await;
        let third = peer_id(&handle, 2);

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::ConnectPeer { id: third })
                    .expect("queue the limited A3954 peer connect"),
            )
            .await,
            Err(CommandError::TooManyConnectedPeers)
        );
        // The strict replay admits no 0B 82 after the fresh-list rejection.
        handle.close().await.expect("close virtual link");
    }

    /// Re-encodes the captured records with new connection flags, leaving their
    /// opaque identities, names, record lengths and two-page split unchanged.
    fn peer_pages_with_flags(flags: [bool; 4]) -> Bytes {
        let mut replies = Vec::new();
        for (page_index, page) in [PEERS_PAGE_1, PEERS_PAGE_2].into_iter().enumerate() {
            let mut decoder = FrameDecoder::default();
            decoder.push(page);
            let mut body = decoder
                .next_frame()
                .expect("decode peer page")
                .expect("complete peer page")
                .body
                .to_vec();
            let mut record = 2;
            let mut peer_index = page_index * 2;
            while record < body.len() {
                body[record + 1] = u8::from(flags[peer_index]);
                record += usize::from(body[record]);
                peer_index += 1;
            }
            assert_eq!(peer_index, page_index * 2 + 2);
            replies.extend_from_slice(
                &encode_frame(Direction::Inbound, PEERS_COMMAND, &body)
                    .expect("encode the modified peer page"),
            );
        }
        Bytes::from(replies)
    }

    /// Appends one synthetic remembered source to the last page of a fixed
    /// two-page reply, re-encoding the frames without changing the earlier
    /// peers or their identities.
    fn with_extra_peer(pages: &[u8]) -> Bytes {
        const ADDRESS: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x9a];
        const NAME: &[u8] = b"New Source";
        let mut decoder = FrameDecoder::default();
        decoder.push(pages);
        let mut bodies = Vec::new();
        while let Ok(Some(frame)) = decoder.next_frame() {
            bodies.push(frame.body.to_vec());
        }
        let last = bodies.last_mut().expect("at least one peer page");
        last.push(u8::try_from(8 + NAME.len()).expect("record length"));
        last.push(1);
        last.extend_from_slice(&ADDRESS);
        last.extend_from_slice(NAME);
        let mut replies = Vec::new();
        for body in bodies {
            replies.extend_from_slice(
                &encode_frame(Direction::Inbound, PEERS_COMMAND, &body)
                    .expect("encode the modified peer page"),
            );
        }
        Bytes::from(replies)
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_peer_ids_outside_the_confirmed_list() {
        let disabled = reference_body();
        let no_list = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&disabled))),
        ]));
        ready(&no_list).await;
        assert_eq!(
            no_list
                .dispatch(SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerListUnavailable)
        );
        no_list.close().await.expect("close virtual link");

        let body = multipoint_body();
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            (
                request(PEERS_COMMAND, &[]),
                Some(peer_pages(&[PEERS_PAGE_1, PEERS_PAGE_2])),
            ),
        ]));
        ready(&handle).await;
        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerNotFound)
        );
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_dual_connections_write_when_the_state_reports_no_recognized_flag() {
        // The flag is decoded only at the documented 0 and 1 values; any other
        // byte reports no flag and cannot confirm either direction.
        let mut body = reference_body();
        body[A3954_DUAL_CONNECTIONS] = 2;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), Some(identity())),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
            // The write resolves against the fresh state and rejects it there.
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        assert_eq!(ready(&handle).await.dual_connections, None);
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetDualConnections(true))
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidDualConnectionsWrite
            ))
        );
        // The replay's close checks that no write frame was transmitted.
        handle.close().await.expect("close virtual link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_multipoint_on_a_model_that_does_not_report_it() {
        let state = include_bytes!("../../../data/a3949-state.bin");
        let mut decoder = FrameDecoder::default();
        decoder.push(state);
        let body = decoder.next_frame().expect("frame").expect("state").body;
        let handle = start_replay(VecDeque::from([
            (request(IDENTITY_COMMAND, &[]), None),
            (request(STATE_COMMAND, &[]), Some(inbound(&body))),
        ]));
        assert_eq!(ready(&handle).await.model, ModelDriver::A3949);
        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetDualConnections(true))
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(
                openscl4_models::ModelError::InvalidDualConnectionsWrite
            ))
        );
        // A forget identity is pinned only against a published peer list; a
        // model without the conditional read has none to address.
        assert_eq!(
            handle
                .dispatch(SessionCommand::ForgetPeer {
                    id: unlisted_peer_id(),
                })
                .err(),
            Some(DispatchError::PeerListUnavailable)
        );
        // The legacy driver sends the connect action without a response and
        // no measured acknowledgement contract exists.
        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer {
                    id: unlisted_peer_id()
                })
                .err(),
            Some(DispatchError::UnconfirmedPeerAction)
        );
        handle.close().await.expect("close virtual link");
    }

    /// Encodes the unified spatial-audio controls in the measured A3954 layout.
    fn spatial_bytes(controls: SpatialAudioState) -> [u8; 3] {
        let mode = match controls.mode {
            SpatialAudioMode::Music => 0,
            SpatialAudioMode::Podcast => 1,
            SpatialAudioMode::Movie => 2,
            SpatialAudioMode::Gaming => 3,
        };
        let music_mode = match controls.music_mode {
            Some(SpatialAudioMusicMode::Fixed) => 1,
            Some(SpatialAudioMusicMode::HeadTracking) => 2,
            None => 0,
        };
        [u8::from(controls.enabled), music_mode, mode]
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

    /// The measured A3954 capture body shared with the virtual device.
    fn captured_body() -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(include_bytes!("../../../data/a3954-state.bin"));
        decoder
            .next_frame()
            .expect("decoded state frame")
            .expect("complete state frame")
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

    /// The legacy reference state with the measured multipoint flag enabled, so
    /// the session performs the conditional peer-list read.
    fn multipoint_body() -> Vec<u8> {
        let mut body = reference_body();
        body[A3954_DUAL_CONNECTIONS] = 1;
        body
    }

    /// Independent re-derivation of the `03 87` body the A3954 spatial-audio
    /// disable produces from a measured state body.
    ///
    /// The legacy `handle_spatial_audio` resends the equalizer configuration
    /// unchanged: the state's preset and genre, both measured channel curves, the
    /// hear-id block with its enable flag, and the curve the enabled hear id
    /// makes effective interleaved with zeroes. The offsets follow the measured
    /// layout recorded in `core/data/README.md`: the preset and both channels at
    /// 44–65, the hear-id block at 67–114.
    fn spatial_audio_disable_resend(state: &[u8]) -> Vec<u8> {
        const HEAR_ID_VOLUME: std::ops::Range<usize> = 68..88;
        const HEAR_ID_TIME: std::ops::Range<usize> = 88..92;
        const HEAR_ID_TYPE: usize = 92;
        const HEAR_ID_CUSTOM: std::ops::Range<usize> = 93..113;
        const HEAR_ID_GENRE: std::ops::Range<usize> = 113..115;
        const HEAR_ID_TYPE_CUSTOM: u8 = 1;
        let hear_id_enabled = state[A3954_HEAR_ID_ENABLED] == 1;
        let hear_id_type = state[HEAR_ID_TYPE];
        let active = if hear_id_enabled {
            if hear_id_type == HEAR_ID_TYPE_CUSTOM {
                &state[HEAR_ID_CUSTOM]
            } else {
                &state[HEAR_ID_VOLUME]
            }
        } else {
            &state[A3954_EQUALIZER_BANDS.start..A3954_EQUALIZER_BANDS_SECOND.end]
        };
        let mut body = Vec::with_capacity(114);
        body.extend_from_slice(&state[A3954_EQUALIZER_PRESET]);
        body.extend_from_slice(&state[HEAR_ID_GENRE]);
        body.extend_from_slice(&state[A3954_EQUALIZER_BANDS]);
        body.extend_from_slice(&state[A3954_EQUALIZER_BANDS_SECOND]);
        body.extend_from_slice(&[0, 0]);
        body.push(u8::from(hear_id_enabled));
        body.extend_from_slice(&state[HEAR_ID_VOLUME]);
        body.extend_from_slice(&state[HEAR_ID_TIME]);
        body.push(hear_id_type);
        body.extend_from_slice(&state[HEAR_ID_CUSTOM]);
        for byte in active {
            body.push(*byte);
            body.push(0);
        }
        body.extend_from_slice(&[0, 0]);
        body
    }

    /// Concatenates fixed inbound peer pages into one transport chunk.
    fn peer_pages(pages: &[&[u8]]) -> Bytes {
        let mut bodies = Vec::new();
        for page in pages {
            bodies.extend_from_slice(page);
        }
        Bytes::from(bodies)
    }

    /// Asserts that no synthetic peer address or name appears in `text`.
    fn assert_peer_identifiers_absent(text: &str) {
        let lower = text.to_ascii_lowercase();
        for address in PEER_ADDRESSES {
            let hex = address
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            assert!(
                !lower.contains(&hex),
                "peer address leaked as {hex}: {text}"
            );
            let decimal = address.map(|byte| byte.to_string()).join(",");
            assert!(
                !lower.contains(&decimal),
                "peer address leaked as {decimal}: {text}"
            );
        }
        for name in PEER_NAMES {
            assert!(
                !lower.contains(&name.to_ascii_lowercase()),
                "peer name leaked: {text}"
            );
        }
    }

    /// A device that keeps answering with one fixed state and acknowledges one
    /// write command, for read-backs that must not confirm.
    struct StaticReference {
        body: Vec<u8>,
        acknowledged: [u8; 2],
    }

    struct StaticLink {
        decoder: FrameDecoder,
        body: Vec<u8>,
        acknowledged: [u8; 2],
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
                    acknowledged: self.acknowledged,
                    replies,
                }),
                Box::new(StaticRx(incoming)),
            )
        }
    }

    struct StaticTx {
        decoder: FrameDecoder,
        body: Vec<u8>,
        acknowledged: [u8; 2],
        replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
    }

    #[async_trait::async_trait]
    impl openscl4_transport::LinkTx for StaticTx {
        async fn send(&mut self, request: Bytes) -> Result<(), openscl4_transport::TransportError> {
            self.decoder.push(&request);
            while let Ok(Some(frame)) = self.decoder.next_frame() {
                let reply = match frame.command {
                    IDENTITY_COMMAND if frame.body.is_empty() => {
                        encode_frame(Direction::Inbound, IDENTITY_COMMAND, IDENTITY)
                    }
                    STATE_COMMAND if frame.body.is_empty() => {
                        encode_frame(Direction::Inbound, STATE_COMMAND, &self.body)
                    }
                    command if command == self.acknowledged => {
                        encode_frame(Direction::Inbound, command, &[])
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

    #[async_trait::async_trait]
    impl openscl4_transport::TransportProvider for StaticReference {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn openscl4_transport::TransportLink>, openscl4_transport::TransportError>
        {
            Ok(Box::new(StaticLink {
                decoder: FrameDecoder::default(),
                body: self.body.clone(),
                acknowledged: self.acknowledged,
            }))
        }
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
            service: None,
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

    /// The published connection flags of the current peer list.
    fn peer_flags(handle: &SessionHandle) -> Option<Vec<bool>> {
        handle
            .dual_connections_peers()
            .map(|peers| peers.iter().map(|peer| peer.connected).collect())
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

    /// The opaque identities of the current confirmed peer list in order.
    fn peer_ids(handle: &SessionHandle) -> Vec<PeerId> {
        handle
            .dual_connections_peers()
            .expect("the confirmed peer list")
            .iter()
            .map(|peer| peer.id)
            .collect()
    }

    /// An opaque identity of a peer this session never confirmed.
    fn unlisted_peer_id() -> PeerId {
        let page = openscl4_models::decode_dual_connections_page(&[
            1, 1, 0x28, 1, 0x02, 0x11, 0x22, 0x33, 0x44, 0x99,
        ])
        .expect("a synthetic page with an unlisted peer");
        page.peers()[0].id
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
