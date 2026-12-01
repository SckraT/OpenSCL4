//! End-to-end Liberty 4 (A3953) and Liberty 5 (A3957) sessions on the virtual transport.
//!
//! Every expected outbound frame below is the documented legacy wire format built
//! from the masked pilot capture, so the replay transport compares the session's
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
mod tests {
    use std::collections::VecDeque;

    use bytes::Bytes;
    use openscl4_models::{IDENTITY_COMMAND, ModelError, STATE_COMMAND};
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError,
        EqualizerSetting, ModelDriver, PresetFieldMismatch, QuickPresetValues, SessionCommand,
        SessionRunner, SpatialAudioMode, SpatialAudioMusicMode, SpatialAudioState,
        SpatialAudioWrite,
    };
    use openscl4_transport::{ConnectTarget, RedactedMac};

    use super::capture_replay::Replay;

    /// The measured `01 01` body with the synthetic model-prefixed serial.
    const A3953_STATE: &[u8] = include_bytes!("../../../data/a3953-pilot-state.bin");
    /// The measured `01 01` body with the synthetic model-prefixed serial.
    const A3957_STATE: &[u8] = include_bytes!("../../../data/a3957-pilot-state.bin");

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

    #[tokio::test(start_paused = true)]
    async fn reads_the_measured_a3953_state() {
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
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
        // The capture reports one equalizer channel and leaves the other absent.
        assert_eq!(
            state.equalizer_left,
            Some(curve_from_pilot(&body(A3953_STATE), 34))
        );
        assert_eq!(state.equalizer_right, None);
        handle.close().await.expect("release the link");
    }

    fn curve_from_pilot(pilot: &[u8], offset: usize) -> EqualizerSetting {
        let preset_id = u16::from_le_bytes([pilot[offset - 2], pilot[offset - 1]]);
        let mut volume_adjustments = [0; openscl4_models::EQUALIZER_BANDS];
        // The models expose only the first eight bands of each channel.
        for (gain, byte) in volume_adjustments
            .iter_mut()
            .take(8)
            .zip(&pilot[offset..offset + 8])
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
        let pilot = body(A3953_STATE);
        let mut noise_canceling = pilot.clone();
        noise_canceling[121..127].copy_from_slice(&[0, 0x30, 0, 0, 1, 1]);
        let mut normal = noise_canceling.clone();
        normal[121..127].copy_from_slice(&[2, 0x30, 0, 0, 1, 1]);

        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&pilot))),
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
            ready(&handle.confirmed_view().await.expect("pilot state")).sound_mode,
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
    async fn confirms_both_a3953_spatial_audio_directions() {
        let pilot = body(A3953_STATE);
        let mut enabled = pilot.clone();
        enabled[146..149].copy_from_slice(&[1, 1, 0]);
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&pilot))),
                (hex(A3953_SPATIAL_ON), Some(acknowledgement([0x10, 0x81]))),
                (state_request(), Some(state_reply(&enabled))),
                (state_request(), Some(state_reply(&enabled))),
                (hex(A3953_SPATIAL_OFF), Some(acknowledgement([0x10, 0x81]))),
                (state_request(), Some(state_reply(&pilot))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("pilot state");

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
        let pilot = body(A3953_STATE);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&pilot))),
            (hex(A3953_SPATIAL_ON), Some(acknowledgement([0x10, 0x81]))),
        ]);
        // Every confirmation read still reports the disabled pilot controls.
        exchanges.extend(retrying_state_replies(&pilot));
        let handle = SessionRunner::start(Replay(exchanges), target());
        handle.confirmed_view().await.expect("pilot state");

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
        let pilot = body(A3953_STATE);
        // The content profile closes the three-control block at body 146..149.
        let mut movie = pilot.clone();
        movie[148] = 1;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&pilot))),
                (
                    hex(A3953_SPATIAL_CONTENT_MOVIE),
                    Some(acknowledgement([0x10, 0x81])),
                ),
                (state_request(), Some(state_reply(&movie))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("pilot state");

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
        let pilot = body(A3953_STATE);
        // The fresh state read before the write reports different controls than
        // the confirmed snapshot; the write must echo them and change content.
        let mut fresh = pilot.clone();
        fresh[146..149].copy_from_slice(&[1, 2, 0]);
        let mut after = fresh.clone();
        after[148] = 1;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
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
        handle.confirmed_view().await.expect("pilot state");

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
        let pilot = body(A3953_STATE);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&pilot))),
            (
                hex(A3953_SPATIAL_CONTENT_MOVIE),
                Some(acknowledgement([0x10, 0x81])),
            ),
        ]);
        // Every confirmation read still reports the captured music profile.
        exchanges.extend(retrying_state_replies(&pilot));
        let handle = SessionRunner::start(Replay(exchanges), target());
        handle.confirmed_view().await.expect("pilot state");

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
            Replay(VecDeque::from([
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
        let pilot = body(A3953_STATE);
        let mut unknown = pilot.clone();
        unknown[148] = 2;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&unknown))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("pilot state");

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
        let pilot = body(A3953_STATE);
        let mut pressed = pilot.clone();
        pressed[155] = 3;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&pilot))),
                (hex(A3953_PRESS_3), Some(acknowledgement([0x04, 0x85]))),
                (state_request(), Some(state_reply(&pressed))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("pilot state");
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
        let pilot = body(A3953_STATE);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&pilot))),
            (hex(A3953_PRESS_3), Some(acknowledgement([0x04, 0x85]))),
        ]);
        exchanges.extend(retrying_state_replies(&pilot));
        let handle = SessionRunner::start(Replay(exchanges), target());
        handle.confirmed_view().await.expect("pilot state");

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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("pilot state");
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
        let pilot = body(A3953_STATE);
        let setting = curve();
        let mut after = pilot.clone();
        after[32..34].copy_from_slice(&setting.preset_id.to_le_bytes());
        after[34..54].copy_from_slice(&hex(A3953_EQUALIZER)[13..33]);
        after[55] = 0;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                (state_request(), Some(state_reply(&pilot))),
                (hex(A3953_EQUALIZER), Some(acknowledgement([0x03, 0x87]))),
                (state_request(), Some(state_reply(&after))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("pilot state");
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
    async fn a_one_channel_a3953_equalizer_confirmation_is_not_applied() {
        let pilot = body(A3953_STATE);
        let setting = curve();
        let mut partial = pilot.clone();
        partial[32..34].copy_from_slice(&setting.preset_id.to_le_bytes());
        // Only the first channel reports the requested curve; the second keeps
        // the capture's absent marker.
        partial[34..44].copy_from_slice(&hex(A3953_EQUALIZER)[13..23]);
        partial[55] = 0;
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3953_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3953_STATE))),
            (state_request(), Some(state_reply(&pilot))),
            (hex(A3953_EQUALIZER), Some(acknowledgement([0x03, 0x87]))),
        ]);
        exchanges.extend(retrying_state_replies(&partial));
        let handle = SessionRunner::start(Replay(exchanges), target());
        handle.confirmed_view().await.expect("pilot state");

        let result = handle
            .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(setting),
                ..Default::default()
            }))
            .expect("accept the equalizer write")
            .wait()
            .await;
        let Err(CommandError::PresetMismatch { field, .. }) = result else {
            panic!("a one-channel read-back must not confirm a stereo write: {result:?}");
        };
        let PresetFieldMismatch::StereoEqualizer {
            requested,
            observed_left,
            observed_right,
        } = field
        else {
            panic!("the equalizer field did not confirm: {field:?}");
        };
        assert_eq!(requested, setting);
        // The first channel reported the requested preset; the second never
        // reported a curve, so the write is unconfirmed.
        assert_eq!(
            observed_left.map(|curve| curve.preset_id),
            Some(setting.preset_id)
        );
        assert_eq!(observed_right, None);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3953_equalizer_when_the_earbuds_are_not_paired() {
        let mut disconnected = body(A3953_STATE);
        disconnected[1] = 0;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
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
            handle.set_eq_live(curve()),
            Err(DispatchError::EqualizerUnavailable)
        );
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_the_a3953_equalizer_when_pairing_is_lost_before_the_write() {
        let pilot = body(A3953_STATE);
        let mut disconnected = pilot.clone();
        disconnected[1] = 0;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
                // The fresh state read before the write reports one earbud.
                (state_request(), Some(state_reply(&disconnected))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("pilot state");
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
        let pilot = body(fixture);
        let mut cycle = pilot.clone();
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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(Bytes::from_static(fixture))),
                (state_request(), Some(state_reply(&pilot))),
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
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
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
        ready(&handle.confirmed_view().await.expect("pilot state"));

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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&unknown_tws))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("pilot state"));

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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&one_earbud))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
            ])),
            target(),
        );
        let state = ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3953_STATE))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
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
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(identity))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
                (outbound(RESET_BUTTONS_COMMAND, &[]), None),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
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
            Some(curve_from_pilot(&body(A3957_STATE), 40))
        );
        assert_eq!(state.equalizer_right, None);
        handle.close().await.expect("release the link");
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_and_restores_the_a3957_gaming_mode() {
        let pilot = body(A3957_STATE);
        let mut enabled = pilot.clone();
        enabled[146] = 1;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
                (state_request(), Some(state_reply(&pilot))),
                (hex(A3957_GAMING_ON), Some(acknowledgement([0x10, 0x85]))),
                (state_request(), Some(state_reply(&enabled))),
                (state_request(), Some(state_reply(&enabled))),
                (hex(A3957_GAMING_OFF), Some(acknowledgement([0x10, 0x85]))),
                (state_request(), Some(state_reply(&pilot))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("pilot state"));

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
        let pilot = body(A3957_STATE);
        let mut exchanges = VecDeque::from([
            (identity_request(), Some(hex(A3957_IDENTITY))),
            (state_request(), Some(Bytes::from_static(A3957_STATE))),
            (state_request(), Some(state_reply(&pilot))),
            (hex(A3957_GAMING_ON), Some(acknowledgement([0x10, 0x85]))),
        ]);
        exchanges.extend(retrying_state_replies(&pilot));
        let handle = SessionRunner::start(Replay(exchanges), target());
        handle.confirmed_view().await.expect("pilot state");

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
        let pilot = body(A3957_STATE);
        let mut transparency = pilot.clone();
        transparency[119] = 1;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
                (state_request(), Some(state_reply(&pilot))),
                (
                    hex(A3957_AMBIENT_TRANSPARENCY),
                    Some(acknowledgement([0x06, 0x81])),
                ),
                (state_request(), Some(state_reply(&transparency))),
                (state_request(), Some(state_reply(&transparency))),
                (hex(A3957_AMBIENT_NC), Some(acknowledgement([0x06, 0x81]))),
                (state_request(), Some(state_reply(&pilot))),
            ])),
            target(),
        );
        assert_eq!(
            ready(&handle.confirmed_view().await.expect("pilot state")).sound_mode,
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
    async fn confirms_the_a3957_custom_equalizer_curve() {
        let pilot = body(A3957_STATE);
        let setting = curve();
        let mut after = pilot.clone();
        after[38..40].copy_from_slice(&setting.preset_id.to_le_bytes());
        after[40..60].copy_from_slice(&hex(A3957_EQUALIZER)[13..33]);
        after[61] = 0;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
                (state_request(), Some(state_reply(&pilot))),
                (hex(A3957_EQUALIZER), Some(acknowledgement([0x03, 0x87]))),
                (state_request(), Some(state_reply(&after))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
    async fn refuses_the_a3957_equalizer_when_the_earbuds_are_not_paired() {
        let mut disconnected = body(A3957_STATE);
        disconnected[1] = 0;
        let handle = SessionRunner::start(
            Replay(VecDeque::from([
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
        let handle = SessionRunner::start(Replay(exchanges), target());
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3953_IDENTITY))),
                (state_request(), Some(state_reply(&initial))),
                (state_request(), Some(state_reply(&initial))),
                (outbound([0x10, 0x83], &[1]), None),
                (state_request(), Some(state_reply(&applied))),
            ])),
            target(),
        );
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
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
        ready(&handle.confirmed_view().await.expect("pilot state"));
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
            Replay(VecDeque::from([
                (identity_request(), Some(hex(A3957_IDENTITY))),
                (state_request(), Some(Bytes::from_static(A3957_STATE))),
            ])),
            target(),
        );
        handle.confirmed_view().await.expect("pilot state");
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
}
