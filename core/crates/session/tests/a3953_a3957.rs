//! End-to-end Liberty 4 (A3953) and Liberty 5 (A3957) sessions on the virtual transport.
//!
//! Every expected outbound frame below is the documented legacy wire format built
//! from the masked capture, so the replay transport compares the session's
//! actual request byte for byte. State before and after each operation is an
//! independent inbound frame; the after states apply only the documented effect
//! of the write at the offsets the models crate measured. The negative cases
//! answer the confirmation read-back with a stale or partial frame and expect a
//! typed failure instead of `Applied`.

#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/capture_replay.rs"]
mod capture_replay;

#[cfg(test)]
#[path = "support/delayed_replay.rs"]
mod delayed_replay;

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use bytes::Bytes;
    use openscl4_models::{IDENTITY_COMMAND, ModelError, STATE_COMMAND};
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError,
        EqualizerSetting, ModelDriver, QuickPresetValues, SessionCommand, SessionRunner,
        SpatialAudioMode, SpatialAudioMusicMode, SpatialAudioState, SpatialAudioWrite,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::capture_replay::Replay;

    /// The measured `01 01` body with the synthetic model-prefixed serial.
    const A3953_STATE: &[u8] = include_bytes!("../../../data/a3953-state.bin");
    /// The measured `01 01` body with the synthetic model-prefixed serial.
    const A3957_STATE: &[u8] = include_bytes!("../../../data/a3957-state.bin");

    const A3953_IDENTITY: &str =
        "09FF0000010105240030332E323330332E323333393533544553543030303030303030B3";
    const A3957_IDENTITY: &str =
        "09FF0000010105240030332E393030332E393033393537544553543030303030303030BF";
    const A3953_AMBIENT_NC: &str = "08EE00000006811000003000000101BF";
    const A3953_AMBIENT_NORMAL: &str = "08EE00000006811000023000000101C1";
    const A3953_SPATIAL_ON: &str = "08EE00000010810D0001010096";
    const A3953_SPATIAL_OFF: &str = "08EE00000010810D0000010095";
    const A3953_SPATIAL_CONTENT_MOVIE: &str = "08EE00000010810D0000010196";
    const A3953_SPATIAL_CONTENT_MOVIE_HEAD_TRACKING: &str = "08EE00000010810D0001020198";
    const A3953_PRESS_3: &str = "08EE00000004850B00038D";
    const A3953_WIND_OFF: &str = "08EE00000006811000023000000001C0";
    const A3953_WIND_ON: &str = "08EE00000006811000023000000101C1";
    const A3957_AMBIENT_TRANSPARENCY: &str = "08EE0000000681110001500000000000DF";
    const A3957_AMBIENT_NC: &str = "08EE0000000681110000500000000000DE";
    const A3957_GAMING_ON: &str = "08EE00000010850B000197";
    const A3957_GAMING_OFF: &str = "08EE00000010850B000096";
    const A3953_EQUALIZER: &str = "08EE00000003876700FEFE0000B43CB43CB43CB43C7878B43CB43CB43CB43C7878FFFF003C3C3C3C3C3C3C3C00003C3C3C3C3C3C3C3C000000000000003C3C3C3C3C3C3C3C00003C3C3C3C3C3C3C3C000085648D628E638C6A780085648D628E638C6A7800002F";
    const A3957_EQUALIZER: &str = "08EE00000003877C00FEFE0000B43CB43CB43CB43C7878B43CB43CB43CB43C7878000000918273778B938F960000918273778B938F9600000000000000918273778B938F960000918273778B938F960000B4003C00B4003C00B4003C00B4003C0078007800B4003C00B4003C00B4003C00B4003C00780078000000B8";

    /// Number of state requests the machine retries while a stale read-back
    /// stays before the confirmation deadline (1500 ms at 100 ms intervals).
    const RETRIES_UNTIL_DEADLINE: usize = 15;

    fn hex(text: &str) -> Bytes {
        let digits: Vec<u8> = text
            .bytes()
            .filter(|byte| !byte.is_ascii_whitespace())
            .map(|byte| (byte as char).to_digit(16).expect("hex digit") as u8)
            .collect();
        Bytes::from(
            digits
                .chunks(2)
                .map(|pair| (pair[0] << 4) | pair[1])
                .collect::<Vec<_>>(),
        )
    }

    fn body(fixture: &[u8]) -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid state fixture")
            .expect("complete state fixture");
        assert_eq!(frame.command, STATE_COMMAND);
        assert_eq!(frame.direction, Direction::Inbound);
        frame.body.to_vec()
    }

    fn state_request() -> Bytes {
        encode_frame(Direction::Outbound, STATE_COMMAND, &[]).expect("state request")
    }

    fn identity_request() -> Bytes {
        encode_frame(Direction::Outbound, IDENTITY_COMMAND, &[]).expect("identity request")
    }

    fn state_reply(body: &[u8]) -> Bytes {
        encode_frame(Direction::Inbound, STATE_COMMAND, body).expect("state reply")
    }

    fn acknowledgement(command: [u8; 2]) -> Bytes {
        encode_frame(Direction::Inbound, command, &[]).expect("acknowledgement")
    }

    fn target() -> ConnectTarget {
        ConnectTarget {
            service: None,
            mac: RedactedMac::from_octets([0; 6]),
        }
    }

    fn ready(state: &openscl4_session::SessionView) -> DeviceState {
        let ConnectionState::Ready(state) = state.connection else {
            panic!("expected a confirmed device state");
        };
        state
    }

    /// Answers every confirmation retry before the deadline with the same frame.
    fn retrying_state_replies(body: &[u8]) -> Vec<(Bytes, Option<Bytes>)> {
        std::iter::repeat_with(|| (state_request(), Some(state_reply(body))))
            .take(RETRIES_UNTIL_DEADLINE)
            .collect()
    }

    fn curve() -> EqualizerSetting {
        EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, -60, 60, -60, 60, -60, 60, -60, 0, 0],
        }
    }

    /// The measured state with the documented equalizer offsets patched for a
    /// reconstructed read-back. No post-write capture exists for these models.
    fn equalizer_read_back(
        fixture: &[u8],
        preset: usize,
        bands: usize,
        first: &[u8],
        second: &[u8],
    ) -> Vec<u8> {
        let mut body = body(fixture);
        body[preset..preset + 2].copy_from_slice(&curve().preset_id.to_le_bytes());
        body[bands..bands + 10].copy_from_slice(first);
        body[bands + 10..bands + 20].copy_from_slice(second);
        body[bands + 21] = 0;
        body
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_measured_a3953_state() {
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
            ])),
            target(),
        );
        let view = handle.confirmed_view().await.expect("captured A3953");
        let state = ready(&view);
        assert_eq!(state.model, ModelDriver::A3953);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(100));
        assert_eq!(state.sound_mode, Some(openscl4_session::SoundMode::Normal));
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );
        assert_eq!(state.press_sensitivity, Some(0));
        assert_eq!(state.settings.wind_noise_suppression, Some(true));
        // The capture reports one equalizer channel and leaves the other absent.
        assert_eq!(
            state.equalizer_left,
            Some(curve_from_body(&body(A3953_STATE), 34))
        );
        assert_eq!(state.equalizer_right, None);
        handle.close().await.expect("release the link");
    }

    fn curve_from_body(baseline: &[u8], offset: usize) -> EqualizerSetting {
        let preset_id = u16::from_le_bytes([baseline[offset - 2], baseline[offset - 1]]);
        let mut volume_adjustments = [0; openscl4_models::EQUALIZER_BANDS];
        // The models expose only the first eight bands of each channel.
        for (gain, byte) in volume_adjustments
            .iter_mut()
            .take(8)
            .zip(&baseline[offset..offset + 8])
        {
            *gain = i16::from(*byte) - 120;
        }
        EqualizerSetting {
            preset_id,
            volume_adjustments,
        }
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_and_restores_the_a3953_ambient_mode() {
        let baseline = body(A3953_STATE);
        let mut noise_canceling = baseline.clone();
        noise_canceling[121..127].copy_from_slice(&[0, 0x30, 0, 0, 1, 1]);
        let mut normal = noise_canceling.clone();
        normal[121..127].copy_from_slice(&[2, 0x30, 0, 0, 1, 1]);

        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (hex(A3953_AMBIENT_NC), Some(acknowledgement([0x06, 0x81]))),
                (state_request(), Some(state_reply(&noise_canceling))),
                (state_request(), Some(state_reply(&noise_canceling))),
                (
                    hex(A3953_AMBIENT_NORMAL),
                    Some(acknowledgement([0x06, 0x81])),
                ),
                (state_request(), Some(state_reply(&normal))),
            ])),
            target(),
        );
        assert_eq!(
            ready(&handle.confirmed_view().await.expect("fixture state")).sound_mode,
            Some(openscl4_session::SoundMode::Normal)
        );

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetAmbientSoundMode(
                openscl4_session::SoundMode::NoiseCanceling,
            ))
            .expect("accept the ambient write")
            .wait()
            .await
            .expect("confirm the ambient write")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(
            state.sound_mode,
            Some(openscl4_session::SoundMode::NoiseCanceling)
        );

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetAmbientSoundMode(
                openscl4_session::SoundMode::Normal,
            ))
            .expect("accept the restore")
            .wait()
            .await
            .expect("confirm the restore")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(state.sound_mode, Some(openscl4_session::SoundMode::Normal));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_and_restores_the_a3953_wind_noise_suppression() {
        let baseline = body(A3953_STATE);
        assert_eq!(baseline[125], 1);
        let mut disabled = baseline.clone();
        disabled[125] = 0;

        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (hex(A3953_WIND_OFF), Some(acknowledgement([0x06, 0x81]))),
                (state_request(), Some(state_reply(&disabled))),
                (state_request(), Some(state_reply(&disabled))),
                (hex(A3953_WIND_ON), Some(acknowledgement([0x06, 0x81]))),
                (state_request(), Some(state_reply(&baseline))),
            ])),
            target(),
        );
        let initial = ready(&handle.confirmed_view().await.expect("fixture state"));
        assert_eq!(initial.settings.wind_noise_suppression, Some(true));
        assert_eq!(
            initial.sound_mode,
            Some(openscl4_session::SoundMode::Normal)
        );

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetExtendedWindNoiseSuppression(false))
            .expect("accept the wind-noise write")
            .wait()
            .await
            .expect("confirm the wind-noise write")
        else {
            panic!("expected a confirmed wind-noise write");
        };
        assert_eq!(state.settings.wind_noise_suppression, Some(false));
        // The whole six-byte block is echoed, so the ambient mode stays as read.
        assert_eq!(state.sound_mode, Some(openscl4_session::SoundMode::Normal));

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetExtendedWindNoiseSuppression(true))
            .expect("accept the wind-noise restore")
            .wait()
            .await
            .expect("confirm the wind-noise restore")
        else {
            panic!("expected the restored wind-noise flag");
        };
        assert_eq!(state.settings.wind_noise_suppression, Some(true));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_a3953_wind_noise_unconfirmed_when_a_neighbour_byte_changes() {
        let baseline = body(A3953_STATE);
        let mut changed = baseline.clone();
        changed[125] = 0;
        // The read-back reports the requested suppression but also rewrote the
        // manual strength nibble the request must echo unchanged.
        changed[122] = 0x40;
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&baseline))),
            (hex(A3953_WIND_OFF), Some(acknowledgement([0x06, 0x81]))),
        ]);
        exchanges.extend(retrying_state_replies(&changed));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        handle.confirmed_view().await.expect("fixture state");

        let result = handle
            .dispatch(SessionCommand::SetExtendedWindNoiseSuppression(false))
            .expect("accept the wind-noise write")
            .wait()
            .await;
        assert!(
            matches!(result, Err(CommandError::ExtendedSoundModeMismatch { .. })),
            "a rewritten neighbour byte must not confirm the wind-noise write: {result:?}"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3953_wind_noise_write_on_an_unknown_control_byte() {
        // Offsets are the six-byte block at body 121-126: wind is 125, manual
        // strength 122 and the transportation option 123.
        for (offset, byte, field) in [
            (125, 0b100, "wind noise"),
            (122, 0x00, "manual noise canceling strength"),
            (123, 3, "transportation option"),
        ] {
            let mut initial = body(A3953_STATE);
            initial[offset] = byte;
            let handle = SessionRunner::start(
                liberty_replay(VecDeque::from([
                    (identity_request(), Some(hex(A3953_IDENTITY))),
                    (state_request(), Some(state_reply(&initial))),
                ])),
                target(),
            );
            handle.confirmed_view().await.expect("edited fixture state");
            assert_eq!(
                handle
                    .dispatch(SessionCommand::SetExtendedWindNoiseSuppression(true))
                    .expect("the command reaches validation")
                    .wait()
                    .await,
                Err(CommandError::Model(ModelError::UnknownSoundModeField(
                    field
                ))),
                "offset {offset}"
            );
            handle.close().await.expect("no frame was sent");
        }
    }

    #[test]
    fn a3953_advertises_only_its_registered_extended_sound_modes() {
        use openscl4_models::{
            ExtendedSoundModeSetting as Setting, NoiseCancelingMode, TransparencyMode,
            TransportationMode,
        };

        let model = ModelDriver::A3953;
        assert!(model.capabilities().extended_sound_mode_write);
        assert!(model.supports_extended_sound_mode(Setting::WindNoiseSuppression(true)));
        assert!(model.supports_extended_sound_mode(Setting::WindNoiseSuppression(false)));
        for setting in [
            Setting::Transparency(TransparencyMode::VocalMode),
            Setting::NoiseCanceling(NoiseCancelingMode::Manual),
            Setting::ManualNoiseCanceling(3),
            Setting::Transportation(TransportationMode::Plane),
        ] {
            assert!(!model.supports_extended_sound_mode(setting), "{setting:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_unregistered_a3953_extended_submodes_before_writing() {
        use openscl4_models::{NoiseCancelingMode, TransparencyMode, TransportationMode};

        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");
        for command in [
            SessionCommand::SetTransparencyMode(TransparencyMode::VocalMode),
            SessionCommand::SetExtendedNoiseCancelingMode(NoiseCancelingMode::Manual),
            SessionCommand::SetExtendedManualNoiseCanceling(3),
            SessionCommand::SetTransportationMode(TransportationMode::Plane),
        ] {
            assert_eq!(
                handle
                    .dispatch(command)
                    .expect("the command reaches validation")
                    .wait()
                    .await,
                Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
            );
        }
        handle.close().await.expect("no frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_both_a3953_spatial_audio_directions() {
        let baseline = body(A3953_STATE);
        let mut enabled = baseline.clone();
        enabled[146..149].copy_from_slice(&[1, 1, 0]);
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (hex(A3953_SPATIAL_ON), Some(acknowledgement([0x10, 0x81]))),
                (state_request(), Some(state_reply(&enabled))),
                (state_request(), Some(state_reply(&enabled))),
                (hex(A3953_SPATIAL_OFF), Some(acknowledgement([0x10, 0x81]))),
                (state_request(), Some(state_reply(&baseline))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");

        let write = SpatialAudioWrite {
            enabled: true,
            mode: None,
            music_mode: Some(SpatialAudioMusicMode::Fixed),
        };
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetSpatialAudio(write))
            .expect("accept the spatial write")
            .wait()
            .await
            .expect("confirm the spatial write")
        else {
            panic!("expected a confirmed write");
        };
        // The content mode is a model setting preserved from the fresh state.
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                enabled: false,
                mode: None,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            }))
            .expect("accept the disable")
            .wait()
            .await
            .expect("confirm the disable")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(
            state.spatial_audio.map(|setting| setting.enabled),
            Some(false)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_a3953_spatial_write_is_not_applied() {
        let baseline = body(A3953_STATE);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&baseline))),
            (hex(A3953_SPATIAL_ON), Some(acknowledgement([0x10, 0x81]))),
        ]);
        // Every confirmation read still reports the disabled controls from the capture.
        exchanges.extend(retrying_state_replies(&baseline));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        handle.confirmed_view().await.expect("fixture state");

        let result = handle
            .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                enabled: true,
                mode: None,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            }))
            .expect("accept the spatial write")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::SpatialAudioMismatch {
                requested: SpatialAudioWrite {
                    enabled: true,
                    mode: None,
                    music_mode: Some(SpatialAudioMusicMode::Fixed),
                },
                observed: Some(SpatialAudioState {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                    music_mode: Some(SpatialAudioMusicMode::Fixed),
                }),
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3953_spatial_content_profile() {
        let baseline = body(A3953_STATE);
        // The content profile closes the three-control block at body 146..149.
        let mut movie = baseline.clone();
        movie[148] = 1;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (
                    hex(A3953_SPATIAL_CONTENT_MOVIE),
                    Some(acknowledgement([0x10, 0x81])),
                ),
                (state_request(), Some(state_reply(&movie))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetSpatialAudioContent(
                SpatialAudioMode::Movie,
            ))
            .expect("accept the content write")
            .wait()
            .await
            .expect("confirm the content write")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Movie,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3953_spatial_content_write_preserves_the_fresh_controls() {
        let baseline = body(A3953_STATE);
        // The fresh state read before the write reports different controls than
        // the confirmed snapshot; the write must echo them and change content.
        let mut fresh = baseline.clone();
        fresh[146..149].copy_from_slice(&[1, 2, 0]);
        let mut after = fresh.clone();
        after[148] = 1;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&fresh))),
                (
                    hex(A3953_SPATIAL_CONTENT_MOVIE_HEAD_TRACKING),
                    Some(acknowledgement([0x10, 0x81])),
                ),
                (state_request(), Some(state_reply(&after))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetSpatialAudioContent(
                SpatialAudioMode::Movie,
            ))
            .expect("accept the content write")
            .wait()
            .await
            .expect("confirm the content write")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Movie,
                music_mode: Some(SpatialAudioMusicMode::HeadTracking),
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_a3953_spatial_content_write_is_not_applied() {
        let baseline = body(A3953_STATE);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&baseline))),
            (
                hex(A3953_SPATIAL_CONTENT_MOVIE),
                Some(acknowledgement([0x10, 0x81])),
            ),
        ]);
        // Every confirmation read still reports the captured music profile.
        exchanges.extend(retrying_state_replies(&baseline));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        handle.confirmed_view().await.expect("fixture state");

        let result = handle
            .dispatch(SessionCommand::SetSpatialAudioContent(
                SpatialAudioMode::Movie,
            ))
            .expect("accept the content write")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::SpatialAudioContentMismatch {
                requested: SpatialAudioMode::Movie,
                observed: Some(SpatialAudioState {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                    music_mode: Some(SpatialAudioMusicMode::Fixed),
                }),
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3953_spatial_content_write_with_an_unknown_content_byte() {
        let mut unknown = body(A3953_STATE);
        unknown[148] = 2;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(state_reply(&unknown))),
            ])),
            target(),
        );
        let state = ready(&handle.confirmed_view().await.expect("documented layout"));
        assert_eq!(state.spatial_audio, None);

        let result = handle
            .dispatch(SessionCommand::SetSpatialAudioContent(
                SpatialAudioMode::Movie,
            ))
            .expect("the command reaches validation")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Model(
                ModelError::InvalidSpatialAudioContentWrite
            ))
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3953_spatial_content_write_before_the_frame_on_an_unknown_fresh_byte() {
        // The confirmed snapshot reports a known profile, but the fresh state read
        // before the write carries an undocumented content byte. The write must be
        // rejected instead of being sent with a guessed value.
        let baseline = body(A3953_STATE);
        let mut unknown = baseline.clone();
        unknown[148] = 2;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&unknown))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");

        let result = handle
            .dispatch(SessionCommand::SetSpatialAudioContent(
                SpatialAudioMode::Movie,
            ))
            .expect("accept the content write")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Model(
                ModelError::InvalidSpatialAudioContentWrite
            ))
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3953_press_sensitivity_write() {
        let baseline = body(A3953_STATE);
        let mut pressed = baseline.clone();
        pressed[155] = 3;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (hex(A3953_PRESS_3), Some(acknowledgement([0x04, 0x85]))),
                (state_request(), Some(state_reply(&pressed))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetPressSensitivity(3))
            .expect("accept the press-sensitivity write")
            .wait()
            .await
            .expect("confirm the press-sensitivity write")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(state.press_sensitivity, Some(3));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_a3953_press_write_is_not_applied() {
        let baseline = body(A3953_STATE);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&baseline))),
            (hex(A3953_PRESS_3), Some(acknowledgement([0x04, 0x85]))),
        ]);
        exchanges.extend(retrying_state_replies(&baseline));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        handle.confirmed_view().await.expect("fixture state");

        let result = handle
            .dispatch(SessionCommand::SetPressSensitivity(3))
            .expect("accept the press-sensitivity write")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::PressSensitivityMismatch {
                requested: 3,
                observed: Some(0),
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_the_out_of_range_a3953_press_sensitivity() {
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");
        let result = handle
            .dispatch(SessionCommand::SetPressSensitivity(5))
            .expect("the command reaches validation")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Model(
                ModelError::InvalidPressSensitivityWrite
            ))
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3953_custom_equalizer_curve() {
        let baseline = body(A3953_STATE);
        let setting = curve();
        let mut after = baseline.clone();
        after[32..34].copy_from_slice(&setting.preset_id.to_le_bytes());
        after[34..54].copy_from_slice(&hex(A3953_EQUALIZER)[13..33]);
        after[55] = 0;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (hex(A3953_EQUALIZER), Some(acknowledgement([0x03, 0x87]))),
                (state_request(), Some(state_reply(&after))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(setting),
                ..Default::default()
            }))
            .expect("accept the equalizer write")
            .wait()
            .await
            .expect("confirm the equalizer write")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(state.equalizer, Some(setting));
        assert_eq!(state.equalizer_left, Some(setting));
        assert_eq!(state.equalizer_right, Some(setting));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3953_equalizer_from_the_measured_channel() {
        let baseline = body(A3953_STATE);
        let setting = curve();
        let mut partial = baseline.clone();
        partial[32..34].copy_from_slice(&setting.preset_id.to_le_bytes());
        // Only the first channel reports the requested curve; the second keeps
        // the capture's absent marker.
        partial[34..44].copy_from_slice(&hex(A3953_EQUALIZER)[13..23]);
        partial[55] = 0;
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&baseline))),
            (hex(A3953_EQUALIZER), Some(acknowledgement([0x03, 0x87]))),
        ]);
        exchanges.push_back((state_request(), Some(state_reply(&partial))));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        handle.confirmed_view().await.expect("fixture state");

        let result = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(setting),
                ..Default::default()
            }))
            .expect("accept the equalizer write")
            .wait()
            .await;
        let Ok(CommandOutcome::Applied(state)) = result else {
            panic!("the measured channel must confirm the A3953 write: {result:?}");
        };
        assert_eq!(state.equalizer_left, Some(setting));
        assert_eq!(state.equalizer_right, None);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3953_equalizer_when_the_earbuds_are_not_paired() {
        let mut disconnected = body(A3953_STATE);
        disconnected[1] = 0;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(state_reply(&disconnected))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("one-earbud state");
        assert!(matches!(
            handle.dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(curve()),
                ..Default::default()
            })),
            Err(DispatchError::EqualizerUnavailable)
        ));
        assert_eq!(
            handle.set_live_equalizer(curve()),
            Err(DispatchError::EqualizerUnavailable)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3953_equalizer_when_pairing_is_lost_before_the_write() {
        let baseline = body(A3953_STATE);
        let mut disconnected = baseline.clone();
        disconnected[1] = 0;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                // The fresh state read before the write reports one earbud.
                (state_request(), Some(state_reply(&disconnected))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");
        let result = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(curve()),
                ..Default::default()
            }))
            .expect("the preset reaches validation")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::EqualizerUnavailable))
        );
        handle.close().await.expect("release the link");
    }

    /// Exercises the shared writes with independent state replies for both models.
    async fn confirm_common_setting_writes(
        identity: &str,
        fixture: &'static [u8],
        cycle_offset: usize,
        auto_power_off_offset: usize,
        wearing_detection_offset: usize,
        low_battery_prompt_offset: usize,
        wearing_tone_offset: usize,
    ) {
        let baseline = body(fixture);
        let mut cycle = baseline.clone();
        cycle[cycle_offset] = 0x07;
        let mut disabled_timer = cycle.clone();
        disabled_timer[auto_power_off_offset] = 0;
        let mut no_wearing_detection = disabled_timer.clone();
        no_wearing_detection[wearing_detection_offset] = 0;
        let mut no_low_battery_prompt = no_wearing_detection.clone();
        no_low_battery_prompt[low_battery_prompt_offset] = 0;
        let mut no_wearing_tone = no_low_battery_prompt.clone();
        no_wearing_tone[wearing_tone_offset] = 0;
        let request = |command, body: &[u8]| {
            encode_frame(Direction::Outbound, command, body).expect("fixed outbound write")
        };
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(Bytes::from_static(fixture))),
                (state_request(), Some(state_reply(&baseline))),
                (request([0x06, 0x82], &[0x07]), None),
                (state_request(), Some(state_reply(&cycle))),
                (state_request(), Some(state_reply(&cycle))),
                (request([0x01, 0x86], &[0x00, 0x02]), None),
                (state_request(), Some(state_reply(&disabled_timer))),
                (state_request(), Some(state_reply(&disabled_timer))),
                (request([0x01, 0x81], &[0x00]), None),
                (state_request(), Some(state_reply(&no_wearing_detection))),
                (state_request(), Some(state_reply(&no_wearing_detection))),
                (request([0x10, 0x82], &[0x00]), None),
                (state_request(), Some(state_reply(&no_low_battery_prompt))),
                (state_request(), Some(state_reply(&no_low_battery_prompt))),
                (request([0x01, 0x8c], &[0x00]), None),
                (state_request(), Some(state_reply(&no_wearing_tone))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let commands = [
            SessionCommand::SetAmbientSoundModeCycle(openscl4_session::AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: true,
            }),
            SessionCommand::SetAutoPowerOff(openscl4_session::AutoPowerOffSetting::Disabled),
            SessionCommand::SetWearingDetection(false),
            SessionCommand::SetLowBatteryPrompt(false),
            SessionCommand::SetWearingTone(false),
        ];
        let mut confirmed = Vec::new();
        for command in commands {
            let CommandOutcome::Applied(state) = handle
                .dispatch(command)
                .expect("queue the common write")
                .wait()
                .await
                .expect("confirm the common write from its state reply")
            else {
                panic!("expected an applied common write");
            };
            confirmed.push(state);
        }
        assert_eq!(
            confirmed[0]
                .settings
                .ambient_sound_mode_cycle
                .map(|value| value.encode()),
            Some(7)
        );
        assert_eq!(
            confirmed[1]
                .auto_power_off
                .map(|value| (value.enabled, value.duration)),
            Some((false, 2)),
            "disabling preserves the captured 30-minute duration index"
        );
        assert_eq!(confirmed[2].wearing_detection, Some(false));
        assert_eq!(confirmed[3].settings.low_battery_prompt, Some(false));
        assert_eq!(confirmed[4].settings.wearing_tone, Some(false));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3953_common_setting_writes() {
        confirm_common_setting_writes(A3953_IDENTITY, A3953_STATE, 120, 140, 133, 144, 143).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3957_common_setting_writes() {
        confirm_common_setting_writes(A3957_IDENTITY, A3957_STATE, 118, 131, 144, 128, 127).await;
    }

    async fn confirm_ldac_write(identity: &str, fixture: &[u8], ldac_offset: usize) {
        let initial = body(fixture);
        let mut applied = initial.clone();
        applied[ldac_offset] = 1;
        let write_command = [0x01, 0xff];
        let read_command = [0x01, 0x7f];
        let write = encode_frame(Direction::Outbound, write_command, &[1])
            .expect("independent LDAC write frame");
        let targeted = encode_frame(Direction::Inbound, read_command, &[1])
            .expect("independent targeted LDAC read-back");
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
                (write, None),
                (
                    encode_frame(Direction::Outbound, read_command, &[])
                        .expect("targeted LDAC request"),
                    Some(targeted),
                ),
                (state_request(), Some(state_reply(&applied))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetLdac(true))
            .expect("queue LDAC while the initial TWS state is confirmed")
            .wait()
            .await
            .expect("confirm LDAC from targeted and bulk read-backs")
        else {
            panic!("expected an applied LDAC write");
        };
        assert_eq!(state.settings.ldac, Some(true));
        assert_eq!(state.ldac_enabled(), Some(true));
        handle.close().await.expect("release the link");
    }

    async fn refuse_ldac_with_unknown_fresh_tws(identity: &str, fixture: &[u8]) {
        let initial = body(fixture);
        let mut unknown_tws = initial.clone();
        unknown_tws[1] = 0xff;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&unknown_tws))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetLdac(true))
                .expect("queue LDAC while the initial TWS state is confirmed")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::LdacUnavailable))
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3953_ldac_from_targeted_and_bulk_read_backs() {
        confirm_ldac_write(A3953_IDENTITY, A3953_STATE, 138).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3957_ldac_from_targeted_and_bulk_read_backs() {
        confirm_ldac_write(A3957_IDENTITY, A3957_STATE, 129).await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a3953_ldac_when_fresh_tws_is_unknown() {
        refuse_ldac_with_unknown_fresh_tws(A3953_IDENTITY, A3953_STATE).await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a3957_ldac_when_fresh_tws_is_unknown() {
        refuse_ldac_with_unknown_fresh_tws(A3957_IDENTITY, A3957_STATE).await;
    }

    use openscl4_models::FamilyButton;

    const BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];
    const RESET_BUTTONS_COMMAND: [u8; 2] = [0x04, 0x82];

    fn outbound(command: [u8; 2], body: &[u8]) -> Bytes {
        encode_frame(Direction::Outbound, command, body).expect("independent outbound frame")
    }

    async fn confirm_button_disable_enable(identity: &str, fixture: &[u8], button_offset: usize) {
        let initial = body(fixture);
        assert_eq!(initial[button_offset], 0x66);
        let mut changed = initial.clone();
        changed[button_offset] = 0x62;
        let mut disabled = changed.clone();
        disabled[button_offset] = 0x6f;
        let steps = [
            (Some(2), 0x62, changed.clone()),
            (None, 0x6f, disabled.clone()),
            (Some(2), 0x62, changed.clone()),
        ];
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(identity))),
            (state_request(), Some(state_reply(&initial))),
        ]);
        let mut current = initial;
        for (_, wire_action, after) in &steps {
            exchanges.push_back((state_request(), Some(state_reply(&current))));
            exchanges.push_back((outbound(BUTTON_COMMAND, &[0, 2, *wire_action]), None));
            exchanges.push_back((state_request(), Some(state_reply(after))));
            current = after.clone();
        }
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));

        for (index, (action, _, _)) in steps.into_iter().enumerate() {
            let CommandOutcome::Applied(state) = handle
                .dispatch(SessionCommand::SetFamilyButtonActionForTws {
                    button: FamilyButton::LeftSinglePress,
                    action,
                    tws_connected: true,
                })
                .expect("queue the button action")
                .wait()
                .await
                .expect("confirm the button action from a fresh state")
            else {
                panic!("expected an applied button write");
            };
            assert_eq!(
                state.button_action(FamilyButton::LeftSinglePress),
                [Some(2), None, Some(2)][index]
            );
            let status = state
                .family_buttons
                .expect("decoded button configuration")
                .status(FamilyButton::LeftSinglePress)
                .expect("left single press remains readable");
            assert_eq!(
                status.disconnected_action, 6,
                "the other TWS half is preserved"
            );
        }
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3953_button_changes_without_an_enabled_frame() {
        confirm_button_disable_enable(A3953_IDENTITY, A3953_STATE, 105).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3957_button_changes_without_an_enabled_frame() {
        confirm_button_disable_enable(A3957_IDENTITY, A3957_STATE, 110).await;
    }

    async fn refuse_button_after_tws_change(identity: &str, fixture: &[u8]) {
        let initial = body(fixture);
        let mut one_earbud = initial.clone();
        one_earbud[1] = 0;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&one_earbud))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetFamilyButtonActionForTws {
                    button: FamilyButton::LeftSinglePress,
                    action: Some(2),
                    tws_connected: true,
                })
                .expect("queue while the original TWS half is current")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::ButtonTwsChanged {
                expected: true,
                observed: Some(false),
            }))
        );
        handle.close().await.expect("no button frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a3953_button_write_after_tws_changes() {
        refuse_button_after_tws_change(A3953_IDENTITY, A3953_STATE).await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a3957_button_write_after_tws_changes() {
        refuse_button_after_tws_change(A3957_IDENTITY, A3957_STATE).await;
    }

    async fn refuse_unknown_button_action(identity: &str, fixture: &[u8], button_offset: usize) {
        let mut initial = body(fixture);
        initial[button_offset] = 0x69;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
            ])),
            target(),
        );
        let state = ready(&handle.confirmed_view().await.expect("fixture state"));
        let buttons = state
            .family_buttons
            .expect("the remaining buttons stay readable");
        assert_eq!(buttons.status(FamilyButton::LeftSinglePress), None);
        assert!(buttons.status(FamilyButton::RightSinglePress).is_some());
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetFamilyButtonActionForTws {
                    button: FamilyButton::LeftSinglePress,
                    action: Some(2),
                    tws_connected: true,
                })
                .expect("queue the typed refusal")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        handle.close().await.expect("no button frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_an_unknown_a3953_button_action_before_writing() {
        refuse_unknown_button_action(A3953_IDENTITY, A3953_STATE, 105).await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_an_unknown_a3957_button_action_before_writing() {
        refuse_unknown_button_action(A3957_IDENTITY, A3957_STATE, 110).await;
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_non_configurable_a3953_long_press() {
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        assert_eq!(
            handle
                .dispatch(SessionCommand::SetFamilyButtonAction {
                    button: FamilyButton::LeftLongPress,
                    action: Some(2),
                })
                .expect("queue the typed refusal")
                .wait()
                .await,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        handle.close().await.expect("no button frame was sent");
    }

    async fn confirm_reset_acknowledgement(identity: &str, fixture: &[u8]) {
        let initial = body(fixture);
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
                (
                    outbound(RESET_BUTTONS_COMMAND, &[]),
                    Some(acknowledgement(RESET_BUTTONS_COMMAND)),
                ),
                (state_request(), Some(state_reply(&initial))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let CommandOutcome::Accepted(state) = handle
            .dispatch(SessionCommand::ResetButtons)
            .expect("queue button reset")
            .wait()
            .await
            .expect("the device acknowledged reset")
        else {
            panic!("an acknowledgement must produce Accepted, not Applied");
        };
        assert!(state.family_buttons.is_some());
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3953_button_reset_only_by_acknowledgement() {
        confirm_reset_acknowledgement(A3953_IDENTITY, A3953_STATE).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3957_button_reset_only_by_acknowledgement() {
        confirm_reset_acknowledgement(A3957_IDENTITY, A3957_STATE).await;
    }

    async fn refuse_unacknowledged_reset(identity: &str, fixture: &[u8]) {
        let initial = body(fixture);
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
                (outbound(RESET_BUTTONS_COMMAND, &[]), None),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        assert!(matches!(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue button reset")
                .wait()
                .await,
            Err(CommandError::Unconfirmed(_))
        ));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn leaves_an_unacknowledged_a3953_reset_unconfirmed() {
        refuse_unacknowledged_reset(A3953_IDENTITY, A3953_STATE).await;
    }

    #[tokio::test(start_paused = true)]
    async fn leaves_an_unacknowledged_a3957_reset_unconfirmed() {
        refuse_unacknowledged_reset(A3957_IDENTITY, A3957_STATE).await;
    }

    #[tokio::test(start_paused = true)]
    async fn reads_the_measured_a3957_state() {
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
            ])),
            target(),
        );
        let view = handle.confirmed_view().await.expect("captured A3957");
        let state = ready(&view);
        assert_eq!(state.model, ModelDriver::A3957);
        // The measured ten-level charging scale counts from one.
        assert_eq!(state.battery.left, Some(90));
        assert_eq!(state.battery.right, Some(90));
        assert_eq!(state.battery.case, Some(30));
        assert_eq!(
            state.sound_mode,
            Some(openscl4_session::SoundMode::NoiseCanceling)
        );
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(
            state.equalizer_left,
            Some(curve_from_body(&body(A3957_STATE), 40))
        );
        assert_eq!(state.equalizer_right, None);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_and_restores_the_a3957_gaming_mode() {
        let baseline = body(A3957_STATE);
        let mut enabled = baseline.clone();
        enabled[146] = 1;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (hex(A3957_GAMING_ON), Some(acknowledgement([0x10, 0x85]))),
                (state_request(), Some(state_reply(&enabled))),
                (state_request(), Some(state_reply(&enabled))),
                (hex(A3957_GAMING_OFF), Some(acknowledgement([0x10, 0x85]))),
                (state_request(), Some(state_reply(&baseline))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetGamingMode(true))
            .expect("accept the gaming-mode write")
            .wait()
            .await
            .expect("confirm the gaming-mode write")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(state.gaming_mode, Some(true));

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetGamingMode(false))
            .expect("accept the restore")
            .wait()
            .await
            .expect("confirm the restore")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(state.gaming_mode, Some(false));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_a3957_gaming_write_is_not_applied() {
        let baseline = body(A3957_STATE);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3957_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3957_STATE))),
            (state_request(), Some(state_reply(&baseline))),
            (hex(A3957_GAMING_ON), Some(acknowledgement([0x10, 0x85]))),
        ]);
        exchanges.extend(retrying_state_replies(&baseline));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        handle.confirmed_view().await.expect("fixture state");

        let result = handle
            .dispatch(SessionCommand::SetGamingMode(true))
            .expect("accept the gaming-mode write")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::GamingModeMismatch {
                requested: true,
                observed: Some(false),
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_and_restores_the_a3957_ambient_mode() {
        let baseline = body(A3957_STATE);
        let mut transparency = baseline.clone();
        transparency[119] = 1;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (
                    hex(A3957_AMBIENT_TRANSPARENCY),
                    Some(acknowledgement([0x06, 0x81])),
                ),
                (state_request(), Some(state_reply(&transparency))),
                (state_request(), Some(state_reply(&transparency))),
                (hex(A3957_AMBIENT_NC), Some(acknowledgement([0x06, 0x81]))),
                (state_request(), Some(state_reply(&baseline))),
            ])),
            target(),
        );
        assert_eq!(
            ready(&handle.confirmed_view().await.expect("fixture state")).sound_mode,
            Some(openscl4_session::SoundMode::NoiseCanceling)
        );

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetAmbientSoundMode(
                openscl4_session::SoundMode::Transparency,
            ))
            .expect("accept the ambient write")
            .wait()
            .await
            .expect("confirm the ambient write")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(
            state.sound_mode,
            Some(openscl4_session::SoundMode::Transparency)
        );

        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetAmbientSoundMode(
                openscl4_session::SoundMode::NoiseCanceling,
            ))
            .expect("accept the restore")
            .wait()
            .await
            .expect("confirm the restore")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(
            state.sound_mode,
            Some(openscl4_session::SoundMode::NoiseCanceling)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_current_a3957_manual_strength_without_writing() {
        let initial = body(A3957_STATE);
        assert_eq!(initial[120], 0x50);
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));

        let outcome = handle
            .dispatch(SessionCommand::SetExtendedManualNoiseCanceling(5))
            .expect("queue the current manual strength")
            .wait()
            .await
            .expect("confirm the current manual strength");

        assert!(matches!(outcome, CommandOutcome::Applied(_)));
        handle.close().await.expect("no write frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3957_manual_strength_when_wind_detection_changes() {
        let initial = body(A3957_STATE);
        assert_eq!(initial[119..126], [0, 0x50, 0, 0, 0, 0, 0]);
        let mut applied = initial.clone();
        applied[120] = 0x30;
        // The read-only wind detector reports wind after the write.
        applied[123] = 0x02;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
                (
                    outbound([0x06, 0x81], &[0, 0x30, 0, 0, 0, 0, 0]),
                    Some(acknowledgement([0x06, 0x81])),
                ),
                (state_request(), Some(state_reply(&applied))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetExtendedManualNoiseCanceling(3))
            .expect("queue the A3957 manual strength")
            .wait()
            .await
            .expect("confirm the A3957 manual strength")
        else {
            panic!("expected an applied A3957 manual strength");
        };
        assert_eq!(
            state.sound_mode,
            Some(openscl4_session::SoundMode::NoiseCanceling)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3957_transportation_migration_in_legacy_order() {
        let mut initial = body(A3957_STATE);
        initial[119..126].copy_from_slice(&[2, 0x52, 1, 0, 3, 2, 0]);
        let mut applied = initial.clone();
        applied[125] = 3;
        let steps = [
            [0, 0x52, 1, 0, 3, 2, 0],
            [0, 0x52, 1, 2, 3, 2, 0],
            [0, 0x52, 1, 2, 3, 2, 3],
            [0, 0x52, 1, 0, 3, 2, 3],
            [2, 0x52, 1, 0, 3, 2, 3],
        ];
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3957_IDENTITY))),
            (state_request(), Some(state_reply(&initial))),
            (state_request(), Some(state_reply(&initial))),
        ]);
        exchanges.extend(steps.into_iter().map(|body| {
            (
                outbound([0x06, 0x81], &body),
                Some(acknowledgement([0x06, 0x81])),
            )
        }));
        exchanges.push_back((state_request(), Some(state_reply(&applied))));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetTransportationMode(
                openscl4_models::TransportationMode::Car,
            ))
            .expect("queue the A3957 transportation scenario")
            .wait()
            .await
            .expect("confirm every ordered migration step")
        else {
            panic!("expected an applied A3957 transportation scenario");
        };
        assert_eq!(state.sound_mode, Some(openscl4_session::SoundMode::Normal));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_apply_an_a3957_migration_without_its_final_root_restore() {
        let mut initial = body(A3957_STATE);
        initial[119..126].copy_from_slice(&[2, 0x52, 1, 0, 3, 2, 0]);
        let mut root_not_restored = initial.clone();
        root_not_restored[119..126].copy_from_slice(&[0, 0x52, 1, 0, 3, 2, 3]);
        let steps = [
            [0, 0x52, 1, 0, 3, 2, 0],
            [0, 0x52, 1, 2, 3, 2, 0],
            [0, 0x52, 1, 2, 3, 2, 3],
            [0, 0x52, 1, 0, 3, 2, 3],
            [2, 0x52, 1, 0, 3, 2, 3],
        ];
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3957_IDENTITY))),
            (state_request(), Some(state_reply(&initial))),
            (state_request(), Some(state_reply(&initial))),
        ]);
        exchanges.extend(steps.into_iter().map(|body| {
            (
                outbound([0x06, 0x81], &body),
                Some(acknowledgement([0x06, 0x81])),
            )
        }));
        exchanges.extend(retrying_state_replies(&root_not_restored));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let result = handle
            .dispatch(SessionCommand::SetTransportationMode(
                openscl4_models::TransportationMode::Car,
            ))
            .expect("queue the A3957 transportation scenario")
            .wait()
            .await;
        assert!(matches!(
            result,
            Err(CommandError::ExtendedSoundModeMismatch { .. })
        ));
        handle.close().await.expect("release the link");
    }

    async fn confirm_a3957_submode(
        initial_controls: [u8; 7],
        command: SessionCommand,
        steps: &[[u8; 7]],
        final_controls: [u8; 7],
    ) {
        let mut initial = body(A3957_STATE);
        initial[119..126].copy_from_slice(&initial_controls);
        let mut applied = initial.clone();
        applied[119..126].copy_from_slice(&final_controls);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3957_IDENTITY))),
            (state_request(), Some(state_reply(&initial))),
            (state_request(), Some(state_reply(&initial))),
        ]);
        exchanges.extend(steps.iter().map(|body| {
            (
                outbound([0x06, 0x81], body),
                Some(acknowledgement([0x06, 0x81])),
            )
        }));
        exchanges.push_back((state_request(), Some(state_reply(&applied))));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        assert!(matches!(
            handle
                .dispatch(command)
                .expect("queue the A3957 sub-mode")
                .wait()
                .await,
            Ok(CommandOutcome::Applied(_))
        ));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3957_transparency_migration_and_root_restore() {
        confirm_a3957_submode(
            [0, 0x50, 0, 0, 0, 0, 0],
            SessionCommand::SetTransparencyMode(openscl4_models::TransparencyMode::VocalMode),
            &[
                [1, 0x50, 0, 0, 0, 0, 0],
                [1, 0x50, 1, 0, 0, 0, 0],
                [0, 0x50, 1, 0, 0, 0, 0],
            ],
            [0, 0x50, 1, 0, 0, 0, 0],
        )
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3957_selectable_noise_canceling_modes() {
        confirm_a3957_submode(
            [0, 0x50, 0, 0, 0, 0, 0],
            SessionCommand::SetExtendedNoiseCancelingMode(
                openscl4_models::NoiseCancelingMode::Transportation,
            ),
            &[[0, 0x50, 0, 2, 0, 0, 0]],
            [0, 0x50, 0, 2, 0, 0, 0],
        )
        .await;
        confirm_a3957_submode(
            [0, 0x50, 0, 2, 0, 0, 3],
            SessionCommand::SetExtendedNoiseCancelingMode(
                openscl4_models::NoiseCancelingMode::Manual,
            ),
            &[[0, 0x50, 0, 0, 0, 0, 3]],
            [0, 0x50, 0, 0, 0, 0, 3],
        )
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3957_wind_suppression_and_preserves_detection() {
        confirm_a3957_submode(
            [2, 0x50, 0, 0, 2, 0, 0],
            SessionCommand::SetExtendedWindNoiseSuppression(true),
            &[
                [1, 0x50, 0, 0, 2, 0, 0],
                [1, 0x50, 0, 0, 3, 0, 0],
                [2, 0x50, 0, 0, 3, 0, 0],
            ],
            [2, 0x50, 0, 0, 3, 0, 0],
        )
        .await;
    }

    #[tokio::test(start_paused = true)]
    async fn stops_an_a3957_migration_when_an_intermediate_ack_is_missing() {
        let mut initial = body(A3957_STATE);
        initial[119..126].copy_from_slice(&[2, 0x52, 1, 0, 3, 2, 0]);
        let mut intermediate = initial.clone();
        intermediate[119..126].copy_from_slice(&[0, 0x52, 1, 2, 3, 2, 0]);
        let confirmed_steps = [[0, 0x52, 1, 0, 3, 2, 0], [0, 0x52, 1, 2, 3, 2, 0]];
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3957_IDENTITY))),
            (state_request(), Some(state_reply(&initial))),
            (state_request(), Some(state_reply(&initial))),
        ]);
        exchanges.extend(confirmed_steps.into_iter().map(|body| {
            (
                outbound([0x06, 0x81], &body),
                Some(acknowledgement([0x06, 0x81])),
            )
        }));
        // The third step is not acknowledged. The replay has no fourth or fifth
        // write, so either one would fail the test before the outcome assertion.
        exchanges.push_back((outbound([0x06, 0x81], &[0, 0x52, 1, 2, 3, 2, 3]), None));
        exchanges.extend(retrying_state_replies(&intermediate));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let result = handle
            .dispatch(SessionCommand::SetTransportationMode(
                openscl4_models::TransportationMode::Car,
            ))
            .expect("queue the A3957 transportation scenario")
            .wait()
            .await;
        assert!(matches!(
            result,
            Err(CommandError::ExtendedSoundModeMismatch { .. })
        ));
        handle.close().await.expect("release the link");
    }

    #[test]
    fn a3957_advertises_only_its_supported_extended_sound_modes() {
        use openscl4_models::{
            ExtendedSoundModeSetting as Setting, NoiseCancelingMode, TransparencyMode,
            TransportationMode,
        };

        let model = ModelDriver::A3957;
        assert!(model.capabilities().extended_sound_mode_write);
        for setting in [
            Setting::Transparency(TransparencyMode::VocalMode),
            Setting::NoiseCanceling(NoiseCancelingMode::Manual),
            Setting::NoiseCanceling(NoiseCancelingMode::Transportation),
            Setting::ManualNoiseCanceling(1),
            Setting::ManualNoiseCanceling(5),
            Setting::Transportation(TransportationMode::Plane),
            Setting::Transportation(TransportationMode::Car),
            Setting::WindNoiseSuppression(true),
        ] {
            assert!(model.supports_extended_sound_mode(setting), "{setting:?}");
        }
        for setting in [
            Setting::NoiseCanceling(NoiseCancelingMode::Adaptive),
            Setting::ManualNoiseCanceling(0),
            Setting::ManualNoiseCanceling(6),
            Setting::Transportation(TransportationMode::Train),
            Setting::Transportation(TransportationMode::Bus),
            Setting::EnvironmentDetection(true),
        ] {
            assert!(!model.supports_extended_sound_mode(setting), "{setting:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_unselectable_a3957_submode_values_before_writing() {
        let initial = body(A3957_STATE);
        let commands = [
            SessionCommand::SetExtendedNoiseCancelingMode(
                openscl4_models::NoiseCancelingMode::Adaptive,
            ),
            SessionCommand::SetTransportationMode(openscl4_models::TransportationMode::Train),
            SessionCommand::SetTransportationMode(openscl4_models::TransportationMode::Bus),
            SessionCommand::SetExtendedMultiSceneNoiseCanceling(
                openscl4_models::MultiSceneNoiseCanceling::Indoor,
            ),
            SessionCommand::SetEnvironmentDetection(true),
            SessionCommand::SetExtendedManualNoiseCanceling(0),
            SessionCommand::SetExtendedManualNoiseCanceling(6),
        ];
        let exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3957_IDENTITY))),
            (state_request(), Some(state_reply(&initial))),
        ]);
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        for command in commands {
            assert_eq!(
                handle
                    .dispatch(command)
                    .expect("queue the unsupported A3957 value")
                    .wait()
                    .await,
                Err(CommandError::Model(ModelError::InvalidSoundModeWrite))
            );
        }
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_a3957_submode_field_never_counts_as_applied() {
        // The manual strength nibble is zero, which is not one of the legacy
        // values. The transition is refused before a frame; it is never
        // normalized to a known strength and reported as applied.
        let mut initial = body(A3957_STATE);
        initial[120] = 0;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(state_reply(&initial))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let result = handle
            .dispatch(SessionCommand::SetExtendedManualNoiseCanceling(1))
            .expect("queue the A3957 manual strength")
            .wait()
            .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::UnknownSoundModeField(
                "manual noise canceling strength"
            )))
        );
        handle.close().await.expect("no frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_a3957_control_byte_refuses_the_transition_before_any_frame() {
        // The requested manual strength is valid, but the measured control
        // block carries an unknown transparency value. Echoing the block would
        // write the legacy default back over a setting the caller never
        // changed, so the transition must be refused with a typed error and no
        // `06 81` frame.
        let initial = body(A3957_STATE);
        let mut pre_read = initial.clone();
        pre_read[119..126].copy_from_slice(&[0, 0x50, 5, 0, 0, 0, 0]);
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&pre_read))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let result = handle
            .dispatch(SessionCommand::SetExtendedManualNoiseCanceling(3))
            .expect("queue the A3957 manual strength")
            .wait_with_admission()
            .await;
        assert_eq!(
            result,
            Err(CommandError::RejectedBeforeWrite(
                ModelError::UnknownSoundModeField("transparency mode")
            ))
        );
        handle.close().await.expect("no frame was sent");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3957_custom_equalizer_curve() {
        let baseline = body(A3957_STATE);
        let setting = curve();
        let mut after = baseline.clone();
        after[38..40].copy_from_slice(&setting.preset_id.to_le_bytes());
        after[40..60].copy_from_slice(&hex(A3957_EQUALIZER)[13..33]);
        after[61] = 0;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
                (state_request(), Some(state_reply(&baseline))),
                (hex(A3957_EQUALIZER), Some(acknowledgement([0x03, 0x87]))),
                (state_request(), Some(state_reply(&after))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(setting),
                ..Default::default()
            }))
            .expect("accept the equalizer write")
            .wait()
            .await
            .expect("confirm the equalizer write")
        else {
            panic!("expected a confirmed write");
        };
        assert_eq!(state.equalizer_left, Some(setting));
        assert_eq!(state.equalizer_right, Some(setting));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3957_equalizer_from_the_measured_channel() {
        let baseline = body(A3957_STATE);
        let setting = curve();
        let mut partial = baseline.clone();
        partial[38..40].copy_from_slice(&setting.preset_id.to_le_bytes());
        // Only the first channel reports the requested curve; the second keeps
        // the capture's absent marker (`FF`). The after-state is derived from the
        // captured state at documented offsets; no post-write capture exists.
        partial[40..50].copy_from_slice(&hex(A3957_EQUALIZER)[13..23]);
        partial[61] = 0;
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3957_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3957_STATE))),
            (state_request(), Some(state_reply(&baseline))),
            (hex(A3957_EQUALIZER), Some(acknowledgement([0x03, 0x87]))),
        ]);
        exchanges.push_back((state_request(), Some(state_reply(&partial))));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        handle.confirmed_view().await.expect("fixture state");

        let result = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(setting),
                ..Default::default()
            }))
            .expect("accept the equalizer write")
            .wait()
            .await;
        let Ok(CommandOutcome::Applied(state)) = result else {
            panic!("the measured channel must confirm the A3957 write: {result:?}");
        };
        assert_eq!(state.equalizer_left, Some(setting));
        assert_eq!(state.equalizer_right, None);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3957_equalizer_when_the_earbuds_are_not_paired() {
        let mut disconnected = body(A3957_STATE);
        disconnected[1] = 0;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(state_reply(&disconnected))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("one-earbud state");
        assert!(matches!(
            handle.dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(curve()),
                ..Default::default()
            })),
            Err(DispatchError::EqualizerUnavailable)
        ));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_contradictory_and_stale_equalizer_read_backs_for_the_liberty_4_and_liberty_5_family()
     {
        // The read-backs below reconstruct the captured body at documented
        // offsets; no post-write capture exists. The replay lists one `03 87`
        // exchange, so a missing or repeated frame fails the test.
        let cases = [
            (
                A3953_IDENTITY,
                A3953_STATE,
                A3953_EQUALIZER,
                32usize,
                34usize,
            ),
            (
                A3957_IDENTITY,
                A3957_STATE,
                A3957_EQUALIZER,
                38usize,
                40usize,
            ),
        ];
        for (identity, fixture, write_hex, preset, bands) in cases {
            let baseline = body(fixture);
            let write = hex(write_hex);
            let requested = curve();
            let contradictory =
                equalizer_read_back(fixture, preset, bands, &write[13..23], &[0x78; 10]);
            let stale = equalizer_read_back(fixture, preset, bands, &[0x3c; 10], &[0xff; 10]);
            for (read_back, observed_left, observed_right) in [
                (
                    contradictory,
                    requested,
                    Some(EqualizerSetting {
                        preset_id: requested.preset_id,
                        volume_adjustments: [0; 10],
                    }),
                ),
                (
                    stale,
                    EqualizerSetting {
                        preset_id: requested.preset_id,
                        volume_adjustments: [-60, -60, -60, -60, -60, -60, -60, -60, 0, 0],
                    },
                    None,
                ),
            ] {
                let mut exchanges = VecDeque::from([
                    (identity_request(), Some(hex(identity))),
                    (state_request(), Some(Bytes::from_static(fixture))),
                    (state_request(), Some(state_reply(&baseline))),
                    (write.clone(), Some(acknowledgement([0x03, 0x87]))),
                ]);
                exchanges.extend(retrying_state_replies(&read_back));
                let handle = SessionRunner::start(liberty_replay(exchanges), target());
                handle.confirmed_view().await.expect("fixture state");
                let result = handle
                    .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                        equalizer: Some(requested),
                        ..Default::default()
                    }))
                    .expect("accept the equalizer write")
                    .wait()
                    .await;
                assert_eq!(
                    result,
                    Err(CommandError::EqualizerMismatch {
                        requested,
                        observed_left: Some(observed_left),
                        observed_right,
                    }),
                    "{identity}"
                );
                handle.close().await.expect("release the link");
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a3953_button_mismatch_ignores_the_enabled_flag_for_disabled_action() {
        let initial = body(A3953_STATE);
        let mut disabled = initial.clone();
        disabled[104] = 1;
        disabled[105] = 0x6f;
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(state_reply(&initial))),
            (state_request(), Some(state_reply(&initial))),
            (outbound(BUTTON_COMMAND, &[0, 2, 0x62]), None),
        ]);
        exchanges.extend(retrying_state_replies(&disabled));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        assert!(matches!(
            handle
                .dispatch(SessionCommand::SetFamilyButtonActionForTws {
                    button: FamilyButton::LeftSinglePress,
                    action: Some(2),
                    tws_connected: true,
                })
                .expect("queue the button write")
                .wait()
                .await,
            Err(CommandError::FamilyButtonMismatch {
                requested: Some(2),
                observed: None,
                ..
            })
        ));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_the_a3953_ambient_sound_prompt_by_read_back() {
        let mut initial = body(A3953_STATE);
        initial[145] = 0;
        let mut applied = initial.clone();
        applied[145] = 1;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
                (outbound([0x10, 0x83], &[1]), None),
                (state_request(), Some(state_reply(&applied))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let CommandOutcome::Applied(state) = handle
            .dispatch(SessionCommand::SetAmbientSoundPrompt(true))
            .expect("queue the measured ambient sound prompt write")
            .wait()
            .await
            .expect("confirm the prompt from its independent state reply")
        else {
            panic!("expected an applied ambient sound prompt");
        };
        assert_eq!(state.settings.ambient_sound_prompt, Some(true));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_all_additional_a3957_setting_writes() {
        let initial = body(A3957_STATE);
        assert_eq!(initial[133..136], [0, 90, 0]);
        let mut touch_disabled = initial.clone();
        touch_disabled[145] = 0;
        let mut leak_enabled = touch_disabled.clone();
        leak_enabled[143] = 1;
        let mut limited = leak_enabled.clone();
        limited[133..136].copy_from_slice(&[1, 85, 0]);
        let mut refreshed = limited.clone();
        refreshed[135] = 2;
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
                (
                    outbound([0x01, 0x83], &[0]),
                    Some(acknowledgement([0x01, 0x83])),
                ),
                (state_request(), Some(state_reply(&touch_disabled))),
                (state_request(), Some(state_reply(&touch_disabled))),
                (
                    outbound([0x10, 0x86], &[1]),
                    Some(acknowledgement([0x10, 0x86])),
                ),
                (state_request(), Some(state_reply(&leak_enabled))),
                (state_request(), Some(state_reply(&leak_enabled))),
                (
                    outbound([0x20, 0x82], &[1, 85]),
                    Some(acknowledgement([0x20, 0x82])),
                ),
                (state_request(), Some(state_reply(&limited))),
                (state_request(), Some(state_reply(&limited))),
                (
                    outbound([0x20, 0x81], &[2]),
                    Some(acknowledgement([0x20, 0x81])),
                ),
                (state_request(), Some(state_reply(&refreshed))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let commands = [
            SessionCommand::SetTouchTone(false),
            SessionCommand::SetSoundLeakCompensation(true),
            SessionCommand::SetLimitHighVolume {
                enabled: true,
                db_limit: 85,
            },
            SessionCommand::SetLimitHighVolumeRefreshRate(
                openscl4_session::VolumeLimitRefreshRate::OneMinute,
            ),
        ];
        let mut confirmed = Vec::new();
        for command in commands {
            let CommandOutcome::Applied(state) = handle
                .dispatch(command)
                .expect("queue the additional A3957 write")
                .wait()
                .await
                .expect("confirm the additional A3957 write")
            else {
                panic!("expected an applied additional setting");
            };
            confirmed.push(state);
        }
        assert_eq!(confirmed[0].touch_tone, Some(false));
        assert_eq!(confirmed[1].sound_leak_compensation, Some(true));
        assert_eq!(
            confirmed[2].settings.limit_high_volume,
            Some(openscl4_session::LimitHighVolume {
                enabled: true,
                db_limit: 85,
                refresh_rate: openscl4_session::VolumeLimitRefreshRate::RealTime,
            })
        );
        assert_eq!(
            confirmed[3].settings.limit_high_volume,
            Some(openscl4_session::LimitHighVolume {
                enabled: true,
                db_limit: 85,
                refresh_rate: openscl4_session::VolumeLimitRefreshRate::OneMinute,
            })
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_liberty_writes_the_model_does_not_report() {
        let handle = SessionRunner::start(
            liberty_replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("fixture state");
        let spatial = handle
            .dispatch(SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                enabled: true,
                mode: None,
                music_mode: Some(SpatialAudioMusicMode::Fixed),
            }))
            .expect("the command reaches validation")
            .wait()
            .await;
        assert!(spatial.is_err(), "A3957 reports no spatial-audio controls");
        let content = handle
            .dispatch(SessionCommand::SetSpatialAudioContent(
                SpatialAudioMode::Movie,
            ))
            .expect("the command reaches validation")
            .wait()
            .await;
        assert!(
            content.is_err(),
            "A3957 exposes no changeable content profile"
        );
        let press = handle
            .dispatch(SessionCommand::SetPressSensitivity(3))
            .expect("the command reaches validation")
            .wait()
            .await;
        assert!(press.is_err(), "A3957 reports no press sensitivity");
        handle.close().await.expect("release the link");
    }

    /// Adds only the mandatory empty startup list to unrelated A3957 replays.
    /// Dedicated multipoint scenarios already carry their own explicit pages.
    fn liberty_replay(mut exchanges: VecDeque<(Bytes, Option<Bytes>)>) -> Replay {
        assert_eq!(
            exchanges.front().map(|(request, _)| request),
            Some(&identity_request())
        );
        let measured_a3957 =
            exchanges.front().and_then(|(_, reply)| reply.as_ref()) == Some(&hex(A3957_IDENTITY));
        let has_explicit_startup_read = exchanges
            .get(2)
            .is_some_and(|(request, _)| request == &outbound(PEERS_COMMAND, &[]));
        if measured_a3957 && !has_explicit_startup_read {
            exchanges.insert(
                2,
                (
                    outbound(PEERS_COMMAND, &[]),
                    Some(
                        encode_frame(Direction::Inbound, PEERS_COMMAND, &[1, 1])
                            .expect("empty one-page A3957 startup list"),
                    ),
                ),
            );
        }
        Replay(exchanges)
    }

    const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];
    const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];
    const DISCONNECT_PEER_COMMAND: [u8; 2] = [0x0b, 0x81];
    const CONNECT_PEER_COMMAND: [u8; 2] = [0x0b, 0x82];
    const FORGET_PEER_COMMAND: [u8; 2] = [0x0b, 0x83];
    const PEERS_PAGE_1: &[u8] = include_bytes!("../../../data/a3954-peers-page-1.bin");
    const PEERS_PAGE_2: &[u8] = include_bytes!("../../../data/a3954-peers-page-2.bin");
    const PEERS_AFTER_FORGET: &[u8] = include_bytes!("../../../data/a3954-peers-after-forget.bin");
    const PEER_ADDRESSES: [[u8; 6]; 4] = [
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x77],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x88],
    ];

    fn peer_chunks(frames: &[Bytes]) -> Bytes {
        Bytes::from(
            frames
                .iter()
                .flat_map(|frame| frame.to_vec())
                .collect::<Vec<_>>(),
        )
    }

    fn captured_peer_chunk() -> Bytes {
        peer_chunks(&[
            Bytes::from_static(PEERS_PAGE_1),
            Bytes::from_static(PEERS_PAGE_2),
        ])
    }

    /// Rebuilds an inbound page from the masked fixed records, changing only
    /// the page envelope, record order and connection flags.
    fn peer_page(total: u8, index: u8, entries: &[(usize, bool)]) -> Bytes {
        let mut records = Vec::new();
        for fixture in [PEERS_PAGE_1, PEERS_PAGE_2] {
            let mut decoder = FrameDecoder::default();
            decoder.push(fixture);
            let body = decoder
                .next_frame()
                .expect("valid peer fixture")
                .expect("complete peer fixture")
                .body;
            let mut offset = 2;
            while offset < body.len() {
                let length = usize::from(body[offset]);
                assert!(length >= 8 && offset + length <= body.len());
                records.push(body[offset..offset + length].to_vec());
                offset += length;
            }
        }
        assert_eq!(records.len(), 4);
        let mut body = vec![total, index];
        for &(slot, connected) in entries {
            let mut record = records[slot].clone();
            record[1] = u8::from(connected);
            body.extend_from_slice(&record);
        }
        encode_frame(Direction::Inbound, PEERS_COMMAND, &body).expect("independent peer page")
    }

    fn peer_page_with_flags(flags: [bool; 4]) -> Bytes {
        peer_chunks(&[
            peer_page(2, 1, &[(0, flags[0]), (1, flags[1])]),
            peer_page(2, 2, &[(2, flags[2]), (3, flags[3])]),
        ])
    }

    fn enabled_multipoint_body(fixture: &[u8], dual_offset: usize) -> Vec<u8> {
        let mut initial = body(fixture);
        initial[dual_offset] = 1;
        initial
    }

    fn multipoint_startup(
        identity: &str,
        fixture: &[u8],
        dual_offset: usize,
    ) -> VecDeque<(Bytes, Option<Bytes>)> {
        VecDeque::from([
            (identity_request(), Some(hex(identity))),
            (
                state_request(),
                Some(state_reply(&enabled_multipoint_body(fixture, dual_offset))),
            ),
            (outbound(PEERS_COMMAND, &[]), Some(captured_peer_chunk())),
        ])
    }

    fn peer_id(handle: &openscl4_session::SessionHandle, slot: usize) -> openscl4_models::PeerId {
        handle
            .dual_connections_peers()
            .expect("a complete confirmed peer list")
            .get(slot)
            .expect("captured peer position")
            .id
    }

    fn peer_flags(handle: &openscl4_session::SessionHandle) -> Option<Vec<bool>> {
        handle
            .dual_connections_peers()
            .map(|peers| peers.iter().map(|peer| peer.connected).collect())
    }

    async fn confirm_liberty_multipoint_toggles(
        identity: &str,
        fixture: &[u8],
        dual_offset: usize,
        initially_enabled: bool,
    ) {
        let mut initial = body(fixture);
        initial[dual_offset] = u8::from(initially_enabled);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(identity))),
            (state_request(), Some(state_reply(&initial))),
        ]);
        if initially_enabled {
            exchanges.push_back((outbound(PEERS_COMMAND, &[]), Some(captured_peer_chunk())));
        }
        let mut current = initial;
        for requested in [!initially_enabled, initially_enabled] {
            exchanges.push_back((state_request(), Some(state_reply(&current))));
            exchanges.push_back((
                outbound(DUAL_CONNECTIONS_COMMAND, &[u8::from(requested)]),
                Some(acknowledgement(DUAL_CONNECTIONS_COMMAND)),
            ));
            current[dual_offset] = u8::from(requested);
            exchanges.push_back((state_request(), Some(state_reply(&current))));
            if requested {
                exchanges.push_back((outbound(PEERS_COMMAND, &[]), Some(captured_peer_chunk())));
            }
        }
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        for requested in [!initially_enabled, initially_enabled] {
            let CommandOutcome::Applied(state) = handle
                .dispatch(SessionCommand::SetDualConnections(requested))
                .expect("queue the Liberty multipoint toggle")
                .wait()
                .await
                .expect("confirm the toggle and any required complete list")
            else {
                panic!("expected an applied multipoint toggle");
            };
            assert_eq!(state.dual_connections, Some(requested));
            assert_eq!(
                peer_flags(&handle),
                requested.then(|| vec![true, true, false, false])
            );
        }
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3953_multipoint_enable_and_disable_with_fixed_frames() {
        confirm_liberty_multipoint_toggles(A3953_IDENTITY, A3953_STATE, 139, false).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3957_multipoint_disable_and_enable_with_fixed_frames() {
        confirm_liberty_multipoint_toggles(A3957_IDENTITY, A3957_STATE, 130, true).await;
    }

    async fn confirm_liberty_peer_operations(identity: &str, fixture: &[u8], dual_offset: usize) {
        let mut exchanges = multipoint_startup(identity, fixture, dual_offset);
        // A cached disconnected flag does not admit a connect while the fresh
        // list still has two active sources.
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(peer_page_with_flags([true, true, false, false])),
        ));
        // Forget is acknowledged, but only the independent fresh list confirms it.
        exchanges.push_back((
            outbound(FORGET_PEER_COMMAND, &PEER_ADDRESSES[1]),
            Some(acknowledgement(FORGET_PEER_COMMAND)),
        ));
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(Bytes::from_static(PEERS_AFTER_FORGET)),
        ));
        // The target moves before both decisions and both confirmations. Every
        // command must still address the original opaque PeerId, not its old slot.
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(peer_page(1, 1, &[(2, false), (0, true), (3, false)])),
        ));
        exchanges.push_back((outbound(CONNECT_PEER_COMMAND, &PEER_ADDRESSES[2]), None));
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(peer_page(1, 1, &[(0, true), (2, true), (3, false)])),
        ));
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(peer_page(1, 1, &[(2, true), (3, false), (0, true)])),
        ));
        exchanges.push_back((outbound(DISCONNECT_PEER_COMMAND, &PEER_ADDRESSES[2]), None));
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(peer_page(1, 1, &[(3, false), (0, true), (2, false)])),
        ));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let forgotten = peer_id(&handle, 1);
        let target_peer = peer_id(&handle, 2);

        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: target_peer })
                .expect("queue the limited peer connect")
                .wait()
                .await,
            Err(CommandError::TooManyConnectedPeers)
        );
        let CommandOutcome::Applied(_) = handle
            .dispatch(SessionCommand::ForgetPeer { id: forgotten })
            .expect("queue the peer forget")
            .wait()
            .await
            .expect("confirm forget from the fresh identities")
        else {
            panic!("expected an applied peer forget");
        };
        assert_eq!(peer_flags(&handle), Some(vec![true, false, false]));

        let CommandOutcome::Applied(_) = handle
            .dispatch(SessionCommand::ConnectPeer { id: target_peer })
            .expect("queue the moved peer connect")
            .wait()
            .await
            .expect("confirm the same moved PeerId")
        else {
            panic!("expected an applied peer connect");
        };
        assert_eq!(peer_flags(&handle), Some(vec![true, true, false]));

        let CommandOutcome::Applied(_) = handle
            .dispatch(SessionCommand::DisconnectPeer { id: target_peer })
            .expect("queue the moved peer disconnect")
            .wait()
            .await
            .expect("confirm the same moved PeerId")
        else {
            panic!("expected an applied peer disconnect");
        };
        assert_eq!(peer_flags(&handle), Some(vec![false, true, false]));
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3953_peer_operations_by_identity_on_fresh_lists() {
        confirm_liberty_peer_operations(A3953_IDENTITY, A3953_STATE, 139).await;
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_a3957_peer_operations_by_identity_on_fresh_lists() {
        confirm_liberty_peer_operations(A3957_IDENTITY, A3957_STATE, 130).await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_incomplete_a3957_read_back_never_confirms_disconnect() {
        let mut exchanges = multipoint_startup(A3957_IDENTITY, A3957_STATE, 130);
        exchanges.push_back((outbound(PEERS_COMMAND, &[]), Some(captured_peer_chunk())));
        exchanges.push_back((outbound(DISCONNECT_PEER_COMMAND, &PEER_ADDRESSES[0]), None));
        // The target's flag already looks correct, but page two is absent. This
        // partial page must not be combined with a later response.
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(peer_page(2, 1, &[(0, false), (1, true)])),
        ));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let first = peer_id(&handle, 0);
        assert!(matches!(
            handle
                .dispatch(SessionCommand::DisconnectPeer { id: first })
                .expect("queue the disconnect")
                .wait()
                .await,
            Err(CommandError::Unconfirmed(_))
        ));
        assert_eq!(peer_flags(&handle), None);
        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: first })
                .err(),
            Some(DispatchError::PeerListUnavailable),
            "an abandoned request cannot be followed by a mixable list read"
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a_vanished_a3953_connect_target_is_not_applied() {
        let mut exchanges = multipoint_startup(A3953_IDENTITY, A3953_STATE, 139);
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(peer_page_with_flags([true, false, false, false])),
        ));
        exchanges.push_back((outbound(CONNECT_PEER_COMMAND, &PEER_ADDRESSES[2]), None));
        exchanges.push_back((
            outbound(PEERS_COMMAND, &[]),
            Some(peer_page(1, 1, &[(0, true), (1, true), (3, false)])),
        ));
        let handle = SessionRunner::start(liberty_replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let target_peer = peer_id(&handle, 2);
        assert_eq!(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: target_peer })
                .expect("queue the connect")
                .wait()
                .await,
            Err(CommandError::PeerListChanged)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn a3953_peer_confirmation_ends_at_its_shared_deadline() {
        use std::time::Duration;

        let mut exchanges = VecDeque::from([
            (
                identity_request(),
                Some(vec![(Duration::ZERO, hex(A3953_IDENTITY))]),
            ),
            (
                state_request(),
                Some(vec![(
                    Duration::ZERO,
                    state_reply(&enabled_multipoint_body(A3953_STATE, 139)),
                )]),
            ),
            (
                outbound(PEERS_COMMAND, &[]),
                Some(vec![(Duration::ZERO, captured_peer_chunk())]),
            ),
            (
                outbound(PEERS_COMMAND, &[]),
                Some(vec![(
                    Duration::ZERO,
                    peer_page_with_flags([true, false, false, false]),
                )]),
            ),
            (outbound(CONNECT_PEER_COMMAND, &PEER_ADDRESSES[2]), None),
        ]);
        for index in 0..8 {
            exchanges.push_back((
                outbound(PEERS_COMMAND, &[]),
                Some(vec![(
                    if index == 7 {
                        Duration::from_millis(400)
                    } else {
                        Duration::ZERO
                    },
                    peer_page_with_flags([true, false, false, false]),
                )]),
            ));
        }
        let handle =
            SessionRunner::start(super::delayed_replay::DelayedReplay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("fixture state"));
        let target_peer = peer_id(&handle, 2);
        let submitted = tokio::time::Instant::now();
        assert!(matches!(
            handle
                .dispatch(SessionCommand::ConnectPeer { id: target_peer })
                .expect("queue the stale connect")
                .wait()
                .await,
            Err(CommandError::Unconfirmed(_))
        ));
        let elapsed = submitted.elapsed();
        assert!(
            elapsed >= Duration::from_secs(4) && elapsed < Duration::from_millis(4100),
            "the 3.9 s stale reply must not extend the 4 s deadline: {elapsed:?}"
        );
        handle.close().await.expect("no ninth poll was sent");
    }
}
