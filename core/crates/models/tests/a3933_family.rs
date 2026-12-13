#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3933_STATE_LENGTH, A3933_STATE_LENGTH_WITHOUT_EXTRA_FIELDS, AmbientNoiseCancelingMode,
        AmbientSoundModeCycle, AmbientSoundModeCycleState, Button, EqualizerSetting, Gesture,
        ModelDriver, ModelError, SoundMode, TransparencyMode, registry,
    };

    /// The A3933 faker state body from `core/data/a3933-a3939-state-reference.json`.
    /// The inherited device-faker config carries a synthetic MAC and an all-zero
    /// serial; the published variant replaces the serial at body offsets 16–31
    /// with the synthetic model prefix and recomputes the checksum.
    const A3933_BODY: &[u8] = &[
        0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30,
        0x30, 0x33, 0x39, 0x33, 0x33, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
        0x30, 0x30, 0xfe, 0xfe, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x07, 0x00, 0x00, 0x01, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    /// The same faker body with the synthetic A3939 serial at body offsets 16–31.
    const A3939_BODY: &[u8] = &[
        0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x30, 0x30, 0x2e, 0x30, 0x30, 0x30, 0x30, 0x2e, 0x30,
        0x30, 0x33, 0x39, 0x33, 0x39, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
        0x30, 0x30, 0xfe, 0xfe, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x00, 0x00, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x07, 0x00, 0x00, 0x01, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];
    const REFERENCE_CURVE: [i16; 10] = [-60, 60, 23, 40, 22, 60, -4, 16, 0, -120];

    #[test]
    fn identifies_both_public_codes_from_the_state_serial() {
        assert_eq!(A3933_BODY.len(), A3933_STATE_LENGTH);
        assert_eq!(A3939_BODY.len(), A3933_STATE_LENGTH);
        assert_eq!(registry::identify_state(A3933_BODY), Ok(ModelDriver::A3933));
        assert_eq!(registry::identify_state(A3939_BODY), Ok(ModelDriver::A3939));
        assert_eq!(registry::by_code("A3933"), Some(ModelDriver::A3933));
        assert_eq!(registry::by_code("A3939"), Some(ModelDriver::A3939));
    }

    #[test]
    fn rejects_a_state_whose_serial_names_the_other_public_code() {
        assert!(
            ModelDriver::A3933
                .decode_confirmed_state(A3939_BODY)
                .is_none()
        );
        assert!(
            ModelDriver::A3939
                .decode_confirmed_state(A3933_BODY)
                .is_none()
        );
    }

    #[test]
    fn state_discovery_rejects_an_unregistered_serial() {
        let mut unknown = A3933_BODY.to_vec();
        unknown[16..32].copy_from_slice(b"9999UNKNOWN00000");
        assert_eq!(
            registry::identify_state(&unknown),
            Err(ModelError::UnknownModel)
        );
    }

    #[test]
    fn keeps_the_reference_state_for_both_codes() {
        for (body, model) in [
            (A3933_BODY, ModelDriver::A3933),
            (A3939_BODY, ModelDriver::A3939),
        ] {
            let state = model.decode_confirmed_state(body).expect("confirmed state");
            assert_eq!(state.model, model);
            assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
            assert_eq!(state.battery.left, Some(0));
            assert_eq!(state.battery.right, Some(0));
            assert_eq!(state.battery.case, Some(0));
            assert_eq!(state.gaming_mode, Some(false));
            assert_eq!(state.auto_power_off, None);
            assert_eq!(
                state.firmware_left.map(|version| version.to_string()),
                Some("00.00".to_owned())
            );
            assert_eq!(
                state.firmware_right.map(|version| version.to_string()),
                Some("00.00".to_owned())
            );
            assert_eq!(
                state.equalizer,
                Some(EqualizerSetting {
                    preset_id: 0xfefe,
                    volume_adjustments: [0; 10],
                })
            );
            assert_eq!(state.equalizer_left, state.equalizer);
            assert_eq!(state.equalizer_right, state.equalizer);
            assert_eq!(state.tws_connected, Some(true));
            assert!(state.equalizer_write_available());
        }
    }

    #[test]
    fn reads_the_state_battery_levels_on_the_five_step_scale() {
        let mut body = A3933_BODY.to_vec();
        body[2] = 3;
        body[3] = 4;
        body[125] = 5;
        let state = ModelDriver::A3933
            .decode_confirmed_state(&body)
            .expect("confirmed state");
        assert_eq!(state.battery.left, Some(60));
        assert_eq!(state.battery.right, Some(80));
        assert_eq!(state.battery.case, Some(100));
    }

    #[test]
    fn admits_the_documented_lengths_without_the_extra_fields() {
        let mut without_extra = A3933_BODY.to_vec();
        without_extra.truncate(A3933_STATE_LENGTH_WITHOUT_EXTRA_FIELDS);
        let state = ModelDriver::A3933
            .decode_confirmed_state(&without_extra)
            .expect("confirmed state without extra fields");
        assert_eq!(state.gaming_mode, None);
        assert_eq!(state.battery.case, None);
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            state.gaming_mode_write(true),
            Err(ModelError::InvalidGamingModeWrite)
        );

        for length in [121, 123, 131, 133] {
            let mut body = A3933_BODY.to_vec();
            body.resize(length, 0);
            assert!(
                ModelDriver::A3933.decode_confirmed_state(&body).is_none(),
                "accepted a {length}-byte body"
            );
        }
        assert_eq!(
            ModelDriver::A3933.decode_state(&[0; 121]),
            Err(ModelError::IncompleteState)
        );
    }

    #[test]
    fn writes_the_reference_sound_mode_bodies() {
        let state = ModelDriver::A3933
            .decode_confirmed_state(A3933_BODY)
            .expect("confirmed state");
        assert_eq!(
            state.sound_modes_write(SoundMode::NoiseCanceling),
            Ok([0x00, 0x00, 0x01, 0x00])
        );
        assert_eq!(
            state.sound_modes_write(SoundMode::Normal),
            Ok([0x02, 0x00, 0x01, 0x00])
        );
    }

    #[test]
    fn writes_both_ten_band_channels_of_the_family_curve() {
        let curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: REFERENCE_CURVE,
        };
        assert_eq!(
            ModelDriver::A3933.equalizer_write_body(curve, A3933_BODY),
            Ok(vec![
                0xfe, 0xfe, // preset
                0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x78, 0x00, // left channel
                0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x78, 0x00, // right channel
            ])
        );
        assert_eq!(ModelDriver::A3933.equalizer_bands(), 10);
        assert_eq!(ModelDriver::A3933.equalizer_command(), [0x02, 0x81]);
    }

    #[test]
    fn writes_the_ten_band_preset_curve() {
        let treble_reducer = EqualizerSetting {
            preset_id: 0x0015,
            volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
        };
        assert_eq!(
            ModelDriver::A3933.equalizer_write_body(treble_reducer, A3933_BODY),
            Ok(vec![
                0x15, 0x00, // preset
                0x78, 0x78, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x3c, 0x78, 0x00, // left channel
                0x78, 0x78, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x3c, 0x78, 0x00, // right channel
            ])
        );
    }

    #[test]
    fn rejects_equalizer_bands_outside_the_wire_range() {
        let mut curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: REFERENCE_CURVE,
        };
        curve.volume_adjustments[0] = 135;
        assert_eq!(
            ModelDriver::A3933.equalizer_write_body(curve, A3933_BODY),
            Err(ModelError::InvalidEqualizerWrite)
        );
        assert!(!ModelDriver::A3933.equalizer_is_writable(curve));
    }

    #[test]
    fn writes_the_measured_gaming_mode_flag() {
        let state = ModelDriver::A3933
            .decode_confirmed_state(A3933_BODY)
            .expect("confirmed state");
        assert_eq!(state.gaming_mode_write(true), Ok([1]));
        assert_eq!(state.gaming_mode_write(false), Ok([0]));

        for value in [2, u8::MAX] {
            let mut body = A3933_BODY.to_vec();
            body[124] = value;
            let state = ModelDriver::A3933
                .decode_confirmed_state(&body)
                .expect("the rest of the state is still readable");
            assert_eq!(state.gaming_mode, None, "unrecognized byte {value}");
            assert_eq!(
                state.gaming_mode_write(true),
                Err(ModelError::InvalidGamingModeWrite)
            );
        }
    }

    #[test]
    fn keeps_auto_power_off_and_game_mode_out_of_the_other_family() {
        assert!(!ModelDriver::A3931.capabilities().gaming_mode_write);
        assert!(ModelDriver::A3933.capabilities().gaming_mode_write);
        assert_eq!(
            ModelDriver::A3933.capabilities(),
            ModelDriver::A3939.capabilities()
        );
        assert!(!ModelDriver::A3933.capabilities().auto_power_off_write);
        assert!(ModelDriver::A3931.capabilities().auto_power_off_write);
        assert!(!ModelDriver::A3939.capabilities().auto_power_off_write);
        for model in [ModelDriver::A3933, ModelDriver::A3939] {
            assert!(model.capabilities().ambient_sound_mode_write);
            assert!(model.capabilities().equalizer_write);
            assert!(model.capabilities().button_configuration_write);
            assert!(model.capabilities().button_reset);
            assert!(model.capabilities().touch_tone_write);
            assert!(model.capabilities().wearing_detection_write);
            assert!(model.capabilities().ambient_sound_mode_cycle_write);
            assert!(!model.capabilities().positioned_sound_mode_write);
            assert_eq!(model.auto_power_off_duration_count(), 0);
        }
        for model in [ModelDriver::A3931, ModelDriver::A3935] {
            assert!(model.capabilities().button_configuration_write);
            assert!(model.capabilities().button_reset);
            assert!(model.capabilities().touch_tone_write);
            assert!(!model.capabilities().wearing_detection_write);
            assert!(!model.capabilities().ambient_sound_mode_cycle_write);
        }
    }

    #[test]
    fn reads_the_button_block_the_cycle_and_the_extra_flags() {
        let state = ModelDriver::A3933
            .decode_confirmed_state(A3933_BODY)
            .expect("confirmed state");
        let buttons = state.buttons.expect("the state carries the button block");
        let left_double = buttons
            .status(Button::Left, Gesture::Double)
            .expect("left double press");
        assert_eq!(left_double.enabled(), Some(true));
        assert_eq!(left_double.action(true), 0);
        let left_single = buttons
            .status(Button::Left, Gesture::Single)
            .expect("left single press");
        assert_eq!(left_single.action(true), 0);
        assert_eq!(state.touch_tone, Some(false));
        assert_eq!(state.wearing_detection, Some(false));
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: true,
            }))
        );
    }

    #[test]
    fn unrecognized_flag_and_cycle_bytes_are_not_confirmed_values() {
        for (offset, expected_error) in [
            (122, ModelError::InvalidTouchToneWrite),
            (123, ModelError::InvalidWearingDetectionWrite),
        ] {
            let mut body = A3933_BODY.to_vec();
            body[offset] = 2;
            let state = ModelDriver::A3933
                .decode_confirmed_state(&body)
                .expect("the rest of the state is still readable");
            let error = if offset == 122 {
                assert_eq!(state.touch_tone, None);
                state.touch_tone_write(true).unwrap_err()
            } else {
                assert_eq!(state.wearing_detection, None);
                state.wearing_detection_write(true).unwrap_err()
            };
            assert_eq!(error, expected_error);
        }

        let mut body = A3933_BODY.to_vec();
        body[115] = 0x08;
        let state = ModelDriver::A3933
            .decode_confirmed_state(&body)
            .expect("the rest of the state is still readable");
        assert_eq!(state.ambient_sound_mode_cycle, None);
        assert_eq!(
            state.ambient_sound_mode_cycle_write(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            }),
            Err(ModelError::InvalidAmbientSoundModeCycleWrite)
        );
    }

    #[test]
    fn the_state_without_extra_fields_reports_no_flags_but_keeps_the_cycle() {
        let state = ModelDriver::A3933
            .decode_confirmed_state(&A3933_BODY[..A3933_STATE_LENGTH_WITHOUT_EXTRA_FIELDS])
            .expect("confirmed state without the optional block");
        assert_eq!(state.touch_tone, None);
        assert_eq!(state.wearing_detection, None);
        assert_eq!(
            state.touch_tone_write(true),
            Err(ModelError::InvalidTouchToneWrite)
        );
        assert_eq!(
            state.wearing_detection_write(true),
            Err(ModelError::InvalidWearingDetectionWrite)
        );
        assert!(state.ambient_sound_mode_cycle.is_some());
        assert_eq!(
            state
                .ambient_sound_mode_cycle_write(AmbientSoundModeCycle {
                    noise_canceling: true,
                    transparency: true,
                    normal: true,
                })
                .map(|write| write.body),
            Ok([0x07])
        );
    }

    #[test]
    fn writes_the_legacy_flag_and_cycle_bodies() {
        let state = ModelDriver::A3933
            .decode_confirmed_state(A3933_BODY)
            .expect("confirmed state");
        assert_eq!(state.touch_tone_write(true), Ok([1]));
        assert_eq!(state.touch_tone_write(false), Ok([0]));
        assert_eq!(state.wearing_detection_write(true), Ok([1]));
        assert_eq!(state.wearing_detection_write(false), Ok([0]));

        let cycle = AmbientSoundModeCycle {
            noise_canceling: true,
            transparency: false,
            normal: true,
        };
        assert_eq!(cycle.encode(), 0x05);
        assert_eq!(
            state
                .ambient_sound_mode_cycle_write(cycle)
                .map(|write| write.body),
            Ok([0x05])
        );
    }

    #[test]
    fn writes_a_button_action_from_the_button_block() {
        let state = ModelDriver::A3933
            .decode_confirmed_state(A3933_BODY)
            .expect("confirmed state");
        // The connected half is the low nibble of the double/long action byte.
        let write = state
            .button_write(Button::Left, Gesture::Double, 4)
            .expect("supported action");
        assert_eq!(write.body(), [0, 0, 0x04]);
        assert_eq!(write.enabled(), None);
        assert_eq!(write.expected().enabled(), Some(true));
        let write = state
            .button_write(Button::Right, Gesture::Single, 3)
            .expect("supported action");
        assert_eq!(write.body(), [1, 2, 0x03]);
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, 7),
            Err(ModelError::InvalidButtonWrite)
        );
        assert_eq!(state.button_reset(), Ok(()));

        // Enabling a disabled button is the `04 81` action frame followed by the
        // `04 83` enabled flag; a read-back must report both.
        let mut disabled = A3933_BODY.to_vec();
        disabled[103] = 0; // left double-press enabled flag
        let state = ModelDriver::A3933
            .decode_confirmed_state(&disabled)
            .expect("state with a disabled button");
        let write = state
            .button_write(Button::Left, Gesture::Double, 4)
            .expect("the enabled frame completes the write");
        assert_eq!(write.body(), [0, 0, 0x04]);
        assert_eq!(write.enabled(), Some([0, 0, 1]));
        let expected = write.expected();
        assert_eq!(expected.enabled(), Some(true));
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, None),
            Err(ModelError::ButtonUnavailable)
        );

        let mut applied = disabled.clone();
        applied[103] = 1;
        applied[104] = 0x04;
        let applied = ModelDriver::A3933
            .decode_confirmed_state(&applied)
            .expect("applied state");
        assert!(applied.button_write_matches(expected));
        let mut action_only = disabled.clone();
        action_only[104] = 0x04;
        let action_only = ModelDriver::A3933
            .decode_confirmed_state(&action_only)
            .expect("action-only state");
        assert!(!action_only.button_write_matches(expected));
    }

    #[test]
    fn rejects_airplane_mode_and_unrecognized_control_values() {
        let mut body = A3933_BODY.to_vec();
        body[116] = 3;
        assert_eq!(
            ModelDriver::A3933.decode_state(&body),
            Err(ModelError::UnknownSoundMode)
        );
        for (offset, value) in [(117, 4), (117, u8::MAX), (118, 2), (118, u8::MAX)] {
            let mut body = A3933_BODY.to_vec();
            body[offset] = value;
            assert_eq!(
                ModelDriver::A3933.decode_state(&body),
                Err(ModelError::UnknownSoundMode),
                "byte {value} at {offset}"
            );
            assert!(ModelDriver::A3933.decode_confirmed_state(&body).is_none());
        }
    }

    #[test]
    fn keeps_the_legacy_clamp_for_the_custom_noise_canceling_field() {
        for (value, expected) in [(20, 10), (u8::MAX, u8::MAX)] {
            let mut body = A3933_BODY.to_vec();
            body[119] = value;
            let state = ModelDriver::A3933
                .decode_confirmed_state(&body)
                .expect("custom value is accepted and clamped");
            assert_eq!(
                state.sound_modes_write(SoundMode::NoiseCanceling),
                Ok([0x00, 0x00, 0x01, expected])
            );
        }
    }

    /// The A3027 reference state used to prove that the shared four-byte block
    /// alone does not register transparency sub-modes.
    const A3027_FRAME: &[u8] = include_bytes!("../../../data/a3027-state.bin");
    /// The reference sound-mode block: noise canceling, Transport, Vocal, 0.
    const REFERENCE_SOUND_MODES: [u8; 4] = [0x00, 0x00, 0x01, 0x00];

    #[test]
    fn registers_the_legacy_sub_mode_tables() {
        for model in [ModelDriver::A3933, ModelDriver::A3939] {
            assert_eq!(
                model.ambient_noise_canceling_modes(),
                &[
                    AmbientNoiseCancelingMode::Transport,
                    AmbientNoiseCancelingMode::Indoor,
                    AmbientNoiseCancelingMode::Outdoor,
                ],
                "the legacy A3933/A3939 build order"
            );
            assert_eq!(
                model.ambient_transparency_modes(),
                &[
                    TransparencyMode::FullyTransparent,
                    TransparencyMode::VocalMode
                ],
                "the legacy A3933/A3939 registration"
            );
            assert!(model.capabilities().ambient_noise_canceling_mode_write);
            assert!(model.capabilities().ambient_transparency_mode_write);
            for mode in [
                AmbientNoiseCancelingMode::Transport,
                AmbientNoiseCancelingMode::Indoor,
                AmbientNoiseCancelingMode::Outdoor,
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

    /// The reference state with the four sound-mode bytes replaced.
    fn state_with_sound_modes(sound_modes: [u8; 4]) -> openscl4_models::DeviceState {
        let mut body = A3933_BODY.to_vec();
        body[116..120].copy_from_slice(&sound_modes);
        ModelDriver::A3933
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

    #[test]
    fn the_pair_reports_the_measured_charging_flags_and_host_device() {
        for (model, reference) in [
            (ModelDriver::A3933, A3933_BODY),
            (ModelDriver::A3939, A3939_BODY),
        ] {
            let state = model
                .decode_confirmed_state(reference)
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
