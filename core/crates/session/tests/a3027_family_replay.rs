//! Independent fixed-frame replay of the A3027 and A3030 records.
//!
//! Expected outbound frames are fixed legacy-layout constants, and the inbound
//! states are the checked-in `core/data/a30{27,30}-state.bin` fixtures with the
//! documented body offsets patched. The mutable virtual device is not used.

#![forbid(unsafe_code)]

#[cfg(test)]
#[path = "support/golden_frames.rs"]
mod golden_frames;

#[cfg(test)]
#[path = "support/recording.rs"]
mod recording;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bytes::Bytes;
    use openscl4_models::{ModelError, SoundMode};
    use openscl4_session::{
        CommandError, CommandOutcome, CommandResult, ConnectionState, DeviceState,
        EqualizerSetting, ModelDriver, PendingCommand, SessionCommand, SessionHandle,
    };

    use crate::golden_frames::{GoldenReplay, patched, patched_range};
    use crate::recording::{Recorder, request};

    /// Inbound `01 01` frames built from the legacy A3027 state layout. The
    /// serials at body offsets 44–59 are synthetic (`3027TEST00000000` and
    /// `3030TEST00000000`); no physical capture exists for the pair.
    const A3027_FRAME: &[u8] = include_bytes!("../../../data/a3027-state.bin");
    const A3030_FRAME: &[u8] = include_bytes!("../../../data/a3030-state.bin");

    // Measured command values and body offsets from
    // `lib/src/devices/soundcore/a3027/packets/state_update_packet.rs`.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];
    const WEARING_DETECTION_COMMAND: [u8; 2] = [0x01, 0x81];
    const EQUALIZER_PRESET: std::ops::Range<usize> = 2..4;
    const EQUALIZER_BANDS: std::ops::Range<usize> = 4..12;
    const SOUND_MODE: usize = 35;
    const WEARING_DETECTION: usize = 60;

    /// The measured reference curve: the legacy custom profile with all bands.
    const REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0],
    };
    /// The legacy custom-profile marker with every visible band at zero.
    const SIGNATURE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0,
        volume_adjustments: [0; 10],
    };

    // Fixed outgoing bodies from the legacy command formats. The sound mode
    // echoes the reported controls, the curve writes the measured eight-band
    // block and the flag write has a one-byte body.
    const NOISE_CANCELING_BODY: [u8; 4] = [0x00, 0x00, 0x01, 0x00];
    const SIGNATURE_EQUALIZER_BODY: [u8; 10] =
        [0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78];
    const WEARING_DETECTION_OFF_BODY: [u8; 1] = [0x00];
    const WEARING_DETECTION_ON_BODY: [u8; 1] = [0x01];

    const MODELS: [(ModelDriver, &[u8]); 2] = [
        (ModelDriver::A3027, A3027_FRAME),
        (ModelDriver::A3030, A3030_FRAME),
    ];

    #[tokio::test(start_paused = true)]
    async fn replays_the_reference_state_read_with_fixed_frames() {
        for (model, frame) in MODELS {
            let recorder = Recorder::new();
            let handle = recorder.start(GoldenReplay::new([Bytes::from_static(frame)]));
            let state = ready(&handle).await;
            assert_eq!(state.model, model);
            assert_eq!(state.sound_mode, Some(SoundMode::Normal));
            assert_eq!(state.equalizer, Some(REFERENCE_CURVE));
            assert_eq!(state.equalizer_left, Some(REFERENCE_CURVE));
            assert_eq!(
                state.equalizer_right,
                None,
                "{} writes a single eight-band block",
                model.code()
            );
            assert_eq!(state.wearing_detection, Some(true));
            assert_eq!(
                state
                    .firmware_device
                    .map(|firmware| firmware.to_string())
                    .as_deref(),
                Some("01.20")
            );
            handle.close().await.expect("close the virtual link");

            assert_eq!(
                recorder.commands(),
                vec![IDENTITY_COMMAND, STATE_COMMAND],
                "no identity response is recorded for {}; the state probe follows",
                model.code()
            );
            assert_eq!(recorder.count(&request(IDENTITY_COMMAND, &[])), 1);
            assert_eq!(recorder.count(&request(STATE_COMMAND, &[])), 1);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn replays_a_sound_mode_write_with_a_fixed_frame() {
        for (model, frame) in MODELS {
            let after = patched(frame, &[(SOUND_MODE, 0)]);
            let (recorder, handle) = started(
                [Bytes::from_static(frame), Bytes::from_static(frame), after],
                &[SOUND_MODE_COMMAND],
            );
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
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
            assert_eq!(state.model, model);
            assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
            handle.close().await.expect("close the virtual link");

            assert_eq!(
                recorder.bodies(SOUND_MODE_COMMAND),
                vec![NOISE_CANCELING_BODY.to_vec()],
                "the measured {} body",
                model.code()
            );
            assert_eq!(
                recorder.count(&request(SOUND_MODE_COMMAND, &NOISE_CANCELING_BODY)),
                1
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn replays_an_equalizer_write_with_a_fixed_frame() {
        for (model, frame) in MODELS {
            let mut after = patched_range(frame, EQUALIZER_BANDS, 0x78);
            after = patched(
                &after,
                &[
                    (EQUALIZER_PRESET.start, 0x00),
                    (EQUALIZER_PRESET.end - 1, 0x00),
                ],
            );
            let (recorder, handle) = started(
                [Bytes::from_static(frame), Bytes::from_static(frame), after],
                &[EQUALIZER_COMMAND],
            );
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::ApplyQuickPreset(
                        openscl4_session::QuickPresetValues {
                            equalizer: Some(SIGNATURE_CURVE),
                            ..openscl4_session::QuickPresetValues::default()
                        },
                    ))
                    .expect("queue the equalizer preset"),
            )
            .await
            .expect("confirm the curve") else {
                panic!("expected an applied outcome");
            };
            assert_eq!(state.model, model);
            assert_eq!(state.equalizer, Some(SIGNATURE_CURVE));
            assert_eq!(state.equalizer_left, Some(SIGNATURE_CURVE));
            assert_eq!(state.equalizer_right, None);
            handle.close().await.expect("close the virtual link");

            assert_eq!(
                recorder.bodies(EQUALIZER_COMMAND),
                vec![SIGNATURE_EQUALIZER_BODY.to_vec()],
                "the measured {} eight-band body",
                model.code()
            );
            assert_eq!(
                recorder.count(&request(EQUALIZER_COMMAND, &SIGNATURE_EQUALIZER_BODY)),
                1
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn replays_the_wearing_detection_cycle_with_fixed_frames() {
        for (model, frame) in MODELS {
            let off = patched(frame, &[(WEARING_DETECTION, 0)]);
            let (recorder, handle) = started(
                [
                    Bytes::from_static(frame),
                    Bytes::from_static(frame),
                    off.clone(),
                    off,
                    Bytes::from_static(frame),
                ],
                &[],
            );
            ready(&handle).await;

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetWearingDetection(false))
                    .expect("queue wearing detection off"),
            )
            .await
            .expect("confirm wearing detection off") else {
                panic!("expected an applied outcome");
            };
            assert_eq!(state.wearing_detection, Some(false));

            let CommandOutcome::Applied(state) = wait(
                handle
                    .dispatch(SessionCommand::SetWearingDetection(true))
                    .expect("queue wearing detection on"),
            )
            .await
            .expect("confirm wearing detection on") else {
                panic!("expected an applied outcome");
            };
            assert_eq!(state.wearing_detection, Some(true));
            handle.close().await.expect("close the virtual link");

            assert_eq!(
                recorder.bodies(WEARING_DETECTION_COMMAND),
                vec![
                    WEARING_DETECTION_OFF_BODY.to_vec(),
                    WEARING_DETECTION_ON_BODY.to_vec()
                ],
                "the measured {} flag bodies",
                model.code()
            );
            assert_eq!(
                recorder.count(&request(
                    WEARING_DETECTION_COMMAND,
                    &WEARING_DETECTION_OFF_BODY
                )),
                1
            );
            assert_eq!(
                recorder.count(&request(
                    WEARING_DETECTION_COMMAND,
                    &WEARING_DETECTION_ON_BODY
                )),
                1
            );
            assert!(
                recorder
                    .bodies(WEARING_DETECTION_COMMAND)
                    .iter()
                    .all(|body| body.len() == 1),
                "the flag write has a one-byte body"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_wearing_detection_when_the_state_flag_is_unknown() {
        // The legacy parser treats every non-one byte as false; an unrecognized
        // value is unknown state, so no write can be built from it.
        let unknown = patched(A3027_FRAME, &[(WEARING_DETECTION, 2)]);
        let (recorder, handle) = started([unknown], &[]);
        let state = ready(&handle).await;
        assert_eq!(
            state.wearing_detection, None,
            "an unrecognized byte is not a confirmed disabled flag"
        );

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
        handle.close().await.expect("close the virtual link");
        assert!(recorder.bodies(WEARING_DETECTION_COMMAND).is_empty());
        assert_eq!(
            recorder.commands(),
            vec![IDENTITY_COMMAND, STATE_COMMAND, STATE_COMMAND],
            "the fresh state read refuses the write before a frame"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn an_unknown_read_back_flag_does_not_confirm_the_wearing_detection_write() {
        let unknown = patched(A3027_FRAME, &[(WEARING_DETECTION, 2)]);
        let (recorder, handle) = started(
            [
                Bytes::from_static(A3027_FRAME),
                Bytes::from_static(A3027_FRAME),
                unknown,
            ],
            &[],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetWearingDetection(false))
                .expect("queue the flag write"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::WearingDetectionMismatch {
                requested: false,
                observed: None,
            }),
            "an unrecognized read-back byte never confirms the write"
        );
        handle.close().await.expect("close the virtual link");
        assert_eq!(
            recorder.bodies(WEARING_DETECTION_COMMAND),
            vec![WEARING_DETECTION_OFF_BODY.to_vec()],
            "the flag write is sent once and the read-back is polled"
        );
    }

    fn started(
        states: impl IntoIterator<Item = Bytes>,
        acks: &[[u8; 2]],
    ) -> (Recorder, SessionHandle) {
        let mut replay = GoldenReplay::new(states);
        for command in acks {
            replay = replay.with_ack(*command);
        }
        let recorder = Recorder::new();
        let handle = recorder.start(replay);
        (recorder, handle)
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
}
