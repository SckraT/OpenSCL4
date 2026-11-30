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
    use openscl4_models::{Button, Gesture, HostDevice, ModelError, SoundMode};
    use openscl4_session::{
        AutoPowerOff, AutoPowerOffSetting, CommandError, CommandOutcome, CommandResult,
        ConnectionState, DeviceState, DispatchError, EqualizerSetting, IoStage, ModelDriver,
        PendingCommand, PresetFieldMismatch, QuickPresetValues, SessionCommand, SessionError,
        SessionHandle,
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
    /// The shared legacy flag builder, measured for the A3031 touch tone.
    const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];
    /// The shared legacy per-button builder.
    const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];
    /// The shared legacy reset-buttons builder.
    const BUTTON_RESET_COMMAND: [u8; 2] = [0x04, 0x82];
    const HOST_DEVICE: usize = 0;
    const TWS_CONNECTED: usize = 1;
    const EQUALIZER_PRESET: std::ops::Range<usize> = 6..8;
    const EQUALIZER_CHANNEL_1: std::ops::Range<usize> = 8..16;
    const EQUALIZER_CHANNEL_2: std::ops::Range<usize> = 16..24;
    /// Six button statuses of two bytes each: the enabled flag and the action.
    const BUTTONS: std::ops::Range<usize> = 24..36;
    const SOUND_MODE: usize = 36;
    const TOUCH_TONE: usize = 41;
    const AUTO_POWER_OFF: std::ops::Range<usize> = 42..44;
    /// The left double-press action byte (button 0 of the legacy order).
    const LEFT_DOUBLE_ACTION: usize = BUTTONS.start + 1;

    // Fixed outgoing bodies from the legacy builders.
    const TOUCH_TONE_OFF_BODY: [u8; 1] = [0x00];
    const TOUCH_TONE_ON_BODY: [u8; 1] = [0x01];
    const LEFT_DOUBLE_ACTION_2_BODY: [u8; 3] = [0x00, 0x00, 0x12];
    const LEFT_DOUBLE_ACTION_1_BODY: [u8; 3] = [0x00, 0x00, 0x11];
    const LEFT_DOUBLE_ACTION_2_CONNECTED_BODY: [u8; 3] = [0x00, 0x00, 0x22];

    // The same frames as byte literals: the legacy builder output with the
    // protocol prefix, length and checksum. They are not produced by the codec
    // under test and are asserted byte for byte against the recorded transport.
    const TOUCH_TONE_OFF_FRAME: &[u8] = b"\x08\xee\0\0\0\x01\x83\x0b\0\0\x85";
    const TOUCH_TONE_ON_FRAME: &[u8] = b"\x08\xee\0\0\0\x01\x83\x0b\0\x01\x86";
    const LEFT_DOUBLE_ACTION_2_FRAME: &[u8] = b"\x08\xee\0\0\0\x04\x81\x0d\0\0\0\x12\x9a";
    const LEFT_DOUBLE_ACTION_1_FRAME: &[u8] = b"\x08\xee\0\0\0\x04\x81\x0d\0\0\0\x11\x99";
    const BUTTON_RESET_FRAME: &[u8] = b"\x08\xee\0\0\0\x04\x82\x0a\0\x86";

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
        assert_eq!(
            state.host_device,
            Some(HostDevice::Left),
            "the leading earbud is read-only information of the legacy TWS status"
        );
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
        assert_eq!(state.touch_tone, Some(true));
        assert_eq!(
            state.side_tone,
            Some(false),
            "the side-tone byte is read-only: the legacy A3031 driver registers no setting"
        );
        let buttons = state.buttons.expect("reported button block");
        assert_eq!(buttons.enabled(Button::Left, Gesture::Double), Some(true));
        assert_eq!(buttons.action(Button::Left, Gesture::Double, true), Some(1));
        assert_eq!(
            buttons.action(Button::Right, Gesture::Single, true),
            Some(6)
        );
        handle.close().await.expect("close the virtual link");

        assert_eq!(recorder.commands(), vec![IDENTITY_COMMAND, STATE_COMMAND]);
        assert_eq!(recorder.count(&request(IDENTITY_COMMAND, &[])), 1);
        assert_eq!(recorder.count(&request(STATE_COMMAND, &[])), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn replays_the_other_reported_host_device() {
        let right_host = patched(STATE_FRAME, &[(HOST_DEVICE, 1)]);
        let (recorder, handle) = started([right_host], &[]);
        let state = ready(&handle).await;
        assert_eq!(state.host_device, Some(HostDevice::Right));
        handle.close().await.expect("close the virtual link");
        assert_eq!(recorder.commands(), vec![IDENTITY_COMMAND, STATE_COMMAND]);
    }

    #[tokio::test(start_paused = true)]
    async fn replays_touch_tone_writes_with_fixed_frames() {
        let off = patched(STATE_FRAME, &[(TOUCH_TONE, 0)]);
        let on = patched(STATE_FRAME, &[(TOUCH_TONE, 1)]);
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
                off.clone(),
                off,
                on,
            ],
            &[],
        );
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetTouchTone(false))
                .expect("queue the touch-tone disable"),
        )
        .await
        .expect("confirm the touch-tone disable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.touch_tone, Some(false));

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetTouchTone(true))
                .expect("queue the touch-tone enable"),
        )
        .await
        .expect("confirm the touch-tone enable") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(state.touch_tone, Some(true));
        handle.close().await.expect("close the virtual link");

        assert_eq!(
            recorder.frames(),
            vec![
                request(IDENTITY_COMMAND, &[]).to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                TOUCH_TONE_OFF_FRAME.to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                TOUCH_TONE_ON_FRAME.to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
            ],
            "the writes are the fixed legacy flag frames and the confirmation is a fresh state read"
        );
        assert_eq!(
            recorder.bodies(TOUCH_TONE_COMMAND),
            vec![TOUCH_TONE_OFF_BODY.to_vec(), TOUCH_TONE_ON_BODY.to_vec()]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_confirm_a_touch_tone_write_from_an_unknown_state_byte() {
        let unknown = patched(STATE_FRAME, &[(TOUCH_TONE, 2)]);
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
                unknown,
            ],
            &[],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetTouchTone(false))
                .expect("queue the touch-tone disable"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::TouchToneMismatch {
                requested: false,
                observed: None,
            }),
            "an unrecognized read-back byte is not a confirmed flag"
        );
        handle.close().await.expect("close the virtual link");
        assert_eq!(
            recorder.bodies(TOUCH_TONE_COMMAND),
            vec![TOUCH_TONE_OFF_BODY.to_vec()],
            "the fixed legacy flag frame was sent once"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn replays_button_action_writes_with_fixed_frames() {
        let after_action_2 = patched(STATE_FRAME, &[(LEFT_DOUBLE_ACTION, 0x12)]);
        let after_action_1 = patched(STATE_FRAME, &[(LEFT_DOUBLE_ACTION, 0x11)]);
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
                after_action_2.clone(),
                after_action_2,
                after_action_1,
            ],
            &[BUTTON_CONFIGURATION_COMMAND],
        );
        ready(&handle).await;

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: 2,
                })
                .expect("queue the left double-press action"),
        )
        .await
        .expect("confirm the left double-press action") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.buttons.expect("reported button block").action(
                Button::Left,
                Gesture::Double,
                true
            ),
            Some(2)
        );

        let CommandOutcome::Applied(state) = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: 1,
                })
                .expect("queue the action restore"),
        )
        .await
        .expect("confirm the action restore") else {
            panic!("expected an applied outcome");
        };
        assert_eq!(
            state.buttons.expect("reported button block").action(
                Button::Left,
                Gesture::Double,
                true
            ),
            Some(1)
        );
        handle.close().await.expect("close the virtual link");

        assert_eq!(
            recorder.frames(),
            vec![
                request(IDENTITY_COMMAND, &[]).to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                LEFT_DOUBLE_ACTION_2_FRAME.to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                LEFT_DOUBLE_ACTION_1_FRAME.to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
            ]
        );
        assert_eq!(
            recorder.bodies(BUTTON_CONFIGURATION_COMMAND),
            vec![
                LEFT_DOUBLE_ACTION_2_BODY.to_vec(),
                LEFT_DOUBLE_ACTION_1_BODY.to_vec()
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_confirm_a_button_write_from_the_other_tws_half() {
        // The reported action byte carries 1 for the connected half and 2 for
        // the disconnected one. The write targets the connected half, and the
        // following state reports TWS disconnected with the old byte, so only
        // the other half contains the requested action.
        let initial = patched(STATE_FRAME, &[(LEFT_DOUBLE_ACTION, 0x21)]);
        let ignored_write = patched(
            STATE_FRAME,
            &[(TWS_CONNECTED, 0), (LEFT_DOUBLE_ACTION, 0x21)],
        );
        let (recorder, handle) = started(
            [
                initial.clone(),
                initial,
                ignored_write.clone(),
                ignored_write,
            ],
            &[BUTTON_CONFIGURATION_COMMAND],
        );
        ready(&handle).await;

        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: 2,
                })
                .expect("queue the connected-half action"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::ButtonMismatch {
                button: Button::Left,
                gesture: Gesture::Double,
                requested: 2,
                observed: Some(1),
            }),
            "the written connected half kept action 1; the other half must not confirm it"
        );
        handle.close().await.expect("close the virtual link");
        assert_eq!(
            recorder.bodies(BUTTON_CONFIGURATION_COMMAND),
            vec![LEFT_DOUBLE_ACTION_2_CONNECTED_BODY.to_vec()]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_unknown_button_and_touch_tone_bytes_before_a_frame() {
        // An unrecognized enabled flag is unknown state, not a disabled button.
        let unknown_enabled = patched(STATE_FRAME, &[(BUTTONS.start, 2)]);
        let (recorder, handle) = started([unknown_enabled], &[BUTTON_CONFIGURATION_COMMAND]);
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::SetButtonAction {
                    button: Button::Left,
                    gesture: Gesture::Double,
                    action: 2,
                })
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidButtonWrite))
        );
        handle.close().await.expect("close the virtual link");
        assert!(recorder.bodies(BUTTON_CONFIGURATION_COMMAND).is_empty());

        // An unrecognized touch-tone byte is unknown and cannot confirm a write.
        let unknown_touch_tone = patched(STATE_FRAME, &[(TOUCH_TONE, 2)]);
        let (recorder, handle) = started([unknown_touch_tone], &[]);
        let state = ready(&handle).await;
        assert_eq!(state.touch_tone, None);
        let result = wait(
            handle
                .dispatch(SessionCommand::SetTouchTone(false))
                .expect("queue the typed rejection"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Model(ModelError::InvalidTouchToneWrite))
        );
        handle.close().await.expect("close the virtual link");
        assert!(recorder.bodies(TOUCH_TONE_COMMAND).is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn accepts_reset_buttons_only_with_the_device_acknowledgement() {
        // A matching acknowledgement accepts the action after a fresh state read.
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
            ],
            &[BUTTON_RESET_COMMAND],
        );
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await;
        let Ok(CommandOutcome::Accepted(state)) = result else {
            panic!("the acknowledgement must accept the reset, got {result:?}");
        };
        assert_eq!(state.model, ModelDriver::A3031);
        handle.close().await.expect("close the virtual link");
        assert_eq!(
            recorder.frames(),
            vec![
                request(IDENTITY_COMMAND, &[]).to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
                BUTTON_RESET_FRAME.to_vec(),
                request(STATE_COMMAND, &[]).to_vec(),
            ]
        );
        assert_eq!(
            recorder.bodies(BUTTON_RESET_COMMAND),
            vec![Vec::<u8>::new()],
            "the reset body is empty"
        );

        // A missed acknowledgement is a typed Unconfirmed outcome even though
        // the fallback state read still answers.
        let (recorder, handle) = started(
            [
                Bytes::from_static(STATE_FRAME),
                Bytes::from_static(STATE_FRAME),
            ],
            &[],
        );
        ready(&handle).await;
        let result = wait(
            handle
                .dispatch(SessionCommand::ResetButtons)
                .expect("queue the reset"),
        )
        .await;
        assert_eq!(
            result,
            Err(CommandError::Unconfirmed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "a state read after a missed acknowledgement must not accept the action"
        );
        handle.close().await.expect("close the virtual link");
        assert_eq!(
            recorder.bodies(BUTTON_RESET_COMMAND),
            vec![Vec::<u8>::new()]
        );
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
        .expect("confirm the curve on both channels") else {
            panic!("expected an applied outcome");
        };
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
        .expect("confirm noise canceling") else {
            panic!("expected an applied outcome");
        };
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
        .expect("confirm disable") else {
            panic!("expected an applied outcome");
        };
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
        .expect("confirm enable") else {
            panic!("expected an applied outcome");
        };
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
