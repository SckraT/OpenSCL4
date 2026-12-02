#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3909_EQUALIZER_COMMAND, BUTTON_CONFIGURATION_COMMAND, BUTTON_COUNT, BUTTON_RESET_COMMAND,
        Button, EQUALIZER_COMMAND, EQUALIZER_WITHOUT_HEAR_ID_COMMAND, EqualizerSetting, Gesture,
        ModelDriver, ModelError, SoundMode, decode_identity_firmware, decode_ldac_state, registry,
    };

    /// Separate-identity frames from `core/data/README.md`. A3909 keeps the
    /// captured legacy body with its trailing unread byte. The other three
    /// bodies and every identity are derived from the legacy layout because no
    /// physical capture exists; all serial numbers are synthetic.
    const A3909_IDENTITY: &[u8] = include_bytes!("../../../data/a3909-identity.bin");
    const A3909_STATE: &[u8] = include_bytes!("../../../data/a3909-state.bin");
    const A3926_IDENTITY: &[u8] = include_bytes!("../../../data/a3926-identity.bin");
    const A3926_STATE: &[u8] = include_bytes!("../../../data/a3926-state.bin");
    const A3930_IDENTITY: &[u8] = include_bytes!("../../../data/a3930-identity.bin");
    const A3930_STATE: &[u8] = include_bytes!("../../../data/a3930-state.bin");
    const A3930_LDAC: &[u8] = include_bytes!("../../../data/a3930-ldac.bin");
    const A3951_IDENTITY: &[u8] = include_bytes!("../../../data/a3951-identity.bin");
    const A3951_STATE: &[u8] = include_bytes!("../../../data/a3951-state.bin");
    const A3951_LDAC: &[u8] = include_bytes!("../../../data/a3951-ldac.bin");

    const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];
    const STATE_COMMAND: [u8; 2] = [0x01, 0x01];
    const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7f];

    /// Requested curve for the derived write checks: preset 0xfefe with the
    /// fixture's first channel.
    const REQUESTED_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, -30, 0, 30, 60, -10, 10, 20, 0, 0],
    };

    /// The legacy dynamic-range-compression output for `REQUESTED_CURVE` and the
    /// golden curve, in tenths of a decibel.
    const REQUESTED_DRC: [u8; 8] = [0x72, 0x77, 0x78, 0x78, 0x81, 0x72, 0x7a, 0x7a];
    const GOLDEN_DRC: [u8; 8] = [0x74, 0x74, 0x74, 0x77, 0x6b, 0x7c, 0x75, 0x6c];

    /// Golden inputs and body of the legacy `SetEqualizerAndCustomHearId` test.
    /// The state carries the genre as one byte, so the legacy two-byte genre
    /// `fe fe` becomes `fe 00` in a write built from a device state.
    const GOLDEN_VOLUME: [u8; 16] = [
        0x35, 0x10, 0x30, 0x09, 0x4c, 0x45, 0x2c, 0x46, 0x2a, 0x10, 0x6e, 0x19, 0x74, 0x1c, 0x28,
        0x36,
    ];
    const GOLDEN_CUSTOM: [u8; 16] = [
        0x0b, 0x44, 0x2f, 0x76, 0x13, 0x04, 0x02, 0x51, 0x6c, 0x08, 0x54, 0x4f, 0x60, 0x07, 0x0e,
        0x63,
    ];
    const GOLDEN_TIME: [u8; 4] = [0xa0, 0x86, 0x01, 0x00];
    const GOLDEN_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-52, -66, -64, -67, -108, -22, -49, -101, 0, 0],
    };
    const GOLDEN_BODY: [u8; 76] = [
        0xfe, 0xfe, 0xfe, 0x00, 0x44, 0x36, 0x38, 0x35, 0x0c, 0x62, 0x47, 0x13, 0x44, 0x36, 0x38,
        0x35, 0x0c, 0x62, 0x47, 0x13, 0x01, 0x02, 0x00, 0x35, 0x10, 0x30, 0x09, 0x4c, 0x45, 0x2c,
        0x46, 0x2a, 0x10, 0x6e, 0x19, 0x74, 0x1c, 0x28, 0x36, 0xa0, 0x86, 0x01, 0x00, 0x01, 0x0b,
        0x44, 0x2f, 0x76, 0x13, 0x04, 0x02, 0x51, 0x6c, 0x08, 0x54, 0x4f, 0x60, 0x07, 0x0e, 0x63,
        0x74, 0x74, 0x74, 0x77, 0x6b, 0x7c, 0x75, 0x6c, 0x74, 0x74, 0x74, 0x77, 0x6b, 0x7c, 0x75,
        0x6c,
    ];

    #[test]
    fn identifies_each_family_model_from_the_separate_identity() {
        for (identity, model) in [
            (A3909_IDENTITY, ModelDriver::A3909),
            (A3926_IDENTITY, ModelDriver::A3926),
            (A3930_IDENTITY, ModelDriver::A3930),
            (A3951_IDENTITY, ModelDriver::A3951),
        ] {
            let body = inbound_body(identity, IDENTITY_COMMAND);
            assert_eq!(ModelDriver::identify(body), Ok(model), "{model:?}");
            assert_eq!(registry::by_code(model.code()), Some(model));
            assert!(model.has_separate_identity(), "{model:?}");
        }
        assert!(!ModelDriver::A3909.reads_ldac_state());
        assert!(!ModelDriver::A3926.reads_ldac_state());
        assert!(ModelDriver::A3930.reads_ldac_state());
        assert!(ModelDriver::A3951.reads_ldac_state());
    }

    #[test]
    fn state_bodies_do_not_select_a_family_model() {
        for state in [A3909_STATE, A3926_STATE, A3930_STATE, A3951_STATE] {
            assert_eq!(
                registry::identify_state(inbound_body(state, STATE_COMMAND)),
                Err(ModelError::UnknownModel)
            );
        }
    }

    #[test]
    fn keeps_the_capability_differences_of_the_family() {
        for (model, equalizer, ambient) in [
            (ModelDriver::A3909, true, false),
            (ModelDriver::A3926, true, false),
            (ModelDriver::A3930, true, true),
            (ModelDriver::A3951, true, true),
        ] {
            let capabilities = model.capabilities();
            assert_eq!(capabilities.equalizer_write, equalizer, "{model:?}");
            assert_eq!(capabilities.ambient_sound_mode_write, ambient, "{model:?}");
            assert!(!capabilities.positioned_sound_mode_write, "{model:?}");
            assert!(!capabilities.gaming_mode_write, "{model:?}");
            assert!(!capabilities.auto_power_off_write, "{model:?}");
            // Every family driver registers the legacy per-button setting; the
            // A3909 registration has no reset module. None of them reports the
            // single double-press configuration byte of the A3035/A3040 family.
            assert!(capabilities.button_configuration_write, "{model:?}");
            assert!(!capabilities.button_double_press_write, "{model:?}");
            assert_eq!(
                capabilities.button_reset,
                model != ModelDriver::A3909,
                "{model:?}"
            );
        }
        assert!(ModelDriver::A3930.supports_ambient_mode(SoundMode::Normal));
        assert!(ModelDriver::A3930.supports_ambient_mode(SoundMode::Transparency));
        assert!(!ModelDriver::A3930.supports_ambient_mode(SoundMode::NoiseCanceling));
        assert!(ModelDriver::A3951.supports_ambient_mode(SoundMode::NoiseCanceling));
        assert!(!ModelDriver::A3951.supports_ambient_mode(SoundMode::AirplaneMode));
        assert!(!ModelDriver::A3926.supports_ambient_mode(SoundMode::Normal));
    }

    #[test]
    fn reads_the_captured_a3909_state() {
        let body = inbound_body(A3909_STATE, STATE_COMMAND);
        assert_eq!(body.len(), 36);
        let state = ModelDriver::A3909
            .decode_confirmed_state(body)
            .expect("captured A3909 state");
        assert_eq!(state.model, ModelDriver::A3909);
        assert_eq!(state.battery.left, None);
        assert_eq!(state.battery.right, Some(100));
        // The captured preset id is outside the legacy table, so the legacy
        // parser derives the zero curve and the snapshot reports that curve on
        // both channels.
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(state.equalizer_left, state.equalizer);
        assert_eq!(state.equalizer_right, state.equalizer);
        // The captured A3909 state reports one earbud disconnected. The legacy
        // A3909 equalizer module has no TWS gate, so preset writes stay available.
        assert_eq!(state.tws_connected, Some(false));
        assert_eq!(state.sound_mode, None);
        assert_eq!(state.ldac, None);
        assert!(state.equalizer_write_available());

        let parsed_without_trailing_byte = &body[..35];
        assert!(
            ModelDriver::A3909
                .decode_confirmed_state(parsed_without_trailing_byte)
                .is_some()
        );
        assert!(
            ModelDriver::A3909
                .decode_confirmed_state(&body[..34])
                .is_none()
        );
        assert_eq!(
            ModelDriver::A3909.decode_state(&body[..34]),
            Err(ModelError::IncompleteState)
        );
        // A custom curve cannot be confirmed: the state does not carry the
        // curve, so only a preset from the legacy table is writable.
        assert_eq!(
            ModelDriver::A3909.equalizer_write(REQUESTED_CURVE, body),
            Err(ModelError::InvalidEqualizerWrite)
        );
        assert!(!ModelDriver::A3909.equalizer_is_writable(REQUESTED_CURVE));
    }

    /// Preset 1 (`Acoustic`) of the legacy A3909 table, in tenths of a decibel.
    const A3909_ACOUSTIC: EqualizerSetting = EqualizerSetting {
        preset_id: 1,
        volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, 0],
    };

    /// The legacy `set_equalizer` body for `A3909_ACOUSTIC`: the preset id, the
    /// two eight-band channels in the A3909 whole-decibel scale (`value + 12`).
    const A3909_ACOUSTIC_WRITE: &[u8] = &[
        0x01, 0x00, // preset
        0x10, 0x0d, 0x0e, 0x0e, 0x10, 0x10, 0x10, 0x0e, // first channel
        0x10, 0x0d, 0x0e, 0x0e, 0x10, 0x10, 0x10, 0x0e, // second channel
    ];

    #[test]
    fn writes_the_a3909_preset_equalizer() {
        let body = inbound_body(A3909_STATE, STATE_COMMAND);
        let write = ModelDriver::A3909
            .equalizer_write(A3909_ACOUSTIC, body)
            .expect("A3909 preset write");
        assert_eq!(write.command(), A3909_EQUALIZER_COMMAND);
        assert_eq!(write.body(), A3909_ACOUSTIC_WRITE);
        assert_eq!(
            ModelDriver::A3909.equalizer_expected_channels(A3909_ACOUSTIC),
            [Some(A3909_ACOUSTIC), Some(A3909_ACOUSTIC)]
        );
        assert!(ModelDriver::A3909.equalizer_is_writable(A3909_ACOUSTIC));

        // A state carrying a table preset reports the derived curve on both
        // channels, which is what a read-back of the preset write observes.
        let mut applied = body.to_vec();
        applied[6..8].copy_from_slice(&A3909_ACOUSTIC.preset_id.to_le_bytes());
        let state = ModelDriver::A3909
            .decode_confirmed_state(&applied)
            .expect("A3909 state with the written preset");
        assert_eq!(state.equalizer_left, Some(A3909_ACOUSTIC));
        assert_eq!(state.equalizer_right, Some(A3909_ACOUSTIC));
        assert!(state.equalizer_matches([Some(A3909_ACOUSTIC), Some(A3909_ACOUSTIC)]));

        // The zero curve is preset 0 (`SoundcoreSignature`) in the same table.
        let signature = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        let write = ModelDriver::A3909
            .equalizer_write(signature, body)
            .expect("A3909 signature write");
        assert_eq!(
            write.body(),
            &[
                0x00, 0x00, // preset
                0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, // first channel
                0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, 0x0c, // second channel
            ]
        );
    }

    #[test]
    fn reads_the_derived_a3926_state() {
        let body = inbound_body(A3926_STATE, STATE_COMMAND);
        assert_eq!(body.len(), 59);
        let state = ModelDriver::A3926
            .decode_confirmed_state(body)
            .expect("derived A3926 state");
        assert_eq!(state.battery.left, Some(60));
        assert_eq!(state.battery.right, Some(80));
        assert_eq!(state.sound_mode, None);
        let curve = Some(EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-60, -30, 0, 30, 60, -10, 10, 20, 0, 0],
        });
        assert_eq!(state.equalizer, curve);
        assert_eq!(state.equalizer_left, curve);
        assert_eq!(state.equalizer_right, curve);
        assert_eq!(state.tws_connected, Some(true));
        assert!(state.equalizer_write_available());
        for length in [58, 60] {
            let mut other = body.to_vec();
            other.resize(length, 0);
            assert!(
                ModelDriver::A3926.decode_confirmed_state(&other).is_none(),
                "accepted a {length}-byte body"
            );
        }
    }

    #[test]
    fn reads_the_derived_a3930_state_and_its_sound_mode_controls() {
        let body = inbound_body(A3930_STATE, STATE_COMMAND);
        assert_eq!(body.len(), 82);
        let state = ModelDriver::A3930
            .decode_confirmed_state(body)
            .expect("derived A3930 state");
        assert_eq!(state.battery.left, Some(80));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        let curve = Some(EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-120, -90, -60, -30, 0, 30, 60, 90, 0, 0],
        });
        assert_eq!(state.equalizer, curve);
        assert_eq!(state.equalizer_left, curve);
        assert_eq!(state.equalizer_right, curve);
        // The derived A3930 state reports both earbuds connected.
        assert_eq!(state.tws_connected, Some(true));
        assert!(state.equalizer_write_available());
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Transparency),
            Ok(vec![1, 0, 0, 0])
        );
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Normal),
            Ok(vec![2, 0, 0, 0])
        );
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::NoiseCanceling),
            Err(ModelError::InvalidSoundModeWrite)
        );
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );

        let mut with_optional_field = body.to_vec();
        with_optional_field.extend_from_slice(&[0x01, 0x02]);
        assert_eq!(with_optional_field.len(), 84);
        assert!(
            ModelDriver::A3930
                .decode_confirmed_state(&with_optional_field)
                .is_some()
        );
        for length in [81, 83, 85] {
            let mut other = body.to_vec();
            other.resize(length, 0);
            assert!(
                ModelDriver::A3930.decode_confirmed_state(&other).is_none(),
                "accepted a {length}-byte body"
            );
        }
    }

    #[test]
    fn reads_the_derived_a3951_state_and_its_sound_mode_controls() {
        let body = inbound_body(A3951_STATE, STATE_COMMAND);
        assert_eq!(body.len(), 84);
        let state = ModelDriver::A3951
            .decode_confirmed_state(body)
            .expect("derived A3951 state");
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(40));
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        let curve = Some(EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-100, -50, 0, 50, 100, -20, 20, 40, 0, 0],
        });
        assert_eq!(state.equalizer, curve);
        assert_eq!(state.equalizer_left, curve);
        assert_eq!(state.equalizer_right, curve);
        assert_eq!(state.tws_connected, Some(true));
        assert!(state.equalizer_write_available());
        // Body offsets 81-83 of the derived 84-byte layout: the side tone is
        // read-only while wearing detection and touch tone are the write
        // confirmation sources of `01 81` and `01 83`.
        assert_eq!(state.side_tone, Some(true));
        assert_eq!(state.wearing_detection, Some(true));
        assert_eq!(state.touch_tone, Some(false));
        assert_eq!(state.touch_tone_write(true), Ok([1]));
        assert_eq!(state.wearing_detection_write(false), Ok([0]));
        // The LDAC flag is saved from the separate `01 7F` read, not the bulk
        // state; once merged the state admits and confirms the `01 FF` write.
        assert_eq!(state.ldac_enabled(), None);
        let with_ldac = state.with_ldac(true);
        assert_eq!(with_ldac.ldac_enabled(), Some(true));
        assert_eq!(with_ldac.ldac_write(true), Ok([1]));
        assert_eq!(with_ldac.ldac_write(false), Ok([0]));
        assert!(with_ldac.ldac_write_available());
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::NoiseCanceling),
            Ok(vec![0, 0, 1, 0])
        );
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Transparency),
            Ok(vec![1, 0, 1, 0])
        );
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Normal),
            Ok(vec![2, 0, 1, 0])
        );

        for length in [86, 88] {
            let mut with_optional_fields = body.to_vec();
            with_optional_fields.resize(length, 0);
            assert!(
                ModelDriver::A3951
                    .decode_confirmed_state(&with_optional_fields)
                    .is_some(),
                "the optional fields are tolerated"
            );
        }
        for length in [83, 85, 87, 89] {
            let mut other = body.to_vec();
            other.resize(length, 0);
            assert!(
                ModelDriver::A3951.decode_confirmed_state(&other).is_none(),
                "accepted a {length}-byte body"
            );
        }
    }

    /// The A3951's own sound-mode registration offers noise canceling
    /// transport/outdoor/indoor/custom and transparency fully transparent/vocal.
    /// The `06 81` write echoes the sub-modes it does not change, so their bytes
    /// are never replaced by another model's encoding.
    #[test]
    fn keeps_the_a3951_sound_mode_sub_modes_from_its_own_registration() {
        let body = inbound_body(A3951_STATE, STATE_COMMAND);
        // The derived body reports noise canceling transport (0) and
        // transparency vocal mode (1).
        for (offset, value, expected_noise_canceling) in
            [(78usize, 1u8, 1u8), (78, 2, 2), (78, 3, 3)]
        {
            let mut body = body.to_vec();
            body[offset] = value;
            let state = ModelDriver::A3951
                .decode_confirmed_state(&body)
                .expect("derived A3951 state with a documented sub-mode");
            assert_eq!(
                state.ambient_sound_mode_write(SoundMode::NoiseCanceling),
                Ok(vec![0, expected_noise_canceling, 1, 0]),
                "noise canceling sub-mode {value}"
            );
        }
        let mut transparent = body.to_vec();
        transparent[79] = 0;
        let state = ModelDriver::A3951
            .decode_confirmed_state(&transparent)
            .expect("derived A3951 state with fully transparent mode");
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Transparency),
            Ok(vec![1, 0, 0, 0])
        );

        // Values outside the A3951 registration are never mapped to a known
        // sub-mode; the state is refused instead of confirming a write with it.
        for (offset, value) in [(77, 3), (77, u8::MAX), (78, 4), (79, 2)] {
            let mut body = body.to_vec();
            body[offset] = value;
            assert_eq!(
                ModelDriver::A3951.decode_state(&body),
                Err(ModelError::UnknownSoundMode),
                "byte {value} at {offset}"
            );
            assert!(ModelDriver::A3951.decode_confirmed_state(&body).is_none());
        }

        let state = ModelDriver::A3951
            .decode_confirmed_state(body)
            .expect("derived A3951 state");
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );

        // An unrecognized flag byte is not a confirmed value, so the flag write
        // is refused instead of confirming a value the state never reported.
        for offset in [82usize, 83] {
            let mut body = body.to_vec();
            body[offset] = 2;
            let state = ModelDriver::A3951
                .decode_confirmed_state(&body)
                .expect("the rest of the derived state is readable");
            assert_eq!(state.touch_tone_write(true), {
                if offset == 83 {
                    Err(ModelError::InvalidTouchToneWrite)
                } else {
                    Ok([1])
                }
            });
            assert_eq!(state.wearing_detection_write(true), {
                if offset == 82 {
                    Err(ModelError::InvalidWearingDetectionWrite)
                } else {
                    Ok([1])
                }
            });
            if offset == 83 {
                assert_eq!(state.touch_tone, None);
            } else {
                assert_eq!(state.wearing_detection, None);
            }
        }
    }

    /// The A3951 writes LDAC with `01 FF` and confirms it with the dedicated
    /// `01 7F` read; the TWS gate makes the flag read-only with one earbud.
    #[test]
    fn writes_the_a3951_ldac_flag_with_the_targeted_confirmation() {
        let body = inbound_body(A3951_STATE, STATE_COMMAND);
        let state = ModelDriver::A3951
            .decode_confirmed_state(body)
            .expect("derived A3951 state")
            .with_ldac(false);
        assert_eq!(state.ldac_enabled(), Some(false));
        assert!(state.ldac_write_available());
        assert_eq!(state.ldac_write(true), Ok([1]));
        assert_eq!(state.ldac_write(false), Ok([0]));

        let mut disconnected = body.to_vec();
        disconnected[1] = 0; // the documented TWS connected flag
        let state = ModelDriver::A3951
            .decode_confirmed_state(&disconnected)
            .expect("derived disconnected A3951 state")
            .with_ldac(false);
        assert!(
            !state.ldac_write_available(),
            "LDAC is read-only with one earbud"
        );
        assert_eq!(
            ModelDriver::A3930
                .decode_confirmed_state(body)
                .expect("derived A3930 state")
                .with_ldac(true)
                .ldac_write(true),
            Err(ModelError::InvalidLdacWrite),
            "the A3930 driver reads LDAC but registers no write"
        );
    }

    #[test]
    fn rejects_unrecognized_sound_mode_bytes_in_a_confirmed_state() {
        for (offset, value) in [(77, 3), (77, u8::MAX), (78, 4), (79, 2)] {
            let mut body = inbound_body(A3930_STATE, STATE_COMMAND).to_vec();
            body[offset] = value;
            assert_eq!(
                ModelDriver::A3930.decode_state(&body),
                Err(ModelError::UnknownSoundMode),
                "byte {value} at {offset}"
            );
            assert!(ModelDriver::A3930.decode_confirmed_state(&body).is_none());
        }
    }

    #[test]
    fn gates_the_family_equalizer_on_the_tws_status() {
        for (model, body) in [
            (ModelDriver::A3926, inbound_body(A3926_STATE, STATE_COMMAND)),
            (ModelDriver::A3930, inbound_body(A3930_STATE, STATE_COMMAND)),
            (ModelDriver::A3951, inbound_body(A3951_STATE, STATE_COMMAND)),
        ] {
            let connected = with_tws(body, true);
            let state = model
                .decode_confirmed_state(&connected)
                .expect("connected family state");
            assert_eq!(state.tws_connected, Some(true), "{model:?}");
            assert!(state.equalizer_write_available(), "{model:?}");

            let disconnected = with_tws(body, false);
            let state = model
                .decode_confirmed_state(&disconnected)
                .expect("disconnected family state");
            assert_eq!(state.tws_connected, Some(false), "{model:?}");
            assert!(!state.equalizer_write_available(), "{model:?}");

            // An unrecognized status byte stays unconfirmed and closes the gate.
            let mut unknown = body.to_vec();
            unknown[1] = 2;
            let state = model
                .decode_confirmed_state(&unknown)
                .expect("family state with an unknown TWS flag");
            assert_eq!(state.tws_connected, None, "{model:?}");
            assert!(!state.equalizer_write_available(), "{model:?}");
        }

        // An absent second channel cannot confirm a two-channel write.
        let mut absent = with_tws(inbound_body(A3926_STATE, STATE_COMMAND), true);
        absent[16..24].fill(0xff);
        let state = ModelDriver::A3926
            .decode_confirmed_state(&absent)
            .expect("state with an absent second channel");
        assert_eq!(state.equalizer_left, state.equalizer);
        assert_eq!(state.equalizer_right, None);
        assert!(!state.equalizer_write_available());
    }

    #[test]
    fn reports_the_two_equalizer_channels_separately() {
        let mut body = inbound_body(A3926_STATE, STATE_COMMAND).to_vec();
        // One band block starts with the absent marker: only the first channel
        // reports a curve.
        body[16..24].fill(0x78);
        let state = ModelDriver::A3926
            .decode_confirmed_state(&body)
            .expect("state with separate channels");
        let left = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-60, -30, 0, 30, 60, -10, 10, 20, 0, 0],
        };
        let right = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [0; 10],
        };
        assert_eq!(state.equalizer_left, Some(left));
        assert_eq!(state.equalizer_right, Some(right));
        assert_eq!(state.equalizer, Some(left));
        assert!(state.equalizer_matches([Some(left), Some(right)]));
        assert!(
            !state.equalizer_matches([Some(left), Some(left)]),
            "a first-channel-only match must not confirm the write"
        );
    }

    #[test]
    fn reads_the_identity_firmware_versions() {
        for (identity, left, right, model) in [
            (A3909_IDENTITY, "01.28", "01.28", ModelDriver::A3909),
            (A3926_IDENTITY, "01.60", "01.60", ModelDriver::A3926),
            (A3930_IDENTITY, "01.70", "01.70", ModelDriver::A3930),
            (A3951_IDENTITY, "01.80", "01.80", ModelDriver::A3951),
        ] {
            let firmware = decode_identity_firmware(inbound_body(identity, IDENTITY_COMMAND))
                .expect("identity firmware");
            assert_eq!(
                firmware.left.map(|version| version.to_string()),
                Some(left.to_owned()),
                "{model:?}"
            );
            assert_eq!(
                firmware.right.map(|version| version.to_string()),
                Some(right.to_owned()),
                "{model:?}"
            );

            let state = model
                .decode_confirmed_state(match model {
                    ModelDriver::A3909 => inbound_body(A3909_STATE, STATE_COMMAND),
                    ModelDriver::A3926 => inbound_body(A3926_STATE, STATE_COMMAND),
                    ModelDriver::A3930 => inbound_body(A3930_STATE, STATE_COMMAND),
                    ModelDriver::A3951 => inbound_body(A3951_STATE, STATE_COMMAND),
                    _ => unreachable!("the family is exhaustive here"),
                })
                .expect("family state");
            let state = state.with_identity_firmware(firmware);
            assert_eq!(
                state.firmware_left.map(|version| version.to_string()),
                Some(left.to_owned())
            );
            assert_eq!(
                state.firmware_right.map(|version| version.to_string()),
                Some(right.to_owned())
            );
        }
    }

    #[test]
    fn rejects_an_identity_without_firmware_or_with_a_wrong_length() {
        let mut absent = [0u8; 26];
        absent[10..26].copy_from_slice(b"3909TEST00000000");
        assert_eq!(
            decode_identity_firmware(&absent),
            Err(ModelError::InvalidIdentity)
        );
        let mut invalid = [0u8; 26];
        invalid[0..5].copy_from_slice(b"01.28");
        invalid[5..10].copy_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xfe]);
        invalid[10..26].copy_from_slice(b"3909TEST00000000");
        assert_eq!(
            decode_identity_firmware(&invalid),
            Err(ModelError::InvalidFirmware)
        );
        invalid[0..5].copy_from_slice(&[0; 5]);
        invalid[5..10].copy_from_slice(&[0xff; 5]);
        assert_eq!(
            decode_identity_firmware(&invalid),
            Err(ModelError::InvalidIdentity)
        );
        assert_eq!(
            decode_identity_firmware(&b"01.28"[..5]),
            Err(ModelError::InvalidIdentity)
        );
    }

    #[test]
    fn reads_the_targeted_ldac_state() {
        assert_eq!(
            decode_ldac_state(inbound_body(A3930_LDAC, LDAC_STATE_COMMAND)),
            Ok(false)
        );
        assert_eq!(
            decode_ldac_state(inbound_body(A3951_LDAC, LDAC_STATE_COMMAND)),
            Ok(true)
        );
        for invalid in [&[][..], &[2][..], &[1, 0][..]] {
            assert_eq!(
                decode_ldac_state(invalid),
                Err(ModelError::InvalidLdacState)
            );
        }
    }

    #[test]
    fn writes_the_basic_hear_id_equalizer_body() {
        let state = inbound_body(A3926_STATE, STATE_COMMAND);
        let write = ModelDriver::A3926
            .equalizer_write(REQUESTED_CURVE, state)
            .expect("basic hear-id write");
        assert_eq!(write.command(), EQUALIZER_COMMAND);
        assert_eq!(
            write.body(),
            &[
                0xfe, 0xfe, // preset
                0x00, 0x00, // default favorite music genre
                0x3c, 0x5a, 0x78, 0x96, 0xb4, 0x6e, 0x82, 0x8c, // first channel
                0x3c, 0x5a, 0x78, 0x96, 0xb4, 0x6e, 0x82, 0x8c, // second channel
                0x01, 0x02, 0x00, // gender, age range, unknown
                0x00, 0x3c, 0x78, 0xb4, 0xf0, 0xfe, 0x6c, 0x84, // hear-id volume channel 1
                0x79, 0x7a, 0x7b, 0x7c, 0x7d, 0x7e, 0x7f, 0x80, // hear-id volume channel 2
                0x00, 0x00, 0x00, 0x00, // measurement time
                0x00, // hear-id type
                0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, // custom channel 1
                0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, // custom channel 2
                0x72, 0x77, 0x78, 0x78, 0x81, 0x72, 0x7a, 0x7a, // active curve
                0x72, 0x77, 0x78, 0x78, 0x81, 0x72, 0x7a, 0x7a,
            ]
        );
        assert_eq!(write.body().len(), 76);
        assert_eq!(&write.body()[60..68], &REQUESTED_DRC);
    }

    #[test]
    fn writes_the_custom_hear_id_equalizer_body_from_the_derived_states() {
        for (
            model,
            state,
            expected_gender,
            expected_age,
            expected_genre,
            expected_type,
            volume_first_byte,
        ) in [
            (
                ModelDriver::A3930,
                inbound_body(A3930_STATE, STATE_COMMAND),
                1u8,
                2u8,
                3u8,
                2u8,
                0x46u8,
            ),
            (
                ModelDriver::A3951,
                inbound_body(A3951_STATE, STATE_COMMAND),
                2,
                3,
                2,
                1,
                0x3c,
            ),
        ] {
            let write = model
                .equalizer_write(REQUESTED_CURVE, state)
                .expect("custom hear-id write");
            assert_eq!(write.command(), EQUALIZER_COMMAND);
            assert_eq!(write.body().len(), 76);
            assert_eq!(&write.body()[0..2], &[0xfe, 0xfe]);
            assert_eq!(&write.body()[2..4], &[expected_genre, 0x00]);
            assert_eq!(
                &write.body()[4..20],
                &[
                    0x3c, 0x5a, 0x78, 0x96, 0xb4, 0x6e, 0x82, 0x8c, 0x3c, 0x5a, 0x78, 0x96, 0xb4,
                    0x6e, 0x82, 0x8c,
                ][..]
            );
            assert_eq!(
                &write.body()[20..23],
                &[expected_gender, expected_age, 0x00]
            );
            assert_eq!(write.body()[23], volume_first_byte);
            assert_eq!(write.body()[39], 0x01, "the measurement time starts here");
            assert_eq!(&write.body()[39..43], &[0x01, 0x02, 0x03, 0x04]);
            assert_eq!(&write.body()[43], &expected_type);
            assert_eq!(&write.body()[60..], &REQUESTED_DRC[..].repeat(2)[..]);
        }
    }

    #[test]
    fn reproduces_the_legacy_golden_equalizer_body() {
        // The legacy golden frame with the genre byte the state can carry.
        for model in [ModelDriver::A3930, ModelDriver::A3951] {
            let fixture = match model {
                ModelDriver::A3930 => inbound_body(A3930_STATE, STATE_COMMAND),
                ModelDriver::A3951 => inbound_body(A3951_STATE, STATE_COMMAND),
                _ => unreachable!(),
            };
            let mut state = fixture.to_vec();
            state[24] = 1; // gender
            state[25] = 2; // age range, so the hear-id block is written
            state[26] = 0; // hear-id disabled in the state
            state[27..43].copy_from_slice(&GOLDEN_VOLUME);
            state[43..47].copy_from_slice(&GOLDEN_TIME);
            state[47] = 1; // hear-id type custom
            state[48] = 0xfe; // favorite music genre, one state byte
            state[49..65].copy_from_slice(&GOLDEN_CUSTOM);

            let write = model
                .equalizer_write(GOLDEN_CURVE, &state)
                .expect("golden hear-id write");
            assert_eq!(write.command(), EQUALIZER_COMMAND);
            assert_eq!(
                write.body(),
                &GOLDEN_BODY,
                "the legacy golden frame for {model:?}"
            );
            assert_eq!(&write.body()[60..68], &GOLDEN_DRC);
        }
    }

    #[test]
    fn writes_the_no_hear_id_equalizer_body_from_an_absent_age_range() {
        let fixture = inbound_body(A3926_STATE, STATE_COMMAND).to_vec();
        let mut state = fixture;
        state[25] = u8::MAX;
        let requested = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        let write = ModelDriver::A3926
            .equalizer_write(requested, &state)
            .expect("no hear-id write");
        assert_eq!(write.command(), EQUALIZER_WITHOUT_HEAR_ID_COMMAND);
        assert_eq!(write.body(), &GOLDEN_NO_HEAR_ID_BODY);
    }

    /// The legacy `SetEqualizerAndCustomHearId` output for a zero curve and an
    /// absent hear-id block, which the shared builder emits as `03 86`.
    const GOLDEN_NO_HEAR_ID_BODY: [u8; 74] = [
        0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
        0x78, 0x78, 0x78, 0xff, 0xff, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x78, 0x78,
        0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
    ];

    #[test]
    fn writes_the_no_hear_id_variant_of_the_custom_hear_id_models() {
        // The legacy builder keeps the state's hear-id type byte and replaces both
        // hear-id blocks with absent markers when the age range is absent.
        for (model, fixture, hear_id_type) in [
            (
                ModelDriver::A3930,
                inbound_body(A3930_STATE, STATE_COMMAND),
                0x02,
            ),
            (
                ModelDriver::A3951,
                inbound_body(A3951_STATE, STATE_COMMAND),
                0x01,
            ),
        ] {
            let mut state = fixture.to_vec();
            state[6..8].copy_from_slice(&0u16.to_le_bytes());
            state[8..24].fill(0x78);
            state[25] = u8::MAX;
            let requested = EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0; 10],
            };
            let write = model
                .equalizer_write(requested, &state)
                .expect("custom no hear-id write");
            assert_eq!(write.command(), EQUALIZER_WITHOUT_HEAR_ID_COMMAND);
            let mut expected = GOLDEN_NO_HEAR_ID_BODY;
            expected[41] = hear_id_type;
            assert_eq!(write.body(), &expected, "{model:?}");
        }
    }

    /// The legacy `04 81` and `04 82` commands of the shared button module.
    #[test]
    fn reads_the_button_configuration_of_each_family_state() {
        assert_eq!(BUTTON_CONFIGURATION_COMMAND, [0x04, 0x81]);
        assert_eq!(BUTTON_RESET_COMMAND, [0x04, 0x82]);
        assert_eq!(BUTTON_COUNT, 6);

        // The A3909 registration lists four single-action entries in the legacy
        // order: left double, left long, right double and right long. It has no
        // enabled flag and no single-press entries.
        let body = inbound_body(A3909_STATE, STATE_COMMAND);
        let state = ModelDriver::A3909
            .decode_confirmed_state(body)
            .expect("captured A3909 state");
        let buttons = state.buttons.expect("A3909 reports its buttons");
        for (button, gesture, action) in [
            (Button::Left, Gesture::Double, 2),
            (Button::Left, Gesture::Long, 1),
            (Button::Right, Gesture::Double, 3),
            (Button::Right, Gesture::Long, 0),
        ] {
            let status = buttons
                .status(button, gesture)
                .unwrap_or_else(|| panic!("{button:?} {gesture:?} entry"));
            assert_eq!(status.enabled(), Some(true), "{button:?} {gesture:?}");
            assert_eq!(status.action(true), action, "{button:?} {gesture:?}");
            assert_eq!(status.action(false), action, "{button:?} {gesture:?}");
        }
        assert!(buttons.status(Button::Left, Gesture::Single).is_none());
        assert!(buttons.status(Button::Right, Gesture::Single).is_none());

        // The six-entry states carry the enabled flag and the shared press order
        // (double, long and single for each side). The derived fixtures report
        // every button enabled with the first legacy action.
        for (model, fixture) in [
            (ModelDriver::A3926, A3926_STATE),
            (ModelDriver::A3930, A3930_STATE),
            (ModelDriver::A3951, A3951_STATE),
        ] {
            let state = model
                .decode_confirmed_state(inbound_body(fixture, STATE_COMMAND))
                .unwrap_or_else(|| panic!("{model:?} state"));
            let buttons = state.buttons.unwrap_or_else(|| panic!("{model:?} buttons"));
            for button in [Button::Left, Button::Right] {
                for gesture in [Gesture::Single, Gesture::Double, Gesture::Long] {
                    let status = buttons
                        .status(button, gesture)
                        .unwrap_or_else(|| panic!("{model:?} {button:?} {gesture:?}"));
                    assert_eq!(
                        status.enabled(),
                        Some(true),
                        "{model:?} {button:?} {gesture:?}"
                    );
                    assert_eq!(status.action(true), 0, "{model:?} {button:?} {gesture:?}");
                }
            }
        }
    }

    /// The legacy `SetButtonConfiguration` body is
    /// `[side, button_id, action_id]`; double and long presses of the six-entry
    /// models pack the action into the half the TWS status selects.
    #[test]
    fn writes_button_actions_with_the_legacy_side_button_id_and_action() {
        let body = inbound_body(A3909_STATE, STATE_COMMAND);
        let state = ModelDriver::A3909
            .decode_confirmed_state(body)
            .expect("captured A3909 state");
        for (button, gesture, action, wire) in [
            (Button::Left, Gesture::Double, 2u8, [0u8, 0, 2]),
            (Button::Left, Gesture::Long, 1, [0, 1, 1]),
            (Button::Right, Gesture::Double, 3, [1, 0, 3]),
            (Button::Right, Gesture::Long, 5, [1, 1, 5]),
        ] {
            let write = state
                .button_write(button, gesture, action)
                .expect("A3909 one-byte action write");
            assert_eq!(write.body(), wire, "{button:?} {gesture:?}");
            let expected = write.expected();
            assert_eq!(expected.button(), button);
            assert_eq!(expected.gesture(), gesture);
            assert_eq!(expected.tws_connected(), None);
            assert_eq!(expected.action(), action);
            // The A3909 entries carry no enabled flag; the action byte alone
            // confirms the write.
            assert_eq!(expected.enabled(), None);
            assert_eq!(write.enabled(), None);
        }
        assert_eq!(
            state.button_write(Button::Left, Gesture::Single, 2),
            Err(ModelError::InvalidButtonWrite),
            "the A3909 registration has no single-press setting"
        );
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, 4),
            Err(ModelError::InvalidButtonWrite),
            "the A3909 action table omits the ambient-sound-mode id"
        );

        for (model, fixture) in [
            (ModelDriver::A3926, A3926_STATE),
            (ModelDriver::A3930, A3930_STATE),
            (ModelDriver::A3951, A3951_STATE),
        ] {
            let state = model
                .decode_confirmed_state(inbound_body(fixture, STATE_COMMAND))
                .unwrap_or_else(|| panic!("{model:?} state"));
            // The fixture reports a connected pair and action zero in both halves.
            for (button, gesture, action, wire) in [
                (Button::Left, Gesture::Double, 3u8, [0u8, 0, 3]),
                (Button::Left, Gesture::Long, 2, [0, 1, 2]),
                (Button::Right, Gesture::Double, 3, [1, 0, 3]),
                (Button::Right, Gesture::Long, 6, [1, 1, 6]),
                // The single presses carry one action id instead of the halves.
                (Button::Left, Gesture::Single, 5, [0, 2, 5]),
                (Button::Right, Gesture::Single, 6, [1, 2, 6]),
            ] {
                let write = state
                    .button_write(button, gesture, action)
                    .unwrap_or_else(|error| panic!("{model:?} {button:?} {gesture:?}: {error}"));
                assert_eq!(write.body(), wire, "{model:?} {button:?} {gesture:?}");
                let expected_tws = model.button_packs_action_halves(gesture).then_some(true);
                assert_eq!(write.expected().tws_connected(), expected_tws);
                assert_eq!(write.expected().action(), action);
                // The fixture reports every button enabled, so the action frame
                // is the whole write and the read-back must keep the flag on.
                assert_eq!(write.enabled(), None, "{model:?} {button:?} {gesture:?}");
                assert_eq!(write.expected().enabled(), Some(true));
            }
        }

        // The legacy action tables differ per registration.
        assert!(ModelDriver::A3909.button_action_supported(5));
        assert!(!ModelDriver::A3909.button_action_supported(4));
        assert!(ModelDriver::A3926.button_action_supported(4));
        assert!(ModelDriver::A3951.button_action_supported(4));
        assert!(ModelDriver::A3930.button_action_supported(6));
        assert!(!ModelDriver::A3930.button_action_supported(4));
    }

    /// The legacy state modifier replaces only the half of the action byte the
    /// reported TWS status selects, so the write keeps the neighbouring half.
    #[test]
    fn a_button_write_keeps_the_neighbouring_tws_half() {
        let body = inbound_body(A3926_STATE, STATE_COMMAND).to_vec();
        // Left double press: connected (low) half 5, disconnected (high) half 3.
        let mut with_halves = body.clone();
        with_halves[48] = 0x35;
        let connected = ModelDriver::A3926
            .decode_confirmed_state(&with_halves)
            .expect("A3926 state");
        assert_eq!(
            connected
                .button_write(Button::Left, Gesture::Double, 3)
                .expect("connected half write")
                .body(),
            [0, 0, 0x33]
        );

        let mut split = with_halves.clone();
        split[1] = 0; // the documented TWS connected flag
        let disconnected = ModelDriver::A3926
            .decode_confirmed_state(&split)
            .expect("A3926 split state");
        assert_eq!(
            disconnected
                .button_write(Button::Left, Gesture::Double, 3)
                .expect("disconnected half write")
                .body(),
            [0, 0, 0x35]
        );
        assert_eq!(
            disconnected
                .button_write(Button::Left, Gesture::Double, 1)
                .expect("disconnected half write")
                .body(),
            [0, 0, 0x15]
        );
    }

    /// A read-back confirms the half selected when the write was built, not the
    /// half its own TWS status would select.
    #[test]
    fn a_button_write_expectation_follows_the_write_time_tws_status() {
        let body = inbound_body(A3926_STATE, STATE_COMMAND).to_vec();
        let mut with_halves = body.clone();
        with_halves[48] = 0x35; // connected 5, disconnected 3
        let state = ModelDriver::A3926
            .decode_confirmed_state(&with_halves)
            .expect("A3926 state");
        let expected = state
            .button_write(Button::Left, Gesture::Double, 1)
            .expect("connected half write")
            .expected();
        assert_eq!(expected.tws_connected(), Some(true));
        assert_eq!(expected.action(), 1);
        assert_eq!(expected.observed_action(state), Some(5));
        assert!(!state.button_write_matches(expected));

        // The device ignored the write and the earbuds separated: the requested
        // id appears only in the disconnected half, which must not stand in.
        let mut ignored = with_halves.clone();
        ignored[1] = 0;
        ignored[48] = 0x15; // connected 5, disconnected 1
        let ignored = ModelDriver::A3926
            .decode_confirmed_state(&ignored)
            .expect("A3926 state");
        assert_eq!(ignored.tws_connected, Some(false));
        assert!(!ignored.button_write_matches(expected));
        // The changed half is asserted even when the read-back changed the TWS
        // status: here the connected half still reports the requested id.
        let mut changed_tws = with_halves.clone();
        changed_tws[1] = 0;
        changed_tws[48] = 0x31;
        let changed_tws = ModelDriver::A3926
            .decode_confirmed_state(&changed_tws)
            .expect("A3926 state");
        assert!(changed_tws.button_write_matches(expected));

        // A button that became disabled does not confirm the action write.
        let mut disabled = with_halves.clone();
        disabled[47] = 0;
        let disabled = ModelDriver::A3926
            .decode_confirmed_state(&disabled)
            .expect("A3926 state");
        assert!(!disabled.button_write_matches(expected));
    }

    /// Enabling a disabled button is the legacy two-frame sequence: the action
    /// frame, then the `04 83` enabled flag. A read-back must report both.
    #[test]
    fn enables_a_disabled_button_with_the_legacy_enabled_frame() {
        let body = inbound_body(A3926_STATE, STATE_COMMAND).to_vec();
        let mut disabled = body.clone();
        disabled[47] = 0; // the left double-press enabled flag
        let state = ModelDriver::A3926
            .decode_confirmed_state(&disabled)
            .expect("A3926 state");
        assert_eq!(
            state
                .buttons
                .expect("buttons")
                .status(Button::Left, Gesture::Double)
                .expect("entry")
                .enabled(),
            Some(false)
        );
        let write = state
            .button_write(Button::Left, Gesture::Double, 2)
            .expect("the enabled frame completes the write");
        // The fixture reports a connected pair and action zero in both halves.
        assert_eq!(write.body(), [0, 0, 2]);
        let enabled = write.enabled().expect("the enabled flag changes");
        assert_eq!(enabled, [0, 0, 1]);
        let expected = write.expected();
        assert_eq!(expected.enabled(), Some(true));
        assert_eq!(expected.action(), 2);
        assert_eq!(expected.tws_connected(), Some(true));

        // The read-back after both frames reports the action and the flag.
        let mut applied = disabled.clone();
        applied[47] = 1;
        applied[48] = 2;
        let applied = ModelDriver::A3926
            .decode_confirmed_state(&applied)
            .expect("A3926 applied state");
        assert!(applied.button_write_matches(expected));
        // An action frame alone, or an action with the flag left off, does not.
        let action_only = ModelDriver::A3926
            .decode_confirmed_state(&{
                let mut body = disabled.clone();
                body[48] = 2;
                body
            })
            .expect("A3926 action-only state");
        assert!(!action_only.button_write_matches(expected));
        let flag_only = ModelDriver::A3926
            .decode_confirmed_state(&{
                let mut body = disabled.clone();
                body[47] = 1;
                body
            })
            .expect("A3926 flag-only state");
        assert!(!flag_only.button_write_matches(expected));

        // Disabling through the enabled frame also changes the other side of the
        // press kind in the legacy registration, so one command refuses it.
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, None),
            Err(ModelError::ButtonUnavailable)
        );

        // An enabled flag outside `0` and `1` decodes as unknown.
        let mut unknown = body.clone();
        unknown[47] = 2;
        let state = ModelDriver::A3926
            .decode_confirmed_state(&unknown)
            .expect("A3926 state");
        assert!(state.buttons.is_none());
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, 2),
            Err(ModelError::ButtonUnavailable)
        );

        // Without a recognized TWS status the packed half cannot be selected.
        let mut no_tws = body.clone();
        no_tws[1] = 2;
        let state = ModelDriver::A3926
            .decode_confirmed_state(&no_tws)
            .expect("A3926 state");
        assert_eq!(state.tws_connected, None);
        assert_eq!(
            state.button_write(Button::Left, Gesture::Double, 2),
            Err(ModelError::ButtonUnavailable)
        );

        // The A3909 entries store one action id, so they need no TWS status and
        // no separate enabled frame.
        let mut a3909 = inbound_body(A3909_STATE, STATE_COMMAND).to_vec();
        a3909[1] = 2;
        let state = ModelDriver::A3909
            .decode_confirmed_state(&a3909)
            .expect("A3909 state");
        assert!(state.tws_connected.is_none());
        let write = state
            .button_write(Button::Left, Gesture::Double, 2)
            .expect("the one-byte entry needs no TWS status");
        assert_eq!(write.body(), [0, 0, 2]);
        assert_eq!(write.enabled(), None);

        // The A3909 encoded the disabled button as the sentinel action, and the
        // legacy handler re-enables it with the same one-byte write.
        let mut disabled_sentinel = inbound_body(A3909_STATE, STATE_COMMAND).to_vec();
        disabled_sentinel[31] = 0x0F;
        let state = ModelDriver::A3909
            .decode_confirmed_state(&disabled_sentinel)
            .expect("A3909 state");
        assert_eq!(
            state
                .buttons
                .expect("buttons")
                .status(Button::Left, Gesture::Double)
                .expect("entry")
                .enabled(),
            Some(false)
        );
        let write = state
            .button_write(Button::Left, Gesture::Double, 2)
            .expect("one-byte re-enable");
        assert_eq!(write.body(), [0, 0, 2]);
        assert_eq!(write.enabled(), None);
    }

    /// Only the A3926, A3930 and A3951 registrations add the reset module.
    #[test]
    fn resets_only_the_models_that_register_the_button_reset() {
        for (model, fixture) in [
            (ModelDriver::A3926, A3926_STATE),
            (ModelDriver::A3930, A3930_STATE),
            (ModelDriver::A3951, A3951_STATE),
        ] {
            let state = model
                .decode_confirmed_state(inbound_body(fixture, STATE_COMMAND))
                .unwrap_or_else(|| panic!("{model:?} state"));
            assert_eq!(state.button_reset(), Ok(()), "{model:?}");
        }
        let state = ModelDriver::A3909
            .decode_confirmed_state(inbound_body(A3909_STATE, STATE_COMMAND))
            .expect("A3909 state");
        assert_eq!(state.button_reset(), Err(ModelError::InvalidButtonReset));
    }

    /// The basic and custom hear-id variants write the fields the legacy builders
    /// write, and the A3909 registration writes only its preset equalizer.
    #[test]
    fn the_hear_id_write_variants_follow_the_legacy_registrations() {
        let a3926 = inbound_body(A3926_STATE, STATE_COMMAND).to_vec();
        let basic = ModelDriver::A3926
            .equalizer_write(REQUESTED_CURVE, &a3926)
            .expect("basic hear-id write");
        assert_eq!(basic.command(), EQUALIZER_COMMAND);
        // The basic builder writes the default genre and hear-id type and the
        // absent custom block; the state's basic enable byte is not part of the
        // `03 87` body.
        assert_eq!(&basic.body()[2..4], &[0, 0]);
        assert_eq!(basic.body()[43], 0);
        assert_eq!(&basic.body()[44..60], &[0xFF; 16]);
        let mut basic_disabled = a3926.clone();
        basic_disabled[26] = 0;
        assert_eq!(
            ModelDriver::A3926
                .equalizer_write(REQUESTED_CURVE, &basic_disabled)
                .expect("basic hear-id write")
                .body(),
            basic.body()
        );

        for (model, fixture) in [
            (ModelDriver::A3930, A3930_STATE),
            (ModelDriver::A3951, A3951_STATE),
        ] {
            let body = inbound_body(fixture, STATE_COMMAND).to_vec();
            let first = model
                .equalizer_write(REQUESTED_CURVE, &body)
                .unwrap_or_else(|error| panic!("{model:?}: {error}"));
            assert_eq!(first.command(), EQUALIZER_COMMAND, "{model:?}");
            let mut changed = body.clone();
            changed[47] = 1; // hear-id type
            changed[48] = 0x0e; // favorite music genre, one state byte
            changed[49] = 0x2a; // first custom channel byte
            let second = model
                .equalizer_write(REQUESTED_CURVE, &changed)
                .unwrap_or_else(|error| panic!("{model:?}: {error}"));
            assert_eq!(second.body()[43], 1, "{model:?}");
            assert_eq!(&second.body()[2..4], &[0x0e, 0x00], "{model:?}");
            assert_eq!(second.body()[44], 0x2a, "{model:?}");
            assert_ne!(first.body(), second.body(), "{model:?}");
            // The write does not consume the state's custom hear-id enable byte.
            let mut disabled = body.clone();
            disabled[26] = 0;
            assert_eq!(
                model
                    .equalizer_write(REQUESTED_CURVE, &disabled)
                    .expect("custom hear-id write")
                    .body(),
                first.body(),
                "{model:?}"
            );
        }

        // A3909 registers no hear-id setting: its write is the preset-only
        // `02 81` body, which does not consume the captured hear-id fields.
        let body = inbound_body(A3909_STATE, STATE_COMMAND).to_vec();
        let write = ModelDriver::A3909
            .equalizer_write(A3909_ACOUSTIC, &body)
            .expect("A3909 preset write");
        assert_eq!(write.command(), A3909_EQUALIZER_COMMAND);
        let mut changed = body;
        changed[10..31].fill(0x7f);
        assert_eq!(
            ModelDriver::A3909
                .equalizer_write(A3909_ACOUSTIC, &changed)
                .expect("A3909 preset write")
                .body(),
            write.body()
        );
    }

    /// The custom A3909 curve stays a blocker: the state carries only the preset
    /// id, so different custom curves report the same snapshot and a read-back
    /// cannot confirm either write.
    #[test]
    fn the_a3909_custom_curve_stays_a_documented_blocker() {
        let body = inbound_body(A3909_STATE, STATE_COMMAND);
        // The captured body is 36 bytes: 35 parsed bytes plus one unread trailing
        // byte. There is no sixteen-byte band block a custom curve could echo.
        assert_eq!(body.len(), 36);
        let state = ModelDriver::A3909
            .decode_confirmed_state(body)
            .expect("captured A3909 state");
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        let first = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-60, -30, 0, 30, 60, -10, 10, 20, 0, 0],
        };
        let second = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, 30, 0, -30, -60, 10, -10, -20, 0, 0],
        };
        for setting in [first, second] {
            assert_eq!(
                ModelDriver::A3909.equalizer_write(setting, body),
                Err(ModelError::InvalidEqualizerWrite)
            );
            assert!(!ModelDriver::A3909.equalizer_is_writable(setting));
        }
    }

    #[test]
    fn rejects_curves_that_do_not_fit_the_family_write() {
        let state = inbound_body(A3930_STATE, STATE_COMMAND);
        let mut beyond_the_range = REQUESTED_CURVE;
        beyond_the_range.volume_adjustments[9] = 1;
        for model in [ModelDriver::A3926, ModelDriver::A3930, ModelDriver::A3951] {
            let fixture = match model {
                ModelDriver::A3926 => inbound_body(A3926_STATE, STATE_COMMAND),
                ModelDriver::A3930 => state,
                ModelDriver::A3951 => inbound_body(A3951_STATE, STATE_COMMAND),
                _ => unreachable!(),
            };
            assert_eq!(
                model.equalizer_write(beyond_the_range, fixture),
                Err(ModelError::InvalidEqualizerWrite),
                "{model:?}"
            );
            let mut invalid_gain = REQUESTED_CURVE;
            invalid_gain.volume_adjustments[0] = 135;
            assert_eq!(
                model.equalizer_write(invalid_gain, fixture),
                Err(ModelError::InvalidEqualizerWrite),
                "{model:?}"
            );
            assert_eq!(
                model.equalizer_write(REQUESTED_CURVE, &fixture[..10]),
                Err(ModelError::IncompleteState),
                "{model:?}"
            );
        }
        assert_eq!(
            ModelDriver::A3949.equalizer_write(REQUESTED_CURVE, state),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    /// Returns the state body with the documented TWS connected flag replaced.
    ///
    /// The fixture bodies are derived from the legacy layout, so the flag at
    /// body offset 1 is the documented place to describe the other TWS state.
    fn with_tws(body: &[u8], connected: bool) -> Vec<u8> {
        let mut body = body.to_vec();
        body[1] = u8::from(connected);
        body
    }

    fn inbound_body(fixture: &[u8], command: [u8; 2]) -> &[u8] {
        assert_eq!(fixture[0..2], [0x09, 0xff], "inbound prefix");
        assert_eq!(fixture[5..7], command, "command");
        assert_eq!(
            usize::from(u16::from_le_bytes([fixture[7], fixture[8]])),
            fixture.len(),
            "declared length"
        );
        assert_eq!(
            *fixture.last().expect("checksum"),
            fixture[..fixture.len() - 1]
                .iter()
                .fold(0u8, |sum, byte| sum.wrapping_add(*byte)),
            "additive checksum"
        );
        &fixture[9..fixture.len() - 1]
    }
}
