//! Independent fixed-frame replay of the A3031 identity, state and writes.
//!
//! Expected outbound frames are fixed legacy-layout constants, and the inbound
//! states are the checked-in `core/data/a3031-*.bin` fixtures with the
//! documented body offsets patched. The mutable virtual device is not used, so
//! a read-back cannot confirm a write merely because the mock copied it.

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
        AutoPowerOff, AutoPowerOffSetting, CommandError, CommandOutcome, CommandResult,
        ConnectionState, DeviceState, DispatchError, EqualizerSetting, ModelDriver, PendingCommand,
        PresetFieldMismatch, QuickPresetValues, SessionCommand, SessionError, SessionHandle,
    };

    use crate::golden_frames::{GoldenReplay, patched, patched_range};
    use crate::recording::{Recorder, request};

    /// Inbound `01 05` identity and `01 01` state frames from the legacy A3031
    /// layouts. The serial and firmware values are synthetic; no physical
    /// capture exists. See `core/data/README.md#a3031-identity-and-state`.
    const IDENTITY_FRAME: &[u8] = include_bytes!("../../../data/a3031-identity.bin");
    const STATE_FRAME: &[u8] = include_bytes!("../../../data/a3031-state.bin");

    // Measured command values and body offsets from
    // `lib/src/devices/soundcore/a3031/packets/state_update_packet.rs`.
    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];
    const EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];
    const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
    const TWS_CONNECTED: usize = 1;
    const EQUALIZER_PRESET: std::ops::Range<usize> = 6..8;
    const EQUALIZER_CHANNEL_1: std::ops::Range<usize> = 8..16;
    const EQUALIZER_CHANNEL_2: std::ops::Range<usize> = 16..24;
    const SOUND_MODE: usize = 36;
    const AUTO_POWER_OFF: std::ops::Range<usize> = 42..44;

    /// The measured reference curve carried by both channel blocks.
    const REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0],
    };
    /// The legacy custom-profile marker with every visible band at zero.
    const SIGNATURE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0,
        volume_adjustments: [0; 10],
    };

    // Fixed outgoing bodies from the legacy command formats. The preset and
    // both channel blocks are written as measured (`set_equalizer`), the sound
    // mode echoes the reported controls, and the disable keeps the previous
    // half-hour index.
    const NOISE_CANCELING_BODY: [u8; 4] = [0x00, 0x00, 0x01, 0x00];
    const TRANSPARENCY_BODY: [u8; 4] = [0x01, 0x00, 0x01, 0x00];
    const SIGNATURE_EQUALIZER_BODY: [u8; 18] = [
        0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78,
    ];
    const DISABLE_AUTO_POWER_OFF_BODY: [u8; 2] = [0x00, 0x01];
    const ENABLE_AUTO_POWER_OFF_BODY: [u8; 2] = [0x01, 0x03];

    #[tokio::test(start_paused = true)]
    async fn replays_the_identity_state_and_both_equalizer_channels() {
        let recorder = Recorder::new();
        let handle = recorder.start(
            GoldenReplay::new([Bytes::from_static(STATE_FRAME)])
                .with_identity(Bytes::from_static(IDENTITY_FRAME)),
        );
        let state = ready(&handle).await;
        assert_eq!(state.model, ModelDriver::A3031);
        assert_eq!(
            state
                .firmware_left
                .map(|firmware| firmware.to_string())
                .as_deref(),
            Some("01.10"),
            "the left firmware comes from the separate identity response"
        );
        assert_eq!(
            state
                .firmware_right
                .map(|firmware| firmware.to_string())
                .as_deref(),
            Some("01.20")
        );
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(state.equalizer_left, Some(REFERENCE_CURVE));
        assert_eq!(state.equalizer_right, Some(REFERENCE_CURVE));
        assert_eq!(state.equalizer, Some(REFERENCE_CURVE));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );
        handle.close().await.expect("close the virtual link");

        assert_eq!(recorder.commands(), vec![IDENTITY_COMMAND, STATE_COMMAND]);
        assert_eq!(recorder.count(&request(IDENTITY_COMMAND, &[])), 1);
        assert_eq!(recorder.count(&request(STATE_COMMAND, &[])), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn confirms_both_equalizer_channels_from_a_fixed_read_back() {
        let read_back = both_channels(STATE_FRAME, SIGNATURE_CURVE);
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
                read_back,
            ],
            &[EQUALIZER_COMMAND],
        );
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(preset_equalizer(SIGNATURE_CURVE))
                .expect("queue the equalizer preset"),
        )
        .await
        .expect("confirm the curve on both channels");
        assert_eq!(state.equalizer_left, Some(SIGNATURE_CURVE));
        assert_eq!(state.equalizer_right, Some(SIGNATURE_CURVE));
        assert_eq!(state.equalizer, Some(SIGNATURE_CURVE));
        handle.close().await.expect("close the virtual link");

        assert_eq!(
            recorder.bodies(EQUALIZER_COMMAND),
            vec![SIGNATURE_EQUALIZER_BODY.to_vec()],
            "the measured two-channel write body"
        );
        assert_eq!(
            recorder.count(&request(EQUALIZER_COMMAND, &SIGNATURE_EQUALIZER_BODY)),
            1
        );
        assert_eq!(
            recorder.commands(),
            vec![
                IDENTITY_COMMAND,
                STATE_COMMAND,
                STATE_COMMAND,
                EQUALIZER_COMMAND,
                STATE_COMMAND,
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn requires_both_equalizer_channels_in_the_read_back() {
        // The fixed reply changes only the first channel, like a device that
        // applies one of the two blocks; the second channel keeps the old curve.
        let read_back = first_channel_only(STATE_FRAME, SIGNATURE_CURVE);
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
                read_back,
            ],
            &[EQUALIZER_COMMAND],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(preset_equalizer(SIGNATURE_CURVE))
                .expect("queue the equalizer preset"),
        )
        .await;
        let Err(CommandError::PresetMismatch {
            field:
                PresetFieldMismatch::StereoEqualizer {
                    requested,
                    observed_left,
                    observed_right,
                },
            confirmed,
        }) = result
        else {
            panic!("a single changed channel must not confirm the stereo write, got {result:?}");
        };
        assert_eq!(requested, SIGNATURE_CURVE);
        assert_eq!(observed_left, Some(SIGNATURE_CURVE));
        // The preset id is shared by both blocks, so the unchanged second
        // channel keeps the previous bands under the new preset id.
        let previous_second_channel = EqualizerSetting {
            preset_id: SIGNATURE_CURVE.preset_id,
            volume_adjustments: REFERENCE_CURVE.volume_adjustments,
        };
        assert_eq!(
            observed_right,
            Some(previous_second_channel),
            "the second channel kept the previous bands"
        );
        assert_eq!(confirmed.equalizer_right, Some(previous_second_channel));
        handle.close().await.expect("close the virtual link");

        assert_eq!(recorder.bodies(EQUALIZER_COMMAND).len(), 1);
        assert_eq!(
            recorder.count(&request(EQUALIZER_COMMAND, &SIGNATURE_EQUALIZER_BODY)),
            1
        );
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_mixed_preset_before_any_write_when_the_equalizer_is_unavailable() {
        let disconnected = disconnected_tws(STATE_FRAME);
        let transparency = patched(&disconnected, &[(SOUND_MODE, 1)]);
        let (recorder, handle) = started(
            [disconnected.clone(), disconnected, transparency],
            &[SOUND_MODE_COMMAND],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: Some(SIGNATURE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the mixed preset"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidEqualizerWrite)),
            "the equalizer field is unavailable in the confirmed state"
        );
        assert_eq!(snapshot(&handle).sound_mode, Some(SoundMode::Normal));
        handle.close().await.expect("close the virtual link");

        assert!(
            recorder.bodies(SOUND_MODE_COMMAND).is_empty(),
            "the sound mode must not change before the unavailable equalizer"
        );
        assert!(recorder.bodies(EQUALIZER_COMMAND).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_a_live_equalizer_value_when_the_equalizer_is_unavailable() {
        let (recorder, handle) = started([disconnected_tws(STATE_FRAME)], &[]);
        ready(&handle).await;

        assert_eq!(
            handle.set_eq_live(SIGNATURE_CURVE),
            Err(DispatchError::EqualizerUnavailable)
        );
        handle.close().await.expect("close the virtual link");
        assert!(recorder.bodies(EQUALIZER_COMMAND).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn rejects_an_auto_power_off_disable_with_an_unknown_index() {
        let unknown = patched(
            STATE_FRAME,
            &[(AUTO_POWER_OFF.start, 1), (AUTO_POWER_OFF.end - 1, 9)],
        );
        let (recorder, handle) = started([unknown], &[AUTO_POWER_OFF_COMMAND]);
        let state = ready(&handle).await;
        assert_eq!(
            state.auto_power_off, None,
            "an index outside the half-hour table is not a confirmed setting"
        );

        assert_eq!(
            wait(
                handle
                    .dispatch(SessionCommand::SetAutoPowerOff(
                        AutoPowerOffSetting::Disabled
                    ))
                    .expect("queue the typed rejection"),
            )
            .await,
            Err(CommandError::Model(ModelError::InvalidAutoPowerOffWrite))
        );
        handle.close().await.expect("close the virtual link");
        assert!(
            recorder.bodies(AUTO_POWER_OFF_COMMAND).is_empty(),
            "an unconfirmed index must not reach the transport"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_confirmed_preset_field_when_tws_changes_before_the_equalizer() {
        let disconnected = disconnected_tws(STATE_FRAME);
        let transparency = patched(&disconnected, &[(SOUND_MODE, 1)]);
        let (recorder, handle) = started(
            [Bytes::from_static(STATE_FRAME), disconnected, transparency],
            &[SOUND_MODE_COMMAND],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: Some(SIGNATURE_CURVE),
                    ..QuickPresetValues::default()
                }))
                .expect("queue the mixed preset"),
        )
        .await;
        let Err(CommandError::PresetInterrupted {
            error,
            may_have_written,
            confirmed,
        }) = result
        else {
            panic!("expected the partial preset contract, got {result:?}");
        };
        assert_eq!(
            error,
            SessionError::Model(ModelError::InvalidEqualizerWrite)
        );
        assert!(!may_have_written);
        assert_eq!(confirmed.sound_mode, Some(SoundMode::Transparency));
        assert_eq!(snapshot(&handle).sound_mode, Some(SoundMode::Transparency));
        handle.close().await.expect("close the virtual link");

        assert_eq!(
            recorder.bodies(SOUND_MODE_COMMAND),
            vec![TRANSPARENCY_BODY.to_vec()]
        );
        assert!(
            recorder.bodies(EQUALIZER_COMMAND).is_empty(),
            "the equalizer write must not be sent"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn replays_a_sound_mode_write_with_a_fixed_frame() {
        let after = patched(STATE_FRAME, &[(SOUND_MODE, 0)]);
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
                after,
            ],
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
        .expect("confirm noise canceling");
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        handle.close().await.expect("close the virtual link");

        assert_eq!(
            recorder.bodies(SOUND_MODE_COMMAND),
            vec![NOISE_CANCELING_BODY.to_vec()]
        );
        assert_eq!(
            recorder.count(&request(SOUND_MODE_COMMAND, &NOISE_CANCELING_BODY)),
            1
        );
    }

    #[tokio::test(start_paused = true)]
    async fn replays_auto_power_off_writes_with_fixed_frames() {
        let disabled = patched(
            STATE_FRAME,
            &[(AUTO_POWER_OFF.start, 0), (AUTO_POWER_OFF.end - 1, 1)],
        );
        let enabled = patched(
            STATE_FRAME,
            &[(AUTO_POWER_OFF.start, 1), (AUTO_POWER_OFF.end - 1, 3)],
        );
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
                disabled.clone(),
                disabled,
                enabled,
            ],
            &[AUTO_POWER_OFF_COMMAND],
        );
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Disabled,
                ))
                .expect("queue disable"),
        )
        .await
        .expect("confirm disable");
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: false,
                duration: 1,
            }),
            "disabling keeps the previous duration index"
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetAutoPowerOff(
                    AutoPowerOffSetting::Enabled(3),
                ))
                .expect("queue enable"),
        )
        .await
        .expect("confirm enable");
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );
        handle.close().await.expect("close the virtual link");

        assert_eq!(
            recorder.bodies(AUTO_POWER_OFF_COMMAND),
            vec![
                DISABLE_AUTO_POWER_OFF_BODY.to_vec(),
                ENABLE_AUTO_POWER_OFF_BODY.to_vec()
            ]
        );
        assert_eq!(
            recorder.count(&request(
                AUTO_POWER_OFF_COMMAND,
                &DISABLE_AUTO_POWER_OFF_BODY
            )),
            1
        );
        assert_eq!(
            recorder.count(&request(
                AUTO_POWER_OFF_COMMAND,
                &ENABLE_AUTO_POWER_OFF_BODY
            )),
            1
        );
    }

    fn started(
        states: impl IntoIterator<Item = Bytes>,
        acks: &[[u8; 2]],
    ) -> (Recorder, SessionHandle) {
        let mut replay =
            GoldenReplay::new(states).with_identity(Bytes::from_static(IDENTITY_FRAME));
        for command in acks {
            replay = replay.with_ack(*command);
        }
        let recorder = Recorder::new();
        let handle = recorder.start(replay);
        (recorder, handle)
    }

    /// A fixed reply with both equalizer channel blocks set to the curve.
    fn both_channels(frame: &[u8], curve: EqualizerSetting) -> Bytes {
        let preset = patched(
            frame,
            &[
                (EQUALIZER_PRESET.start, curve.preset_id as u8),
                (EQUALIZER_PRESET.end - 1, (curve.preset_id >> 8) as u8),
            ],
        );
        let first = patched_range(&preset, EQUALIZER_CHANNEL_1, 0x78);
        patched_range(&first, EQUALIZER_CHANNEL_2, 0x78)
    }

    /// A fixed reply that changes only the first equalizer channel block.
    fn first_channel_only(frame: &[u8], curve: EqualizerSetting) -> Bytes {
        let preset = patched(
            frame,
            &[
                (EQUALIZER_PRESET.start, curve.preset_id as u8),
                (EQUALIZER_PRESET.end - 1, (curve.preset_id >> 8) as u8),
            ],
        );
        patched_range(&preset, EQUALIZER_CHANNEL_1, 0x78)
    }

    fn disconnected_tws(frame: &[u8]) -> Bytes {
        patched(frame, &[(TWS_CONNECTED, 0)])
    }

    fn preset_equalizer(curve: EqualizerSetting) -> SessionCommand {
        SessionCommand::ApplyQuickPreset(QuickPresetValues {
            equalizer: Some(curve),
            ..QuickPresetValues::default()
        })
    }

    fn snapshot(handle: &SessionHandle) -> DeviceState {
        let view = handle.subscribe();
        let view = view.borrow();
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a confirmed state");
        };
        state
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
