#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        AmbientNoiseCancelingMode, AutoPowerOff, AutoPowerOffSetting, Button, EqualizerSetting,
        Gesture, ModelDriver, ModelError, SoundMode, StereoEqualizer, TransparencyMode,
        decode_identity_firmware, registry,
    };

    /// The A3931 faker state body from `core/data/a3931-a3935-state-reference.json`.
    /// The inherited device-faker config carries a synthetic MAC and no serial in
    /// its `01 01` state, so the published frame only recomputes the checksum.
    const A3931_BODY: &[u8] = &[
        0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    /// The faker `01 05` identity body with the synthetic A3931 serial.
    const A3931_IDENTITY: &[u8] = &[
        0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x33, 0x39, 0x33, 0x31, 0x54,
        0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    ];
    /// The same identity body with the synthetic A3935 serial.
    const A3935_IDENTITY: &[u8] = &[
        0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x33, 0x39, 0x33, 0x35, 0x54,
        0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    ];
    const REFERENCE_CURVE: [i16; 10] = [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0];

    #[test]
    fn identifies_both_public_codes_from_the_separate_identity_response() {
        assert_eq!(A3931_IDENTITY.len(), 26);
        assert_eq!(
            ModelDriver::identify(A3931_IDENTITY),
            Ok(ModelDriver::A3931)
        );
        assert_eq!(
            ModelDriver::identify(A3935_IDENTITY),
            Ok(ModelDriver::A3935)
        );
        assert_eq!(registry::by_code("A3931"), Some(ModelDriver::A3931));
        assert_eq!(registry::by_code("A3935"), Some(ModelDriver::A3935));
    }

    #[test]
    fn rejects_an_identity_naming_no_registered_driver() {
        let mut unknown = A3931_IDENTITY.to_vec();
        unknown[10..26].copy_from_slice(b"9999UNKNOWN00000");
        assert_eq!(
            ModelDriver::identify(&unknown),
            Err(ModelError::UnknownModel)
        );
        assert_eq!(
            ModelDriver::identify(&A3931_IDENTITY[..25]),
            Err(ModelError::InvalidIdentity)
        );
    }

    #[test]
    fn identifies_the_pair_only_from_the_identity_response() {
        // The state layout carries no serial, so state-only discovery must not
        // select a driver for the pair.
        assert_eq!(
            registry::identify_state(A3931_BODY),
            Err(ModelError::UnknownModel)
        );
        for model in [ModelDriver::A3931, ModelDriver::A3935] {
            let state = model
                .decode_confirmed_state(A3931_BODY)
                .expect("confirmed state");
            assert_eq!(state.model, model);
        }
    }

    #[test]
    fn keeps_the_pair_capabilities_together() {
        let expected = ModelDriver::A3931.capabilities();
        assert_eq!(ModelDriver::A3935.capabilities(), expected);
        assert!(expected.ambient_sound_mode_write);
        assert!(expected.equalizer_write);
        assert!(expected.auto_power_off_write);
        assert!(expected.button_configuration_write);
        assert!(expected.button_reset);
        assert!(expected.touch_tone_write);
        assert!(!expected.wearing_detection_write);
        assert!(!expected.ambient_sound_mode_cycle_write);
        assert!(!expected.gaming_mode_write);
        assert!(!expected.positioned_sound_mode_write);
        assert_eq!(
            ModelDriver::A3931.auto_power_off_duration_count(),
            ModelDriver::A3935.auto_power_off_duration_count()
        );
        assert_eq!(ModelDriver::A3931.auto_power_off_duration_count(), 4);
    }

    #[test]
    fn keeps_the_reference_state_for_both_codes() {
        for model in [ModelDriver::A3931, ModelDriver::A3935] {
            let state = model
                .decode_confirmed_state(A3931_BODY)
                .expect("confirmed state");
            assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(state.battery.left, Some(0));
            assert_eq!(state.battery.right, Some(0));
            assert_eq!(state.battery.device, None);
            assert_eq!(state.battery.case, None);
            assert_eq!(state.firmware_device, None);
            assert_eq!(state.firmware_left, None);
            assert_eq!(state.gaming_mode, None);
            assert_eq!(
                state.equalizer,
                Some(EqualizerSetting {
                    preset_id: 0,
                    volume_adjustments: [0; 10],
                })
            );
            assert_eq!(state.equalizer_left, state.equalizer);
            assert_eq!(state.equalizer_right, state.equalizer);
            assert_eq!(state.tws_connected, Some(true));
            assert!(state.equalizer_write_available());
            assert_eq!(
                ModelDriver::A3931.equalizer_expected_state(EqualizerSetting {
                    preset_id: 0,
                    volume_adjustments: [0; 10],
                }),
                StereoEqualizer {
                    left: state.equalizer,
                    right: state.equalizer,
                }
            );
            assert_eq!(
                state.auto_power_off,
                Some(AutoPowerOff {
                    enabled: false,
                    duration: 0,
                })
            );
        }
    }

    #[test]
    fn admits_only_the_measured_state_length() {
        for length in [43, 45, 60] {
            let mut body = A3931_BODY.to_vec();
            body.resize(length, 0);
            assert!(
                ModelDriver::A3931.decode_confirmed_state(&body).is_none(),
                "accepted a {length}-byte body"
            );
        }
        assert_eq!(
            ModelDriver::A3931.decode_state(&[0; 43]),
            Err(ModelError::IncompleteState)
        );
    }

    #[test]
    fn writes_the_reference_sound_mode_bodies() {
        let state = ModelDriver::A3931
            .decode_confirmed_state(A3931_BODY)
            .expect("confirmed state");
        assert_eq!(
            state.sound_modes_write(SoundMode::NoiseCanceling),
            Ok([0x00, 0x00, 0x01, 0x00])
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

    /// The A3027 reference state used to prove that the shared four-byte block
    /// alone does not register transparency sub-modes.
    const A3027_FRAME: &[u8] = include_bytes!("../../../data/a3027-state.bin");
    /// The reference sound-mode block: noise canceling, Transport, Vocal, 0.
    const REFERENCE_SOUND_MODES: [u8; 4] = [0x00, 0x00, 0x01, 0x00];

    #[test]
    fn registers_the_legacy_sub_mode_tables() {
        for model in [ModelDriver::A3931, ModelDriver::A3935] {
            assert_eq!(
                model.ambient_noise_canceling_modes(),
                &[
                    AmbientNoiseCancelingMode::Transport,
                    AmbientNoiseCancelingMode::Outdoor,
                    AmbientNoiseCancelingMode::Indoor,
                ],
                "the legacy A3931/A3935 build order"
            );
            assert_eq!(
                model.ambient_transparency_modes(),
                &[
                    TransparencyMode::FullyTransparent,
                    TransparencyMode::VocalMode
                ],
                "the legacy A3931/A3935 registration"
            );
            assert!(model.capabilities().ambient_noise_canceling_mode_write);
            assert!(model.capabilities().ambient_transparency_mode_write);
            for mode in [
                AmbientNoiseCancelingMode::Transport,
                AmbientNoiseCancelingMode::Outdoor,
                AmbientNoiseCancelingMode::Indoor,
            ] {
                assert!(model.supports_ambient_noise_canceling_mode(mode));
            }
            for mode in [
                TransparencyMode::FullyTransparent,
                TransparencyMode::VocalMode,
            ] {
                assert!(model.supports_ambient_transparency_mode(mode));
            }
        }
    }

    #[test]
    fn refuses_a_sub_mode_the_model_does_not_register() {
        // The A3027 family writes the same four-byte block but registers no
        // transparency sub-modes, so a selection is refused before a frame.
        assert!(ModelDriver::A3027.ambient_transparency_modes().is_empty());
        assert!(
            !ModelDriver::A3027
                .capabilities()
                .ambient_transparency_mode_write
        );
        assert!(
            !ModelDriver::A3027.supports_ambient_transparency_mode(TransparencyMode::VocalMode)
        );
        let a3027 = a3027_reference_state();
        assert_eq!(
            a3027.ambient_transparency_write_steps(TransparencyMode::FullyTransparent),
            Err(ModelError::InvalidTransparencyModeWrite)
        );
        // The A3951 driver registers the sub-modes, but the new session records
        // its echo-only carve-out: the selection stays a typed refusal.
        assert!(
            !ModelDriver::A3951
                .capabilities()
                .ambient_noise_canceling_mode_write
        );
        assert!(
            !ModelDriver::A3951
                .capabilities()
                .ambient_transparency_mode_write
        );
    }

    #[test]
    fn builds_the_legacy_ordered_noise_canceling_sequence() {
        let normal = state_with_sound_modes([0x02, 0x00, 0x01, 0x00]);
        assert_eq!(
            normal.ambient_noise_canceling_write_steps(AmbientNoiseCancelingMode::Indoor),
            Ok(vec![
                [0x00, 0x00, 0x01, 0x00],
                [0x00, 0x02, 0x01, 0x00],
                [0x02, 0x02, 0x01, 0x00],
            ]),
            "the legacy temporary-ANC sequence restores the reported ambient mode"
        );
        let noise_canceling = state_with_sound_modes(REFERENCE_SOUND_MODES);
        assert_eq!(
            noise_canceling.ambient_noise_canceling_write_steps(AmbientNoiseCancelingMode::Outdoor),
            Ok(vec![[0x00, 0x01, 0x01, 0x00]])
        );
        assert_eq!(
            noise_canceling
                .ambient_noise_canceling_write_steps(AmbientNoiseCancelingMode::Transport),
            Ok(Vec::new()),
            "the legacy modifier returns before a frame for the reported sub-mode"
        );
    }

    #[test]
    fn builds_the_single_transparency_body_and_preserves_the_neighbours() {
        let reference = state_with_sound_modes(REFERENCE_SOUND_MODES);
        assert_eq!(
            reference.ambient_transparency_mode(),
            Some(TransparencyMode::VocalMode)
        );
        assert_eq!(
            reference.ambient_transparency_write_steps(TransparencyMode::FullyTransparent),
            Ok(vec![[0x00, 0x00, 0x00, 0x00]]),
            "a transparency change is one write that keeps the ambient mode"
        );
        assert_eq!(
            reference.ambient_transparency_write_steps(TransparencyMode::VocalMode),
            Ok(Vec::new())
        );

        // A Normal ambient state echoes its mode and the neighbouring
        // noise-canceling byte unchanged.
        let normal = state_with_sound_modes([0x02, 0x01, 0x01, 0x00]);
        assert_eq!(
            normal.ambient_transparency_write_steps(TransparencyMode::FullyTransparent),
            Ok(vec![[0x02, 0x01, 0x00, 0x00]])
        );
    }

    #[test]
    fn keeps_the_legacy_custom_clamp_in_both_sub_mode_writes() {
        for (value, expected) in [(0x14, 0x0a), (u8::MAX, u8::MAX)] {
            let state = state_with_sound_modes([0x00, 0x00, 0x01, value]);
            assert_eq!(
                state.ambient_transparency_write_steps(TransparencyMode::FullyTransparent),
                Ok(vec![[0x00, 0x00, 0x00, expected]])
            );
            assert_eq!(
                state.ambient_noise_canceling_write_steps(AmbientNoiseCancelingMode::Outdoor),
                Ok(vec![[0x00, 0x01, 0x01, expected]])
            );
        }
    }

    #[test]
    fn writes_the_family_curve_with_both_channels_and_the_drc_echo() {
        let state = ModelDriver::A3931
            .decode_confirmed_state(A3931_BODY)
            .expect("confirmed state");
        assert_eq!(
            state
                .model
                .equalizer_write_body(reference_curve(), A3931_BODY),
            Ok(reference_curve_body())
        );
    }

    #[test]
    fn matches_the_legacy_drc_bytes_for_the_legacy_test_curve() {
        // The legacy `set_equalizer_with_drc` test curve and its DRC bytes from
        // `CommonVolumeAdjustments::apply_drc`.
        let curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-60, 60, 23, 120, 22, -120, -4, 16, 0, 0],
        };
        let mut expected = vec![0xfe, 0xfe];
        expected.extend_from_slice(&[
            0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, //
            0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, //
            0x6d, 0x86, 0x70, 0x88, 0x7b, 0x66, 0x7e, 0x79, //
            0x6d, 0x86, 0x70, 0x88, 0x7b, 0x66, 0x7e, 0x79,
        ]);
        assert_eq!(
            ModelDriver::A3931.equalizer_write_body(curve, A3931_BODY),
            Ok(expected)
        );
    }

    #[test]
    fn writes_the_signature_curve_only_with_eight_bands() {
        let signature = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        let mut expected = vec![0x00, 0x00];
        expected.extend(std::iter::repeat_n(0x78, 32));
        assert_eq!(
            ModelDriver::A3931.equalizer_write_body(signature, A3931_BODY),
            Ok(expected)
        );

        let mut out_of_range = signature;
        out_of_range.volume_adjustments[9] = 1;
        assert_eq!(
            ModelDriver::A3931.equalizer_write_body(out_of_range, A3931_BODY),
            Err(ModelError::InvalidEqualizerWrite)
        );
        let mut out_of_range = signature;
        out_of_range.volume_adjustments[0] = 135;
        assert_eq!(
            ModelDriver::A3931.equalizer_write_body(out_of_range, A3931_BODY),
            Err(ModelError::InvalidEqualizerWrite)
        );
        assert_eq!(ModelDriver::A3931.equalizer_bands(), 8);
        assert_eq!(ModelDriver::A3935.equalizer_bands(), 8);
        assert_eq!(ModelDriver::A3931.equalizer_command(), [0x02, 0x83]);
    }

    #[test]
    fn disabling_auto_power_off_keeps_the_previous_duration_index() {
        let body = body_with_auto_power_off(true, 1);
        let state = ModelDriver::A3931
            .decode_confirmed_state(&body)
            .expect("confirmed state");
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );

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
        assert_eq!(
            write.expected(),
            AutoPowerOff {
                enabled: true,
                duration: 3,
            }
        );
        assert_eq!(
            state.auto_power_off_write(AutoPowerOffSetting::Enabled(4)),
            Err(ModelError::InvalidAutoPowerOffWrite)
        );
    }

    #[test]
    fn unrecognized_auto_power_off_fields_are_not_confirmed_values() {
        for body in [body_with_auto_power_off(true, 4), {
            let mut body = body_with_auto_power_off(false, 0);
            body[42] = 2;
            body
        }] {
            let state = ModelDriver::A3931
                .decode_confirmed_state(&body)
                .expect("the rest of the state is still readable");
            assert_eq!(state.auto_power_off, None);
            assert_eq!(
                state.auto_power_off_write(AutoPowerOffSetting::Disabled),
                Err(ModelError::InvalidAutoPowerOffWrite)
            );
        }
    }

    #[test]
    fn rejects_airplane_mode_and_unrecognized_control_values() {
        let mut body = A3931_BODY.to_vec();
        body[36] = 3;
        assert_eq!(
            ModelDriver::A3931.decode_state(&body),
            Err(ModelError::UnknownSoundMode)
        );
        for (offset, value) in [(37, 4), (37, u8::MAX), (38, 2), (38, u8::MAX)] {
            let mut body = A3931_BODY.to_vec();
            body[offset] = value;
            assert_eq!(
                ModelDriver::A3931.decode_state(&body),
                Err(ModelError::UnknownSoundMode),
                "byte {value} at {offset}"
            );
            assert!(ModelDriver::A3931.decode_confirmed_state(&body).is_none());
        }
    }

    #[test]
    fn keeps_the_legacy_clamp_for_the_custom_noise_canceling_field() {
        for (value, expected) in [(20, 10), (u8::MAX, u8::MAX)] {
            let mut body = A3931_BODY.to_vec();
            body[39] = value;
            let state = ModelDriver::A3931
                .decode_confirmed_state(&body)
                .expect("custom value is accepted and clamped");
            assert_eq!(
                state.sound_modes_write(SoundMode::NoiseCanceling),
                Ok([0x00, 0x00, 0x01, expected])
            );
        }
    }

    #[test]
    fn reads_the_button_block_from_the_documented_offsets() {
        let state = ModelDriver::A3931
            .decode_confirmed_state(&body_with_buttons(REFERENCE_BUTTONS))
            .expect("confirmed state");
        let buttons = state.buttons.expect("the state carries the button block");
        let left_double = buttons
            .status(Button::Left, Gesture::Double)
            .expect("left double press");
        assert_eq!(left_double.enabled(), Some(true));
        assert_eq!(left_double.action(true), 1);
        assert_eq!(left_double.action(false), 2);
        let left_long = buttons
            .status(Button::Left, Gesture::Long)
            .expect("left long press");
        assert_eq!(left_long.enabled(), Some(false));
        assert_eq!(left_long.action(true), 2);
        assert_eq!(left_long.action(false), 3);
        let right_double = buttons
            .status(Button::Right, Gesture::Double)
            .expect("right double press");
        assert_eq!(right_double.enabled(), Some(true));
        assert_eq!(right_double.action(true), 3);
        assert_eq!(right_double.action(false), 4);
        let left_single = buttons
            .status(Button::Left, Gesture::Single)
            .expect("left single press");
        assert_eq!(left_single.action(true), 0x65);
        assert_eq!(left_single.action(false), 0x65);
        let right_single = buttons
            .status(Button::Right, Gesture::Single)
            .expect("right single press");
        assert_eq!(right_single.enabled(), Some(false));
        assert_eq!(right_single.action(true), 0x76);
        assert_eq!(state.touch_tone, Some(false));
    }

    #[test]
    fn unrecognized_button_and_touch_tone_bytes_are_not_confirmed_values() {
        let mut body = body_with_buttons(REFERENCE_BUTTONS);
        body[24] = 2;
        let state = ModelDriver::A3931
            .decode_confirmed_state(&body)
            .expect("the rest of the state is still readable");
        assert!(state.buttons.is_none());
        // A block the decoder cannot confirm leaves the button unavailable
        // instead of admitting a write the read-back could not prove.
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, 2),
            Err(ModelError::ButtonUnavailable)
        );

        let mut body = A3931_BODY.to_vec();
        body[41] = 2;
        let state = ModelDriver::A3931
            .decode_confirmed_state(&body)
            .expect("the rest of the state is still readable");
        assert_eq!(state.touch_tone, None);
        assert_eq!(
            state.touch_tone_write(true),
            Err(ModelError::InvalidTouchToneWrite)
        );
    }

    #[test]
    fn writes_a_button_action_with_the_legacy_side_and_button_id() {
        for (button, gesture, [side, button_id]) in [
            (Button::Left, Gesture::Double, [0, 0]),
            (Button::Left, Gesture::Long, [0, 1]),
            (Button::Right, Gesture::Double, [1, 0]),
            (Button::Right, Gesture::Long, [1, 1]),
            (Button::Left, Gesture::Single, [0, 2]),
            (Button::Right, Gesture::Single, [1, 2]),
        ] {
            let state = ModelDriver::A3931
                .decode_confirmed_state(&body_with_buttons(ENABLED_BUTTONS))
                .expect("confirmed state");
            let write = state
                .button_write(button, gesture, 4)
                .expect("supported action");
            assert_eq!(
                [write.body()[0], write.body()[1]],
                [side, button_id],
                "{button:?} {gesture:?}"
            );
            // The fixture enables every entry, so the action frame is the whole
            // write and the read-back must report the flag as enabled.
            assert_eq!(write.enabled(), None, "{button:?} {gesture:?}");
            assert_eq!(write.expected().enabled(), Some(true));
        }
    }

    /// Enabling a disabled button is the legacy two-frame sequence: the `04 81`
    /// action frame, then the `04 83` enabled flag. The fresh read-back must
    /// report both.
    #[test]
    fn enables_a_disabled_button_with_the_legacy_enabled_frame() {
        let state = ModelDriver::A3931
            .decode_confirmed_state(&body_with_buttons(REFERENCE_BUTTONS))
            .expect("confirmed state");
        // Left long press is disabled; its action byte carries both TWS halves.
        let write = state
            .button_write(Button::Left, Gesture::Long, 4)
            .expect("the enabled frame completes the write");
        assert_eq!(write.body(), [0, 1, 0x34]);
        assert_eq!(write.enabled(), Some([0, 1, 1]));
        let expected = write.expected();
        assert_eq!(expected.enabled(), Some(true));
        assert_eq!(expected.action(), 4);
        assert_eq!(expected.tws_connected(), Some(true));

        let mut applied = REFERENCE_BUTTONS;
        applied[1] = [1, 0x34];
        let applied = ModelDriver::A3931
            .decode_confirmed_state(&body_with_buttons(applied))
            .expect("applied state");
        assert!(applied.button_write_matches(expected));

        // An action frame without the enabled frame is not the requested state.
        let mut action_only = REFERENCE_BUTTONS;
        action_only[1] = [0, 0x34];
        let action_only = ModelDriver::A3931
            .decode_confirmed_state(&body_with_buttons(action_only))
            .expect("action-only state");
        assert!(!action_only.button_write_matches(expected));

        // Disabling goes through the legacy `DisablingOneSideDisablesOther`
        // registration in one user action, so one command refuses it.
        assert_eq!(
            state.button_write(Button::Left, Gesture::Long, None),
            Err(ModelError::ButtonUnavailable)
        );
    }

    #[test]
    fn packs_the_selected_tws_half_and_keeps_the_neighbouring_half() {
        let mut packed_buttons = ENABLED_BUTTONS;
        packed_buttons[0] = [1, 0x21];
        let connected = ModelDriver::A3931
            .decode_confirmed_state(&body_with_buttons(packed_buttons))
            .expect("confirmed state");
        let write = connected
            .button_write(Button::Left, Gesture::Double, 4)
            .expect("connected write");
        // The connected half is the low nibble; the disconnected half is preserved.
        assert_eq!(write.body(), [0, 0, 0x24]);

        let mut disconnected_body = body_with_buttons(packed_buttons);
        disconnected_body[1] = 0;
        let disconnected = ModelDriver::A3931
            .decode_confirmed_state(&disconnected_body)
            .expect("confirmed disconnected state");
        let write = disconnected
            .button_write(Button::Left, Gesture::Double, 4)
            .expect("disconnected write");
        // The disconnected half is the high nibble; the connected half is preserved.
        assert_eq!(write.body(), [0, 0, 0x41]);
    }

    #[test]
    fn button_write_expectation_follows_the_write_time_tws_half() {
        let state = ModelDriver::A3931
            .decode_confirmed_state(&body_with_buttons(ENABLED_BUTTONS))
            .expect("confirmed state");
        let write = state
            .button_write(Button::Left, Gesture::Double, 4)
            .expect("connected write");
        let expected = write.expected();

        // Only the half selected at write time must match the read-back.
        let mut twice = body_with_buttons(ENABLED_BUTTONS);
        twice[25] = 0x24;
        assert!(
            expected.matches(
                ModelDriver::A3931
                    .decode_confirmed_state(&twice)
                    .expect("read-back")
            )
        );
        let mut neighbouring = body_with_buttons(ENABLED_BUTTONS);
        neighbouring[25] = 0x34;
        assert!(
            expected.matches(
                ModelDriver::A3931
                    .decode_confirmed_state(&neighbouring)
                    .expect("read-back")
            ),
            "the half the write did not change must not matter"
        );
        let mut unchanged = body_with_buttons(ENABLED_BUTTONS);
        unchanged[25] = 0x21;
        assert!(
            !expected.matches(
                ModelDriver::A3931
                    .decode_confirmed_state(&unchanged)
                    .expect("read-back")
            )
        );
    }

    #[test]
    fn enables_the_disabled_reference_button_and_refuses_an_unknown_action() {
        let state = ModelDriver::A3931
            .decode_confirmed_state(A3931_BODY)
            .expect("confirmed state");
        // The reference block reports every button disabled, so the write is the
        // two-frame sequence: the action frame and the enabled flag.
        let write = state
            .button_write(Button::Left, Gesture::Double, 2)
            .expect("the enabled frame completes the write");
        assert_eq!(write.body(), [0, 0, 2]);
        assert_eq!(write.enabled(), Some([0, 0, 1]));

        let enabled = ModelDriver::A3931
            .decode_confirmed_state(&body_with_buttons(ENABLED_BUTTONS))
            .expect("confirmed state");
        assert_eq!(
            enabled.button_write(Button::Left, Gesture::Double, 7),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn reset_buttons_needs_the_model_registration() {
        let state = ModelDriver::A3931
            .decode_confirmed_state(A3931_BODY)
            .expect("confirmed state");
        assert_eq!(state.button_reset(), Ok(()));
        // The A3944 registration has no reset module.
        assert!(!ModelDriver::A3944.capabilities().button_reset);
        assert!(ModelDriver::A3931.button_action_supported(0));
        assert!(!ModelDriver::A3931.button_action_supported(7));
    }

    #[test]
    fn reads_both_firmware_versions_from_the_separate_identity_response() {
        for (mut identity, model) in [
            (A3931_IDENTITY.to_vec(), ModelDriver::A3931),
            (A3935_IDENTITY.to_vec(), ModelDriver::A3935),
        ] {
            identity[0..5].copy_from_slice(b"12.34");
            identity[5..10].copy_from_slice(b"56.78");
            assert_eq!(
                ModelDriver::identify(&identity).expect("valid identity"),
                model
            );
            let decoded = decode_identity_firmware(&identity).expect("identity firmware");
            assert_eq!(
                decoded.left.map(|version| version.to_string()),
                Some("12.34".to_owned())
            );
            assert_eq!(
                decoded.right.map(|version| version.to_string()),
                Some("56.78".to_owned())
            );

            let state = model
                .decode_confirmed_state(A3931_BODY)
                .expect("confirmed state");
            assert_eq!(state.firmware_left, None);
            let state = state.with_identity_firmware(decoded);
            assert_eq!(
                state.firmware_left.map(|version| version.to_string()),
                Some("12.34".to_owned())
            );
            assert_eq!(
                state.firmware_right.map(|version| version.to_string()),
                Some("56.78".to_owned())
            );
        }
    }

    /// One state-block entry per button: the enabled flag and the action byte.
    /// The order is left double, left long, right double, right long, left
    /// single, right single, as the legacy registration parses it.
    const REFERENCE_BUTTONS: [[u8; 2]; 6] = [
        [1, 0x21],
        [0, 0x32],
        [1, 0x43],
        [0, 0x54],
        [1, 0x65],
        [0, 0x76],
    ];
    const ENABLED_BUTTONS: [[u8; 2]; 6] = [
        [1, 0x00],
        [1, 0x00],
        [1, 0x00],
        [1, 0x00],
        [1, 0x00],
        [1, 0x00],
    ];

    fn reference_curve() -> EqualizerSetting {
        EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: REFERENCE_CURVE,
        }
    }

    fn reference_curve_body() -> Vec<u8> {
        vec![
            0xfe, 0xfe, // preset
            0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, // left channel
            0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, // right channel
            0x6d, 0x85, 0x74, 0x7e, 0x74, 0x82, 0x72, 0x7c, // left DRC echo
            0x6d, 0x85, 0x74, 0x7e, 0x74, 0x82, 0x72, 0x7c, // right DRC echo
        ]
    }

    fn body_with_auto_power_off(enabled: bool, duration: u8) -> Vec<u8> {
        let mut body = A3931_BODY.to_vec();
        body[42..44].copy_from_slice(&[u8::from(enabled), duration]);
        body
    }

    /// The reference state with the four sound-mode bytes replaced.
    fn state_with_sound_modes(sound_modes: [u8; 4]) -> openscl4_models::DeviceState {
        let mut body = A3931_BODY.to_vec();
        body[36..40].copy_from_slice(&sound_modes);
        ModelDriver::A3931
            .decode_confirmed_state(&body)
            .expect("confirmed state")
    }

    /// The A3027 reference body without its frame header and checksum.
    fn a3027_reference_state() -> openscl4_models::DeviceState {
        let frame = A3027_FRAME;
        assert_eq!(frame[5..7], [0x01, 0x01]);
        ModelDriver::A3027
            .decode_confirmed_state(&frame[9..frame.len() - 1])
            .expect("the A3027 reference state")
    }

    fn body_with_buttons(entries: [[u8; 2]; 6]) -> Vec<u8> {
        let mut body = A3931_BODY.to_vec();
        for (index, entry) in entries.iter().enumerate() {
            body[24 + 2 * index..24 + 2 * index + 2].copy_from_slice(entry);
        }
        body
    }

    #[test]
    fn the_pair_reports_the_measured_charging_flags_and_host_device() {
        for model in [ModelDriver::A3931, ModelDriver::A3935] {
            let state = model
                .decode_confirmed_state(A3931_BODY)
                .expect("confirmed state");
            assert_eq!(
                state.battery_charging_left,
                Some(false),
                "{model:?} reports its measured left charging flag"
            );
            assert_eq!(
                state.battery_charging_right,
                Some(false),
                "{model:?} reports its measured right charging flag"
            );
            assert_eq!(
                state.host_device,
                Some(openscl4_models::HostDevice::Left),
                "{model:?} reports the measured TWS host"
            );
        }
    }
}
