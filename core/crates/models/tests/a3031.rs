#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3031_AUTO_POWER_OFF, A3031_BUTTONS, A3031_EQUALIZER_CHANNEL_1, A3031_EQUALIZER_CHANNEL_2,
        A3031_EQUALIZER_PRESET, A3031_HOST_DEVICE, A3031_SIDE_TONE, A3031_SOUND_MODE_FIELDS,
        A3031_TOUCH_TONE, A3031_TWS_CONNECTED, AutoPowerOff, AutoPowerOffSetting,
        BUTTON_CONFIGURATION_COMMAND, BUTTON_RESET_COMMAND, Button, EqualizerSetting, Gesture,
        HostDevice, ModelDriver, ModelError, SoundMode, TOUCH_TONE_COMMAND,
        decode_identity_firmware, registry,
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

        let firmware = decode_identity_firmware(identity).expect("dual identity firmware");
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
            Err(ModelError::UnknownModel)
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
        assert!(state.equalizer_matches([Some(REFERENCE_CURVE), Some(REFERENCE_CURVE)]));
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
            assert!(!state.equalizer_matches([Some(REFERENCE_CURVE), Some(REFERENCE_CURVE)]));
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

        // A disabled button stays readable, and an action outside the legacy
        // table stays unknown rather than a confirmed default value.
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

        let mut unknown_action = body(STATE_FRAME).to_vec();
        unknown_action[A3031_BUTTONS.start + 2 * 4 + 1] = 0x09;
        let state = ModelDriver::A3031
            .decode_confirmed_state(&unknown_action)
            .expect("the rest of the state stays readable");
        assert_eq!(
            state.buttons.expect("reported button block").action(
                Button::Left,
                Gesture::Single,
                true
            ),
            None,
            "an action outside the legacy table is not a known value"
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
    fn rejects_button_writes_because_the_legacy_driver_registers_no_setting() {
        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        assert!(
            !ModelDriver::A3031.capabilities().button_configuration_write,
            "the legacy A3031 driver parses the button block read-only"
        );
        for (button, gesture, action) in [
            (Button::Left, Gesture::Single, 1),
            (Button::Left, Gesture::Double, 2),
            (Button::Right, Gesture::Long, 3),
        ] {
            assert_eq!(
                state.button_write(button, gesture, action),
                Err(ModelError::InvalidButtonWrite),
                "no button action is writable without a registered legacy setting"
            );
        }
        assert_eq!(state.button_reset(), Err(ModelError::InvalidButtonReset));

        // The block stays readable even when an entry is not a known value.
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
            None,
            "an unrecognized enabled flag stays unknown"
        );
    }

    #[test]
    fn declares_only_the_registered_touch_tone_operation() {
        let capabilities = ModelDriver::A3031.capabilities();
        assert!(capabilities.touch_tone_write);
        assert!(
            !capabilities.button_configuration_write,
            "the legacy A3031 driver registers no button setting"
        );
        assert!(!capabilities.button_reset);
        assert!(!ModelDriver::A3062.capabilities().button_reset);
        assert!(!ModelDriver::A3062.capabilities().button_configuration_write);
        assert!(!ModelDriver::A3062.capabilities().touch_tone_write);

        let state = ModelDriver::A3031
            .decode_confirmed_state(body(STATE_FRAME))
            .expect("confirmed state");
        assert_eq!(state.button_reset(), Err(ModelError::InvalidButtonReset));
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
