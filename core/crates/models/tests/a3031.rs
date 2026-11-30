#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3031_AUTO_POWER_OFF, A3031_BUTTONS, A3031_EQUALIZER_CHANNEL_1, A3031_EQUALIZER_CHANNEL_2,
        A3031_EQUALIZER_PRESET, A3031_HOST_DEVICE, A3031_SIDE_TONE, A3031_SOUND_MODE_FIELDS,
        A3031_TOUCH_TONE, A3031_TWS_CONNECTED, AutoPowerOff, AutoPowerOffSetting,
        BUTTON_CONFIGURATION_COMMAND, BUTTON_RESET_COMMAND, Button, EqualizerSetting, Gesture,
        HostDevice, ModelDriver, ModelError, SoundMode, TOUCH_TONE_COMMAND, identity_firmware,
        registry,
    };

    /// Inbound frames built from the legacy A3031 layouts. The state carries no
    /// serial by design; the separate `01 05` identity frame carries the
    /// synthetic `A3031TEST0000000` serial and the dual firmware versions.
    const STATE_FRAME: &[u8] = include_bytes!("../../../data/a3031-state.bin");
    const IDENTITY_FRAME: &[u8] = include_bytes!("../../../data/a3031-identity.bin");
    const REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0],
    };

    #[test]
    fn identifies_the_model_from_the_separate_identity_response() {
        let identity = identity_body(IDENTITY_FRAME);
        assert_eq!(identity.len(), 26);
        assert_eq!(ModelDriver::identify(identity), Ok(ModelDriver::A3031));
        assert_eq!(registry::by_code("A3031"), Some(ModelDriver::A3031));

        let firmware = identity_firmware(identity).expect("dual identity firmware");
        assert_eq!(
            firmware.left.map(|version| version.to_string()).as_deref(),
            Some("01.10")
        );
        assert_eq!(
            firmware.right.map(|version| version.to_string()).as_deref(),
            Some("01.20")
        );
    }

    #[test]
    fn state_only_discovery_cannot_select_the_model() {
        // The state has no serial: only the separate identity response can
        // select A3031.
        assert_eq!(
            registry::identify_state(body(STATE_FRAME)),
            Err(ModelError::IncompleteState)
        );
    }

    #[test]
    fn keeps_the_public_code_in_the_confirmed_state() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        assert_eq!(state.model, ModelDriver::A3031);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(80));
        assert_eq!(state.battery.device, None);
        assert_eq!(state.battery.case, None);
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(state.equalizer, Some(REFERENCE_CURVE));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );
        assert_eq!(state.wearing_detection, None);
        assert_eq!(state.firmware_device, None);
        assert_eq!(state.firmware_left, None);
        assert_eq!(state.firmware_right, None);
    }

    #[test]
    fn admits_only_the_measured_state_length() {
        let original = body(STATE_FRAME).to_vec();
        for length in [43, 45, 61] {
            let mut body = original.clone();
            body.resize(length, 0);
            assert!(
                ModelDriver::A3031.decode_confirmed_state(&body).is_none(),
                "{length}-byte body was admitted"
            );
        }
        assert_eq!(
            ModelDriver::A3031.decode_state(&[0; 43]),
            Err(ModelError::IncompleteState)
        );
    }

    #[test]
    fn rejects_an_unrecognized_tws_status() {
        let mut body = body(STATE_FRAME).to_vec();
        body[0] = 2;
        assert_eq!(
            ModelDriver::A3031.decode_state(&body),
            Err(ModelError::InvalidTwsStatus)
        );
        assert!(ModelDriver::A3031.decode_confirmed_state(&body).is_none());
    }

    #[test]
    fn equalizer_is_available_only_while_tws_is_connected() {
        let mut disconnected = body(STATE_FRAME).to_vec();
        disconnected[A3031_TWS_CONNECTED] = 0;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&disconnected)
            .expect("the rest of the state stays readable");
        assert_eq!(state.tws_connected, Some(false));
        assert_eq!(state.equalizer, None);
        assert_eq!(
            ModelDriver::A3031.equalizer_write_body(REFERENCE_CURVE, &disconnected),
            Err(ModelError::InvalidEqualizerWrite),
            "the legacy setting is unavailable while TWS is disconnected"
        );
        assert!(ModelDriver::A3031.capabilities().equalizer_write);
    }

    #[test]
    fn writes_the_two_channel_curve() {
        let state = body(STATE_FRAME);
        assert_eq!(
            ModelDriver::A3031.equalizer_write_body(REFERENCE_CURVE, state),
            Ok(vec![
                0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x3c, 0xb4, 0x8f, 0xa0,
                0x8e, 0xb4, 0x74, 0x88,
            ])
        );
        let signature = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        assert_eq!(
            ModelDriver::A3031.equalizer_write_body(signature, state),
            Ok(vec![
                0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
                0x78, 0x78, 0x78, 0x78,
            ])
        );
        let mut out_of_range = signature;
        out_of_range.volume_adjustments[8] = 1;
        assert_eq!(
            ModelDriver::A3031.equalizer_write_body(out_of_range, state),
            Err(ModelError::InvalidEqualizerWrite)
        );
        assert_eq!(ModelDriver::A3031.equalizer_bands(), 8);
        assert_eq!(ModelDriver::A3031.equalizer_command(), [0x02, 0x81]);
    }

    #[test]
    fn writes_the_shared_four_byte_sound_modes() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        assert_eq!(
            state.sound_modes_write(SoundMode::NoiseCanceling),
            Ok([0x00, 0x00, 0x01, 0x00])
        );
        assert_eq!(
            state.sound_modes_write(SoundMode::Transparency),
            Ok([0x01, 0x00, 0x01, 0x00])
        );
        assert_eq!(
            state.sound_modes_write(SoundMode::Normal),
            Ok([0x02, 0x00, 0x01, 0x00])
        );
        assert_eq!(
            state.sound_modes_write(SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );
    }

    #[test]
    fn writes_auto_power_off_from_the_measured_state_fields() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        let write = state
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("supported disable");
        assert_eq!(write.body(), [0, 1]);
        assert_eq!(
            write.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 1,
            }
        );

        let write = state
            .auto_power_off_write(AutoPowerOffSetting::Enabled(3))
            .expect("last supported duration");
        assert_eq!(write.body(), [1, 3]);

        for index in [4, u8::MAX] {
            assert_eq!(
                state.auto_power_off_write(AutoPowerOffSetting::Enabled(index)),
                Err(ModelError::InvalidAutoPowerOffWrite)
            );
        }
        assert!(!ModelDriver::A3031.capabilities().wearing_detection_write);
        assert!(!ModelDriver::A3031.capabilities().gaming_mode_write);
        assert!(
            !ModelDriver::A3031
                .capabilities()
                .positioned_sound_mode_write
        );
    }

    #[test]
    fn keeps_both_equalizer_channels_of_the_stereo_state() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        assert_eq!(state.equalizer_left, Some(REFERENCE_CURVE));
        assert_eq!(state.equalizer_right, Some(REFERENCE_CURVE));
        assert_eq!(state.equalizer, Some(REFERENCE_CURVE));
        assert!(state.equalizer_write_available());
        assert!(state.equalizer_matches(REFERENCE_CURVE));
    }

    #[test]
    fn refuses_a_stereo_write_until_both_channels_are_reported() {
        for (missing, expected_left, expected_right) in [
            (A3031_EQUALIZER_CHANNEL_2.start, Some(REFERENCE_CURVE), None),
            (A3031_EQUALIZER_CHANNEL_1.start, None, Some(REFERENCE_CURVE)),
        ] {
            let mut bytes = body(STATE_FRAME).to_vec();
            // The first byte of an absent channel block is the legacy marker.
            bytes[missing] = u8::MAX;
            let state = ModelDriver::A3031
                .decode_confirmed_state(&bytes)
                .expect("the rest of the state stays readable");
            assert_eq!(state.equalizer_left, expected_left);
            assert_eq!(state.equalizer_right, expected_right);
            assert_eq!(state.equalizer, expected_left.or(expected_right));
            assert!(
                !state.equalizer_write_available(),
                "a stereo write needs both reported channels"
            );
            assert!(!state.equalizer_matches(REFERENCE_CURVE));
            assert_eq!(
                ModelDriver::A3031.equalizer_write_body(REFERENCE_CURVE, &bytes),
                Err(ModelError::InvalidEqualizerWrite)
            );
        }
    }

    #[test]
    fn rejects_an_auto_power_off_index_outside_the_duration_table() {
        // The legacy half-hour table of this model has four entries; a larger
        // index is not a confirmed setting and must not be repeated in a write.
        for duration in [4, 9, u8::MAX] {
            let mut bytes = body(STATE_FRAME).to_vec();
            bytes[A3031_AUTO_POWER_OFF.end - 1] = duration;
            let state = ModelDriver::A3031
                .decode_confirmed_state(&bytes)
                .expect("the rest of the state stays readable");
            assert_eq!(
                state.auto_power_off, None,
                "duration index {duration} was reported as confirmed"
            );
            assert_eq!(
                state.auto_power_off_write(AutoPowerOffSetting::Disabled),
                Err(ModelError::InvalidAutoPowerOffWrite),
                "an unconfirmed index must not be sent in a disable write"
            );
        }

        // An unrecognized flag is not a confirmed disabled value either.
        let mut bytes = body(STATE_FRAME).to_vec();
        bytes[A3031_AUTO_POWER_OFF.start] = 2;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&bytes)
            .expect("the rest of the state stays readable");
        assert_eq!(state.auto_power_off, None);
    }

    #[test]
    fn reads_the_host_device_buttons_touch_tone_and_side_tone() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        assert_eq!(state.host_device, Some(HostDevice::Left));
        assert_eq!(state.touch_tone, Some(true));
        assert_eq!(state.side_tone, Some(false));

        let buttons = state.buttons.expect("reported button block");
        assert_eq!(buttons.enabled(Button::Left, Gesture::Double), Some(true));
        assert_eq!(
            buttons.action(Button::Left, Gesture::Double, true),
            Some(1),
            "both halves of the measured action byte carry the legacy action id 1"
        );
        assert_eq!(
            buttons.action(Button::Left, Gesture::Double, false),
            Some(1)
        );
        assert_eq!(
            buttons.action(Button::Right, Gesture::Single, true),
            Some(6)
        );

        // The same layout with the other reported host device and flags.
        let mut other = body(STATE_FRAME).to_vec();
        other[A3031_HOST_DEVICE] = 1;
        other[A3031_TOUCH_TONE] = 0;
        other[A3031_SIDE_TONE] = 1;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&other)
            .expect("confirmed state");
        assert_eq!(state.host_device, Some(HostDevice::Right));
        assert_eq!(state.touch_tone, Some(false));
        assert_eq!(state.side_tone, Some(true));
        assert_eq!(HostDevice::Left.code(), "Left");
    }

    #[test]
    fn writes_the_touch_tone_flag() {
        let mut disabled = body(STATE_FRAME).to_vec();
        disabled[A3031_TOUCH_TONE] = 0;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&disabled)
            .expect("confirmed state");
        assert_eq!(state.touch_tone_write(true), Ok([1]));
        assert_eq!(state.touch_tone_write(false), Ok([0]));

        // An unrecognized flag byte is not a confirmed value and the write is
        // refused before the frame.
        let mut unknown = body(STATE_FRAME).to_vec();
        unknown[A3031_TOUCH_TONE] = 2;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&unknown)
            .expect("the rest of the state stays readable");
        assert_eq!(state.touch_tone, None);
        assert_eq!(
            state.touch_tone_write(false),
            Err(ModelError::InvalidTouchToneWrite)
        );
        assert_eq!(
            ModelDriver::A3031.decode_state(&unknown).map(|_| ()),
            Ok(()),
            "an unknown flag byte keeps the state readable"
        );
    }

    #[test]
    fn writes_one_tws_half_of_a_button_action_and_keeps_the_other() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        let write = state
            .button_write(Button::Left, Gesture::Double, 2)
            .expect("supported connected-half write");
        assert_eq!(
            write.body(),
            [0x00, 0x00, 0x12],
            "the connected half changes and keeps the disconnected half"
        );
        let expected = write.expected();
        assert_eq!(expected.action(), 2);

        let mut after = body(STATE_FRAME).to_vec();
        after[A3031_BUTTONS.start + 1] = 0x12;
        let read_back = ModelDriver::A3031
            .decode_confirmed_state(&after)
            .expect("confirmed read-back");
        assert_eq!(read_back.button_action(expected), Some(2));

        // With TWS disconnected the other half is the one the write changes.
        let mut disconnected = body(STATE_FRAME).to_vec();
        disconnected[A3031_TWS_CONNECTED] = 0;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&disconnected)
            .expect("confirmed disconnected state");
        let write = state
            .button_write(Button::Left, Gesture::Double, 2)
            .expect("supported disconnected-half write");
        assert_eq!(write.body(), [0x00, 0x00, 0x21]);
        let expected = write.expected();

        // A read-back that reports the other TWS state still compares the half
        // that was written, not the half the new TWS state would select.
        let mut switched = body(STATE_FRAME).to_vec();
        switched[A3031_BUTTONS.start + 1] = 0x21;
        let read_back = ModelDriver::A3031
            .decode_confirmed_state(&switched)
            .expect("confirmed read-back");
        assert_eq!(read_back.button_action(expected), Some(2));

        // A read-back whose other half already carries the requested action must
        // not confirm an ignored write to the written half. Choosing the half
        // from the new TWS state would return the requested 2 here.
        let mut initial = body(STATE_FRAME).to_vec();
        initial[A3031_BUTTONS.start + 1] = 0x21;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&initial)
            .expect("confirmed state");
        let write = state
            .button_write(Button::Left, Gesture::Double, 2)
            .expect("supported connected-half write");
        assert_eq!(write.body(), [0x00, 0x00, 0x22]);
        let expected = write.expected();

        let mut ignored = body(STATE_FRAME).to_vec();
        ignored[A3031_TWS_CONNECTED] = 0;
        ignored[A3031_BUTTONS.start + 1] = 0x21;
        let read_back = ModelDriver::A3031
            .decode_confirmed_state(&ignored)
            .expect("confirmed read-back");
        let buttons = read_back.buttons.expect("reported button block");
        assert_eq!(
            buttons.action(Button::Left, Gesture::Double, false),
            Some(2),
            "the disconnected half already carries the requested action"
        );
        assert_eq!(
            read_back.button_action(expected),
            Some(1),
            "the ignored written half kept action 1"
        );
    }

    #[test]
    fn writes_a_single_press_action() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        let write = state
            .button_write(Button::Right, Gesture::Single, 3)
            .expect("supported single-press write");
        assert_eq!(write.body(), [0x01, 0x02, 0x03]);
        let expected = write.expected();

        let mut after = body(STATE_FRAME).to_vec();
        after[A3031_BUTTONS.start + 2 * 5 + 1] = 0x03;
        let read_back = ModelDriver::A3031
            .decode_confirmed_state(&after)
            .expect("confirmed read-back");
        assert_eq!(read_back.button_action(expected), Some(3));
    }

    #[test]
    fn refuses_unknown_or_disabled_button_state_before_a_write() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        for action in [7, 9, 0x0F] {
            assert_eq!(
                state.button_write(Button::Left, Gesture::Double, action),
                Err(ModelError::InvalidButtonWrite),
                "action {action} is outside the legacy A3031 table"
            );
        }

        let mut disabled = body(STATE_FRAME).to_vec();
        disabled[A3031_BUTTONS.start] = 0;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&disabled)
            .expect("the rest of the state stays readable");
        assert_eq!(
            state
                .buttons
                .expect("reported button block")
                .enabled(Button::Left, Gesture::Double),
            Some(false)
        );
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, 2),
            Err(ModelError::InvalidButtonWrite),
            "setting an action on a disabled button needs a second enable frame"
        );

        let mut unknown_action = body(STATE_FRAME).to_vec();
        unknown_action[A3031_BUTTONS.start + 1] = 0x0F;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&unknown_action)
            .expect("the rest of the state stays readable");
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, 2),
            Err(ModelError::InvalidButtonWrite)
        );

        let mut unknown_single = body(STATE_FRAME).to_vec();
        unknown_single[A3031_BUTTONS.start + 2 * 4 + 1] = 0x09;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&unknown_single)
            .expect("the rest of the state stays readable");
        assert_eq!(
            state.button_write(Button::Left, Gesture::Single, 2),
            Err(ModelError::InvalidButtonWrite)
        );

        // An unrecognized enabled flag is unknown, not a disabled button.
        let mut unknown_enabled = body(STATE_FRAME).to_vec();
        unknown_enabled[A3031_BUTTONS.start] = 2;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&unknown_enabled)
            .expect("the rest of the state stays readable");
        assert_eq!(
            state
                .buttons
                .expect("reported button block")
                .enabled(Button::Left, Gesture::Double),
            None
        );
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, 2),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn declares_the_registered_touch_tone_and_button_operations() {
        let capabilities = ModelDriver::A3031.capabilities();
        assert!(capabilities.touch_tone_write);
        assert!(capabilities.button_configuration_write);
        assert!(capabilities.button_reset);
        assert!(ModelDriver::A3031.button_action_supported(3));
        assert!(!ModelDriver::A3031.button_action_supported(9));
        assert!(!ModelDriver::A3062.capabilities().button_reset);
        assert!(!ModelDriver::A3062.capabilities().button_configuration_write);
        assert!(!ModelDriver::A3062.capabilities().touch_tone_write);

        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        assert_eq!(state.button_reset(), Ok(()));
        assert_eq!(
            ModelDriver::A3031
                .decode_confirmed_state(body(STATE_FRAME))
                .expect("confirmed state")
                .touch_tone_write(true),
            Ok([1])
        );
    }

    #[test]
    fn layout_offsets_match_the_legacy_state_packet() {
        assert_eq!(A3031_HOST_DEVICE, 0);
        assert_eq!(A3031_TWS_CONNECTED, 1);
        assert_eq!(A3031_SOUND_MODE_FIELDS, 36..40);
        assert_eq!(A3031_SIDE_TONE, 40);
        assert_eq!(A3031_TOUCH_TONE, 41);
        assert_eq!(A3031_EQUALIZER_PRESET, 6..8);
        assert_eq!(A3031_EQUALIZER_CHANNEL_1, 8..16);
        assert_eq!(A3031_EQUALIZER_CHANNEL_2, 16..24);
        assert_eq!(A3031_BUTTONS, 24..36);
        assert_eq!(A3031_AUTO_POWER_OFF, 42..44);
        assert_eq!(TOUCH_TONE_COMMAND, [0x01, 0x83]);
        assert_eq!(BUTTON_CONFIGURATION_COMMAND, [0x04, 0x81]);
        assert_eq!(BUTTON_RESET_COMMAND, [0x04, 0x82]);
        let body = body(STATE_FRAME);
        assert_eq!(body[36], 0x02);
        assert_eq!(body[40], 0x00);
        assert_eq!(body[41], 0x01);
        assert_eq!(body[42..44], [0x01, 0x01]);
    }

    fn body(frame: &[u8]) -> &[u8] {
        assert_eq!(frame[5..7], [0x01, 0x01]);
        &frame[9..frame.len() - 1]
    }

    fn identity_body(frame: &[u8]) -> &[u8] {
        assert_eq!(frame[5..7], [0x01, 0x05]);
        &frame[9..frame.len() - 1]
    }
}
