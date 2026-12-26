#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3944_BUTTONS, A3944_EQUALIZER_BANDS, A3944_EQUALIZER_PRESET, A3944_TOUCH_TONE,
        A3945_BUTTONS, A3945_EQUALIZER_LEFT_BANDS, A3945_EQUALIZER_PRESET,
        A3945_EQUALIZER_RIGHT_BANDS, A3945_GAMING_MODE, A3945_TOUCH_TONE, A3948_BUTTONS,
        A3948_EQUALIZER_BANDS, A3948_EQUALIZER_PRESET, A3948_TOUCH_TONE, A3949_GAMING_MODE,
        A3959_AMBIENT_SOUND_MODE_CYCLE, A3959_AUTO_POWER_OFF, A3959_BUTTONS, A3959_EQUALIZER_BANDS,
        A3959_EQUALIZER_PRESET, A3959_GAMING_MODE, A3959_SOUND_MODE_FIELDS, A3959_TOUCH_TONE,
        A3959MultiScene, A3959NoiseCancelingMode, A3959SoundModeSetting, AmbientSoundModeCycle,
        AmbientSoundModeCycleState, AutoPowerOff, AutoPowerOffSetting, EqualizerSetting,
        FamilyButton, FamilyButtonExpectation, FamilyButtonStatus, ModelDriver, ModelError,
        SoundMode, StereoEqualizer, registry,
    };

    const A3944_FRAME: &[u8] = include_bytes!("../../../data/a3944-pilot-state.bin");
    const A3945_FRAME: &[u8] = include_bytes!("../../../data/a3945-pilot-state.bin");
    const A3948_FRAME: &[u8] = include_bytes!("../../../data/a3948-pilot-state.bin");
    const A3959_FRAME: &[u8] = include_bytes!("../../../data/a3959-pilot-state.bin");
    const A3959_OLD_FIRMWARE_FRAME: &[u8] =
        include_bytes!("../../../data/a3959-gaming-unavailable-state.bin");

    /// The reference curve requested for the A3959 legacy equalizer test.
    const A3959_REQUESTED_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-19, 0, 41, 51, 51, 32, 13, -35, 0, 0],
    };

    #[test]
    fn identifies_each_public_code_from_its_state_response() {
        for (frame, model) in [
            (A3944_FRAME, ModelDriver::A3944),
            (A3945_FRAME, ModelDriver::A3945),
            (A3948_FRAME, ModelDriver::A3948),
            (A3959_FRAME, ModelDriver::A3959),
            (A3959_OLD_FIRMWARE_FRAME, ModelDriver::A3959),
        ] {
            let body = state_body(frame);
            assert_eq!(registry::identify_state(body), Ok(model));
            assert_eq!(
                model.decode_confirmed_state(body).map(|state| state.model),
                Some(model)
            );
        }
        for (code, model) in [
            ("A3944", ModelDriver::A3944),
            ("A3945", ModelDriver::A3945),
            ("A3948", ModelDriver::A3948),
            ("A3959", ModelDriver::A3959),
        ] {
            assert_eq!(registry::by_code(code), Some(model));
        }
    }

    #[test]
    fn rejects_a_state_whose_serial_names_another_code() {
        let mut body = state_body(A3944_FRAME).to_vec();
        body[16..32].copy_from_slice(b"3945TEST00000000");
        assert_eq!(
            ModelDriver::A3944.decode_state(&body),
            Err(ModelError::UnknownModel)
        );
        assert!(ModelDriver::A3944.decode_confirmed_state(&body).is_none());
    }

    #[test]
    fn rejects_a_state_with_an_unregistered_serial() {
        let mut body = state_body(A3948_FRAME).to_vec();
        body[16..32].copy_from_slice(b"9999UNKNOWN00000");
        assert_eq!(
            registry::identify_state(&body),
            Err(ModelError::UnknownModel)
        );
    }

    /// Regression: the review found that A3944 and A3945 admitted writes from a
    /// minimal documented prefix while diagnostics kept whatever tail arrived
    /// with it. The confirmed layout is now the complete measured response.
    #[test]
    fn admits_only_the_complete_measured_layouts() {
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3945, A3945_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
            (ModelDriver::A3959, A3959_FRAME),
        ] {
            let body = state_body(frame);
            assert!(
                model.decode_confirmed_state(body).is_some(),
                "{} rejected its complete measured response",
                model.code()
            );
            // The parsed prefix alone is not a response the device was measured
            // to send, so it must stay read-only.
            let shortened = &body[..body.len() - 1];
            assert!(
                model.decode_confirmed_state(shortened).is_none(),
                "{} admitted a shortened body",
                model.code()
            );
            // An unverified extra tail must also stay read-only, while the
            // tolerant decoder still exposes the fields it can read.
            let mut extended = body.to_vec();
            extended.push(0);
            assert!(
                model.decode_confirmed_state(&extended).is_none(),
                "{} admitted a trailing byte",
                model.code()
            );
            assert!(
                model.decode_state(&extended).is_ok(),
                "{} tolerant decoder rejected a trailing byte",
                model.code()
            );
        }
    }

    #[test]
    fn reads_the_reference_state_of_each_model() {
        let a3944 = ModelDriver::A3944
            .decode_confirmed_state(state_body(A3944_FRAME))
            .expect("A3944 confirmed state");
        assert_eq!(a3944.battery.left, Some(100));
        assert_eq!(a3944.battery.right, Some(100));
        assert_eq!(a3944.battery.case, None);
        assert_eq!(firmware(&a3944), versions("02.27", "02.27"));
        assert_eq!(
            a3944.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
            })
        );
        assert_eq!(a3944.sound_mode, None);
        assert_eq!(a3944.gaming_mode, None);
        assert_eq!(a3944.auto_power_off, None);
        assert_eq!(a3944.tws_connected, Some(true));
        assert_eq!(a3944.touch_tone, Some(true));

        let a3945 = ModelDriver::A3945
            .decode_confirmed_state(state_body(A3945_FRAME))
            .expect("A3945 confirmed state");
        assert_eq!(a3945.battery.left, Some(0));
        assert_eq!(a3945.battery.right, Some(0));
        assert_eq!(a3945.battery.case, Some(0));
        assert_eq!(firmware(&a3945), versions("00.00", "00.00"));
        // The two channels carry different curves. The public curve is the first
        // confirmed channel; both channels stay available for write confirmation.
        assert_eq!(
            a3945.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 1, 2],
            })
        );
        assert_eq!(a3945.equalizer_left, a3945.equalizer);
        assert_eq!(
            a3945.equalizer_right,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 3, 4],
            })
        );
        assert_eq!(a3945.sound_mode, None);
        assert_eq!(a3945.gaming_mode, Some(false));
        assert_eq!(a3945.tws_connected, Some(true));
        assert_eq!(a3945.touch_tone, Some(false));

        let a3948 = ModelDriver::A3948
            .decode_confirmed_state(state_body(A3948_FRAME))
            .expect("A3948 confirmed state");
        assert_eq!(a3948.battery.left, Some(100));
        assert_eq!(a3948.battery.right, Some(100));
        assert_eq!(a3948.battery.case, None);
        assert_eq!(firmware(&a3948), versions("24.56", "24.56"));
        assert_eq!(
            a3948.equalizer,
            Some(EqualizerSetting {
                preset_id: 2,
                volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
            })
        );
        assert_eq!(a3948.tws_connected, Some(true));
        assert_eq!(a3948.touch_tone, Some(true));

        let a3959 = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        assert_eq!(a3959.battery.left, Some(50));
        assert_eq!(a3959.battery.right, Some(60));
        assert_eq!(a3959.battery.case, None);
        assert_eq!(firmware(&a3959), versions("01.64", "01.64"));
        assert_eq!(
            a3959.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [-19, 0, 41, 51, 51, 32, 24, 59, 0, 0],
            })
        );
        assert_eq!(a3959.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(a3959.gaming_mode, Some(false));
        assert_eq!(a3959.tws_connected, Some(true));
        assert_eq!(a3959.touch_tone, Some(true));
        assert_eq!(
            a3959.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
    }

    #[test]
    fn reads_each_public_code_capability_set() {
        for (model, ambient, equalizer, gaming, auto_power_off) in [
            (ModelDriver::A3944, false, true, false, false),
            (ModelDriver::A3945, false, true, true, false),
            (ModelDriver::A3948, false, true, false, false),
            (ModelDriver::A3959, true, true, true, true),
        ] {
            let capabilities = model.capabilities();
            assert!(!capabilities.positioned_sound_mode_write);
            assert_eq!(capabilities.ambient_sound_mode_write, ambient);
            assert_eq!(capabilities.equalizer_write, equalizer);
            assert_eq!(capabilities.gaming_mode_write, gaming);
            assert_eq!(capabilities.auto_power_off_write, auto_power_off);
            assert_eq!(model.equalizer_bands(), 10);
        }
        assert_eq!(ModelDriver::A3028.auto_power_off_duration_count(), 4);
        assert_eq!(ModelDriver::A3959.auto_power_off_duration_count(), 4);
        for model in [ModelDriver::A3944, ModelDriver::A3945, ModelDriver::A3948] {
            assert_eq!(model.auto_power_off_duration_count(), 0);
        }
    }

    #[test]
    fn auto_power_off_writes_keep_the_disabled_duration_index() {
        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        let write = state
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("supported disable");
        assert_eq!(write.body(), [0, 0]);
        assert_eq!(
            write.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 0,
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
        for index in [4, u8::MAX] {
            assert_eq!(
                state.auto_power_off_write(AutoPowerOffSetting::Enabled(index)),
                Err(ModelError::InvalidAutoPowerOffWrite)
            );
        }
        for model in [ModelDriver::A3944, ModelDriver::A3945, ModelDriver::A3948] {
            assert_eq!(
                state_with_model(model).auto_power_off_write(AutoPowerOffSetting::Disabled),
                Err(ModelError::InvalidAutoPowerOffWrite)
            );
        }
    }

    #[test]
    fn rejects_airplane_and_unrecognized_sound_modes_in_the_a3959_state() {
        for (offset, value) in [(64, 3), (64, u8::MAX), (67, 3), (67, u8::MAX), (70, 4)] {
            let mut body = state_body(A3959_FRAME).to_vec();
            body[offset] = value;
            assert_eq!(
                ModelDriver::A3959.decode_state(&body),
                Err(ModelError::UnknownSoundMode),
                "byte {value} at {offset}"
            );
            assert!(ModelDriver::A3959.decode_confirmed_state(&body).is_none());
        }
    }

    #[test]
    fn rejects_a3959_auto_power_off_bytes_it_cannot_confirm() {
        for (offset, value) in [(75, 2), (75, u8::MAX), (76, 4), (76, u8::MAX)] {
            let mut body = state_body(A3959_FRAME).to_vec();
            body[offset] = value;
            let state = ModelDriver::A3959
                .decode_confirmed_state(&body)
                .expect("the rest of the state is still readable");
            assert_eq!(
                state.auto_power_off, None,
                "unrecognized byte {value} at {offset}"
            );
            assert_eq!(
                state.auto_power_off_write(AutoPowerOffSetting::Disabled),
                Err(ModelError::InvalidAutoPowerOffWrite)
            );
        }
    }

    #[test]
    fn gaming_mode_needs_both_a3959_firmware_versions_at_least_01_60() {
        // The captured state reports 01.64 on both sides.
        assert_eq!(
            ModelDriver::A3959
                .decode_confirmed_state(state_body(A3959_FRAME))
                .expect("01.64 state")
                .gaming_mode,
            Some(false)
        );
        // The captured 01.59 state has no gaming-mode flag.
        assert_eq!(
            ModelDriver::A3959
                .decode_confirmed_state(state_body(A3959_OLD_FIRMWARE_FRAME))
                .expect("01.59 state")
                .gaming_mode,
            None
        );
        // Both sides of the boundary: 01.59 hides the flag, 01.60 exposes it.
        for (version, expected) in [(b"01.59", None), (b"01.60", Some(false))] {
            let mut body = state_body(A3959_FRAME).to_vec();
            body[6..11].copy_from_slice(version);
            body[11..16].copy_from_slice(version);
            assert_eq!(
                ModelDriver::A3959
                    .decode_confirmed_state(&body)
                    .expect("boundary state")
                    .gaming_mode,
                expected,
                "{version:?}"
            );
        }
        // A single older earbud is enough to hide the flag.
        let mut mixed = state_body(A3959_FRAME).to_vec();
        mixed[11..16].copy_from_slice(b"01.59");
        assert_eq!(
            ModelDriver::A3959
                .decode_confirmed_state(&mixed)
                .expect("mixed state")
                .gaming_mode,
            None
        );
        // An unrecognized flag byte is not a confirmed value.
        let mut unrecognized = state_body(A3959_FRAME).to_vec();
        unrecognized[A3959_GAMING_MODE] = 2;
        assert_eq!(
            ModelDriver::A3959
                .decode_confirmed_state(&unrecognized)
                .expect("state with a strange flag")
                .gaming_mode,
            None
        );
    }

    #[test]
    fn a3945_reads_the_gaming_mode_flag_and_reports_unknown_bytes_as_unavailable() {
        let body = state_body(A3945_FRAME);
        assert_eq!(
            ModelDriver::A3945
                .decode_confirmed_state(body)
                .expect("A3945 confirmed state")
                .gaming_mode,
            Some(false)
        );
        for value in [1, 2, u8::MAX] {
            let mut body = body.to_vec();
            body[A3945_GAMING_MODE] = value;
            let state = ModelDriver::A3945
                .decode_confirmed_state(&body)
                .expect("the rest of the state is still readable");
            assert_eq!(
                state.gaming_mode,
                if value == 1 { Some(true) } else { None }
            );
        }
    }

    #[test]
    fn a3945_reports_the_case_battery_and_absent_markers() {
        let mut body = state_body(A3945_FRAME).to_vec();
        body[69] = 5;
        assert_eq!(
            ModelDriver::A3945
                .decode_confirmed_state(&body)
                .expect("case battery")
                .battery
                .case,
            Some(100)
        );
        body[69] = u8::MAX;
        assert_eq!(
            ModelDriver::A3945
                .decode_confirmed_state(&body)
                .expect("absent case battery")
                .battery
                .case,
            None
        );
        // One earbud missing is reported as an absent percentage.
        let mut one_earbud = state_body(A3948_FRAME).to_vec();
        one_earbud[3] = u8::MAX;
        one_earbud[1] = 0;
        let state = ModelDriver::A3948
            .decode_confirmed_state(&one_earbud)
            .expect("one-earbud state");
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, None);
    }

    #[test]
    fn a3945_reports_each_equalizer_channel_and_keeps_the_first_as_the_public_curve() {
        let body = state_body(A3945_FRAME);
        let state = ModelDriver::A3945
            .decode_confirmed_state(body)
            .expect("A3945 confirmed state");
        let left = state.equalizer_left.expect("reported first channel");
        let right = state.equalizer_right.expect("reported second channel");
        assert_ne!(left, right);
        assert_eq!(
            state.equalizer,
            Some(left),
            "the public curve is channel one"
        );

        // A channel whose band block starts with the absent marker is not reported.
        let mut absent_left = body.to_vec();
        absent_left[A3945_EQUALIZER_LEFT_BANDS.start] = u8::MAX;
        let state = ModelDriver::A3945
            .decode_confirmed_state(&absent_left)
            .expect("state with an absent first channel");
        assert_eq!(state.equalizer_left, None);
        assert_eq!(state.equalizer_right, Some(right));
        assert_eq!(state.equalizer, Some(right), "the first confirmed channel");

        let mut absent_right = body.to_vec();
        absent_right[A3945_EQUALIZER_RIGHT_BANDS.start] = u8::MAX;
        let state = ModelDriver::A3945
            .decode_confirmed_state(&absent_right)
            .expect("state with an absent second channel");
        assert_eq!(state.equalizer_right, None);
        assert_eq!(state.equalizer, Some(left));
        assert!(state.reports_equalizer_channels(StereoEqualizer {
            left: Some(left),
            right: None,
        }));
        assert!(!state.reports_equalizer_channels(StereoEqualizer {
            left: Some(left),
            right: Some(right),
        }));
    }

    #[test]
    fn one_earbud_states_expose_the_shared_availability_rule() {
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3945, A3945_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
            (ModelDriver::A3959, A3959_FRAME),
        ] {
            let mut one_earbud = state_body(frame).to_vec();
            one_earbud[1] = 0;
            one_earbud[3] = u8::MAX;
            let state = model
                .decode_confirmed_state(&one_earbud)
                .expect("one-earbud state layout");
            assert_eq!(state.tws_connected, Some(false), "{}", model.code());
            assert!(
                !state.equalizer_write_available(),
                "{} must refuse the equalizer with one earbud",
                model.code()
            );
            assert_eq!(state.battery.right, None, "{}", model.code());
        }
    }

    #[test]
    fn only_the_a3945_reports_a_case_battery() {
        assert_eq!(
            ModelDriver::A3945
                .decode_confirmed_state(state_body(A3945_FRAME))
                .expect("A3945 state")
                .battery
                .case,
            Some(0)
        );
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
            (ModelDriver::A3959, A3959_FRAME),
        ] {
            assert_eq!(
                model
                    .decode_confirmed_state(state_body(frame))
                    .expect("confirmed state")
                    .battery
                    .case,
                None,
                "{} has no case battery",
                model.code()
            );
        }
    }

    #[test]
    fn family_equalizer_writes_match_the_legacy_bodies() {
        // The A3944 legacy test writes the Acoustic preset and expects this body.
        let state = ModelDriver::A3944
            .decode_confirmed_state(state_body(A3944_FRAME))
            .expect("A3944 confirmed state");
        let acoustic = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
        };
        assert_eq!(
            state
                .model
                .equalizer_write_body(acoustic, state_body(A3944_FRAME)),
            Ok(vec![
                1, 0, 160, 130, 140, 140, 160, 160, 160, 140, 120, 0, 125, 118, 123, 120, 124, 122,
                124, 121, 120, 0,
            ])
        );

        // The A3945 legacy test writes TrebleReducer to both channels.
        let treble_reducer = EqualizerSetting {
            preset_id: 0x0015,
            volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
        };
        let a3945_state = ModelDriver::A3945
            .decode_confirmed_state(state_body(A3945_FRAME))
            .expect("A3945 confirmed state");
        assert_eq!(
            a3945_state
                .model
                .equalizer_write_body(treble_reducer, state_body(A3945_FRAME)),
            Ok(vec![
                0x15, 0, 0x78, 0x78, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x3c, 0x78, 0, 0x78, 0x78, 0x78,
                0x64, 0x5a, 0x50, 0x50, 0x3c, 0x78, 0,
            ])
        );

        // The A3948 write is derived from the legacy DRC builder; the same
        // transform reproduces the two captured legacy examples below.
        let a3948_curve = EqualizerSetting {
            preset_id: 2,
            volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
        };
        assert_eq!(
            ModelDriver::A3948
                .decode_confirmed_state(state_body(A3948_FRAME))
                .expect("A3948 confirmed state")
                .model
                .equalizer_write_body(a3948_curve, state_body(A3948_FRAME)),
            Ok(vec![
                2, 0, 160, 150, 130, 120, 120, 120, 120, 120, 120, 0, 123, 122, 120, 120, 120, 120,
                120, 120, 120, 0,
            ])
        );

        // The A3959 legacy test expects this body for the requested curve.
        let a3959_state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        assert_eq!(
            a3959_state
                .model
                .equalizer_write_body(A3959_REQUESTED_CURVE, state_body(A3959_FRAME)),
            Ok(vec![
                254, 254, 101, 120, 161, 171, 171, 152, 133, 85, 120, 120, 118, 119, 124, 123, 124,
                121, 123, 114, 120, 0,
            ])
        );
    }

    #[test]
    fn equalizer_writes_reject_the_tws_disconnected_state() {
        for (model, frame) in [
            (ModelDriver::A3945, A3945_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
            (ModelDriver::A3959, A3959_FRAME),
        ] {
            let mut body = state_body(frame).to_vec();
            body[1] = 0;
            let setting = EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0; 10],
            };
            assert_eq!(
                model.equalizer_write_body(setting, &body),
                Err(ModelError::InvalidEqualizerWrite),
                "{}",
                model.code()
            );
        }
        // The A3944 module has no TWS guard, matching the legacy driver.
        let mut body = state_body(A3944_FRAME).to_vec();
        body[1] = 0;
        ModelDriver::A3944
            .equalizer_write_body(
                EqualizerSetting {
                    preset_id: 0,
                    volume_adjustments: [0; 10],
                },
                &body,
            )
            .expect("the A3944 module writes while its earbuds are disconnected");
    }

    #[test]
    fn equalizer_writes_reject_unrepresentable_gains() {
        let state = state_body(A3944_FRAME);
        for invalid in [i16::MIN, -121, 135, i16::MAX] {
            let mut setting = EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0; 10],
            };
            setting.volume_adjustments[0] = invalid;
            assert_eq!(
                ModelDriver::A3944.equalizer_write_body(setting, state),
                Err(ModelError::InvalidEqualizerWrite)
            );
        }
    }

    #[test]
    fn a3959_ambient_mode_writes_preserve_the_five_controls() {
        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        assert_eq!(
            state.a3959_sound_mode_write(SoundMode::Normal),
            Ok([0x02, 0x55, 0x02, 0x00, 0x01, 0xff, 0x01])
        );
        assert_eq!(
            state.a3959_sound_mode_write(SoundMode::NoiseCanceling),
            Ok([0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01])
        );
        assert_eq!(
            state.a3959_sound_mode_write(SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );
        // The A3944, A3945 and A3948 layouts carry no sound modes.
        for model in [ModelDriver::A3944, ModelDriver::A3945, ModelDriver::A3948] {
            assert_eq!(
                state_with_model(model).ambient_sound_mode_write(SoundMode::Normal),
                Err(ModelError::InvalidSoundModeWrite)
            );
        }
        // A control byte the legacy parser would normalize is preserved byte
        // for byte: the write never rewrites an unknown value into a default.
        let mut body = state_body(A3959_FRAME).to_vec();
        body[65] = 0x00;
        let state = ModelDriver::A3959
            .decode_confirmed_state(&body)
            .expect("state with unset strengths");
        assert_eq!(
            state.a3959_sound_mode_write(SoundMode::Normal),
            Ok([0x02, 0x00, 0x02, 0x00, 0x01, 0xff, 0x01])
        );
        let mut body = state_body(A3959_FRAME).to_vec();
        body[68] = 0x07;
        let state = ModelDriver::A3959
            .decode_confirmed_state(&body)
            .expect("state with extra wind-noise bits");
        assert_eq!(
            state.a3959_sound_mode_write(SoundMode::Normal),
            Ok([0x02, 0x55, 0x02, 0x00, 0x07, 0xff, 0x01])
        );
    }

    #[test]
    fn gaming_mode_writes_are_limited_to_models_that_report_a_flag() {
        let a3945 = state_with_model(ModelDriver::A3945);
        assert_eq!(a3945.gaming_mode_write(true), Ok([1]));
        assert_eq!(a3945.gaming_mode_write(false), Ok([0]));
        let old_firmware = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_OLD_FIRMWARE_FRAME))
            .expect("01.59 state");
        assert_eq!(old_firmware.gaming_mode, None);
        assert_eq!(
            old_firmware.gaming_mode_write(true),
            Err(ModelError::InvalidGamingModeWrite)
        );
        let a3944 = state_with_model(ModelDriver::A3944);
        assert_eq!(
            a3944.gaming_mode_write(true),
            Err(ModelError::InvalidGamingModeWrite)
        );
    }

    #[test]
    fn a3945_reads_the_enabled_flag_and_both_action_encodings() {
        let mut body = state_body(A3945_FRAME).to_vec();
        // State order is double, long, double, long, single, single; the double
        // and long presses use the TWS low-bits pair, the single presses one id.
        body[A3945_BUTTONS.start..A3945_BUTTONS.start + 2].copy_from_slice(&[1, 0x6F]);
        body[A3945_BUTTONS.start + 8..A3945_BUTTONS.start + 10].copy_from_slice(&[1, 3]);
        let state = ModelDriver::A3945
            .decode_confirmed_state(&body)
            .expect("A3945 button state");
        assert_eq!(
            state
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::LeftDoublePress)),
            Some(openscl4_models::FamilyButtonStatus {
                enabled: Some(true),
                tws_enabled: None,
                connected_action: 0xF,
                disconnected_action: 6,
            })
        );
        assert_eq!(
            state
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::LeftSinglePress)),
            Some(openscl4_models::FamilyButtonStatus {
                enabled: Some(true),
                tws_enabled: None,
                connected_action: 3,
                disconnected_action: 3,
            })
        );
    }

    /// Regression: the A3944 and A3948 legacy registrations set
    /// `ignore_enabled_flag`, so the per-button enabled byte is not decoded. A
    /// button is disabled only when its action nibble is the measured disabled
    /// action id, exactly as the legacy setting handler reads it. The models
    /// that report an enabled flag keep decoding it.
    #[test]
    fn family_button_entries_ignore_the_legacy_enabled_byte() {
        let a3948 = ModelDriver::A3948
            .decode_confirmed_state(state_body(A3948_FRAME))
            .expect("A3948 confirmed state");
        // `00 F0`: the legacy enabled byte is cleared, but the connected action
        // is the valid VolumeUp id, so the entry is not disabled.
        assert_eq!(
            a3948
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::RightSinglePress)),
            Some(FamilyButtonStatus {
                enabled: None,
                tws_enabled: None,
                connected_action: 0,
                disconnected_action: 0xF,
            })
        );
        // `01 6F`: the enabled byte is set, but the connected action is the
        // disabled action id, so the entry is disabled.
        assert_eq!(
            a3948
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::RightDoublePress)),
            Some(FamilyButtonStatus {
                enabled: None,
                tws_enabled: None,
                connected_action: 0xF,
                disconnected_action: 6,
            })
        );

        // The A3944 layout shares the A3948 button format.
        let a3944 = ModelDriver::A3944
            .decode_confirmed_state(state_body(A3944_FRAME))
            .expect("A3944 confirmed state");
        assert_eq!(
            a3944
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::LeftLongPress)),
            Some(FamilyButtonStatus {
                enabled: None,
                tws_enabled: None,
                connected_action: 2,
                disconnected_action: 3,
            })
        );

        // The A3945 registration reports the enabled flag and is unchanged.
        let a3945 = ModelDriver::A3945
            .decode_confirmed_state(state_body(A3945_FRAME))
            .expect("A3945 confirmed state");
        assert_eq!(
            a3945
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::LeftDoublePress)),
            Some(FamilyButtonStatus {
                enabled: Some(false),
                tws_enabled: None,
                connected_action: 0,
                disconnected_action: 0,
            })
        );

        // The A3959 layout carries no enabled byte and already decodes `None`.
        let a3959 = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        assert_eq!(
            a3959
                .family_buttons
                .and_then(|buttons| buttons.status(FamilyButton::LeftSinglePress)),
            Some(FamilyButtonStatus {
                enabled: None,
                tws_enabled: None,
                connected_action: 1,
                disconnected_action: 0xF,
            })
        );
    }

    #[test]
    fn family_equalizer_expectations_cover_each_reported_channel() {
        let setting = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [0; 10],
        };
        assert_eq!(
            ModelDriver::A3945.equalizer_expected_state(setting),
            StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            }
        );
        for model in [ModelDriver::A3944, ModelDriver::A3948, ModelDriver::A3959] {
            assert_eq!(
                model.equalizer_expected_state(setting),
                StereoEqualizer {
                    left: Some(setting),
                    right: None,
                },
                "{}",
                model.code()
            );
        }
        // A driver outside the family confirms through its single decoded curve:
        // only the first channel is required, the second is not reported.
        assert_eq!(
            ModelDriver::A3062.equalizer_expected_state(setting),
            StereoEqualizer {
                left: Some(setting),
                right: None,
            }
        );
    }

    /// The legacy A3948 test writes these exact bodies for button changes; the
    /// A3959 test covers the action and disabled bytes of its own layout.
    #[test]
    fn family_button_writes_match_the_legacy_bodies() {
        // The fixed A3948 state reports RightDoublePress as disabled in the
        // connected half (`01 6F`). The registration ignores the enabled byte,
        // so the write is admitted from a state whose changed half carries a
        // real action; the body stays the legacy test's `04 81 01 00 60`.
        let mut enabled = state_body(A3948_FRAME).to_vec();
        enabled[62] = 0x66;
        let a3948 = ModelDriver::A3948
            .decode_confirmed_state(&enabled)
            .expect("A3948 confirmed state");
        let write = a3948
            .family_button_write(FamilyButton::RightDoublePress, Some(0))
            .expect("RightDoublePress to VolumeUp");
        assert_eq!(write.body(), [1, 0, 0x60]);
        // The fresh state reports both earbuds connected and the legacy enabled
        // byte is not decoded, so the write changes the connected half.
        assert_eq!(
            write.expected(),
            FamilyButtonExpectation {
                button: FamilyButton::RightDoublePress,
                tws_connected: true,
                enabled: None,
                action: Some(0),
            }
        );

        let a3959 = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        let write = a3959
            .family_button_write(FamilyButton::LeftSinglePress, Some(0))
            .expect("LeftSinglePress to VolumeUp");
        assert_eq!(write.body(), [0, 2, 0xF0]);
        // The A3959 layout carries no enabled flag.
        assert_eq!(
            write.expected(),
            FamilyButtonExpectation {
                button: FamilyButton::LeftSinglePress,
                tws_connected: true,
                enabled: None,
                action: Some(0),
            }
        );
        assert_eq!(
            a3959
                .family_button_write(FamilyButton::LeftSinglePress, None)
                .expect("disable LeftSinglePress")
                .body(),
            [0, 2, 0xFF]
        );
        // The A3959 order carries triple presses; the wire id comes from the
        // measured registration, not from the canonical order.
        assert_eq!(
            a3959
                .family_button_write(FamilyButton::LeftTriplePress, Some(1))
                .expect("LeftTriplePress to VolumeDown")
                .body(),
            [0, 5, (0xF << 4) | 1]
        );

        // The A3944 layout shares the A3948 button format. Its fixed state reports
        // LeftLongPress as PreviousSong (id 2) and a disconnected action of 3.
        let a3944 = ModelDriver::A3944
            .decode_confirmed_state(state_body(A3944_FRAME))
            .expect("A3944 confirmed state");
        let write = a3944
            .family_button_write(FamilyButton::LeftLongPress, Some(3))
            .expect("LeftLongPress to NextSong");
        assert_eq!(write.body(), [0, 1, (3 << 4) | 3]);
        // The changed half is fixed from the write-time state: connected 2 is
        // replaced, separated 3 is kept. The legacy enabled byte is not decoded.
        assert_eq!(
            write.expected(),
            FamilyButtonExpectation {
                button: FamilyButton::LeftLongPress,
                tws_connected: true,
                enabled: None,
                action: Some(3),
            }
        );

        // The A3945 legacy registration is the enabled-flag variant that can
        // need a second frame: the fixture reports the button disabled, so the
        // write is the `04 81` action frame followed by the `04 83` flag.
        let a3945 = ModelDriver::A3945
            .decode_confirmed_state(state_body(A3945_FRAME))
            .expect("A3945 confirmed state");
        let write = a3945
            .family_button_write(FamilyButton::LeftDoublePress, Some(3))
            .expect("A3945 LeftDoublePress to NextSong");
        assert_eq!(write.body(), [0, 0, 0x03]);
        assert_eq!(write.enabled(), Some([0, 0, 1]));
        assert_eq!(
            write.expected(),
            FamilyButtonExpectation {
                button: FamilyButton::LeftDoublePress,
                tws_connected: true,
                enabled: Some(true),
                action: Some(3),
            }
        );
        // The A3945 action table is `COMMON_ACTIONS_WITHOUT_SOUND_MODES`.
        assert_eq!(
            a3945.family_button_write(FamilyButton::LeftDoublePress, Some(4)),
            Err(ModelError::InvalidButtonWrite)
        );
        // The registration has no individual disable: double and long presses
        // are not disablable and a single press disables the other side in the
        // same user action, so one command cannot express it.
        assert_eq!(
            a3945.family_button_write(FamilyButton::LeftDoublePress, None),
            Err(ModelError::ButtonUnavailable)
        );
        assert_eq!(
            a3945.family_button_write(FamilyButton::LeftSinglePress, None),
            Err(ModelError::ButtonUnavailable)
        );
        // An enabled entry writes only its action frame.
        let mut enabled = state_body(A3945_FRAME).to_vec();
        enabled[A3945_BUTTONS.start] = 1;
        let a3945 = ModelDriver::A3945
            .decode_confirmed_state(&enabled)
            .expect("A3945 state with an enabled button");
        let write = a3945
            .family_button_write(FamilyButton::LeftDoublePress, Some(3))
            .expect("A3945 action write");
        assert_eq!(write.body(), [0, 0, 0x03]);
        assert_eq!(write.enabled(), None);
    }

    #[test]
    fn family_button_writes_reject_unconfirmed_states_and_unknown_actions() {
        let a3948 = ModelDriver::A3948
            .decode_confirmed_state(state_body(A3948_FRAME))
            .expect("A3948 confirmed state");
        // `00 F0`: the legacy enabled byte is cleared, but the connected action
        // is valid, so the write is admitted and changes only the action half.
        let write = a3948
            .family_button_write(FamilyButton::RightSinglePress, Some(3))
            .expect("the ignored enabled byte does not block the write");
        assert_eq!(write.body(), [1, 2, 0xF3]);
        assert_eq!(
            write.expected(),
            FamilyButtonExpectation {
                button: FamilyButton::RightSinglePress,
                tws_connected: true,
                enabled: None,
                action: Some(3),
            }
        );
        assert_eq!(
            a3948
                .family_button_write(FamilyButton::RightSinglePress, None)
                .expect("disable RightSinglePress")
                .body(),
            [1, 2, 0xFF]
        );
        // `01 6F`: the changed half really carries the disabled action, so the
        // button needs the enabled state the one-write contract cannot confirm.
        assert_eq!(
            a3948.family_button_write(FamilyButton::RightDoublePress, Some(0)),
            Err(ModelError::ButtonUnavailable)
        );
        assert_eq!(
            a3948.family_button_write(FamilyButton::RightDoublePress, None),
            Err(ModelError::ButtonUnavailable)
        );
        // The A3948 registration does not offer the ambient-mode action (id 4)
        // and stops before the disabled action byte (0xF).
        for action in [4, 7, 9, 0xF] {
            assert_eq!(
                a3948.family_button_write(FamilyButton::LeftLongPress, Some(action)),
                Err(ModelError::InvalidButtonWrite),
                "action {action}"
            );
        }
        // The A3959 registration offers the ambient-mode action but no triple
        // press outside its layout.
        let a3959 = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        a3959
            .family_button_write(FamilyButton::LeftLongPress, Some(4))
            .expect("the A3959 registration offers the ambient-mode action");
        assert_eq!(
            a3959.family_button_write(FamilyButton::LeftLongPress, Some(9)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn family_touch_tone_writes_use_the_reported_flag() {
        for (model, frame, reported) in [
            (ModelDriver::A3944, A3944_FRAME, true),
            (ModelDriver::A3945, A3945_FRAME, false),
            (ModelDriver::A3948, A3948_FRAME, true),
            (ModelDriver::A3959, A3959_FRAME, true),
        ] {
            let state = model
                .decode_confirmed_state(state_body(frame))
                .expect("confirmed state");
            assert_eq!(state.touch_tone, Some(reported), "{}", model.code());
            assert_eq!(state.touch_tone_write(true), Ok([1]), "{}", model.code());
            assert_eq!(state.touch_tone_write(false), Ok([0]), "{}", model.code());
        }
        // An unrecognized flag byte is not a confirmed value, so it cannot
        // confirm a write either.
        let mut body = state_body(A3948_FRAME).to_vec();
        body[72] = 2;
        let state = ModelDriver::A3948
            .decode_confirmed_state(&body)
            .expect("state with an unrecognized flag");
        assert_eq!(state.touch_tone, None);
        assert_eq!(
            state.touch_tone_write(true),
            Err(ModelError::InvalidTouchToneWrite)
        );
    }

    #[test]
    fn reset_buttons_needs_the_legacy_registration() {
        for (model, expected) in [
            (ModelDriver::A3944, false),
            (ModelDriver::A3945, true),
            (ModelDriver::A3948, true),
            (ModelDriver::A3959, true),
        ] {
            let state = state_with_model(model);
            assert_eq!(
                model.capabilities().button_reset,
                expected,
                "{} registration",
                model.code()
            );
            assert_eq!(
                state.button_reset().is_ok(),
                expected,
                "{} reset",
                model.code()
            );
        }
        // The reset frame and its empty body come from the legacy builder.
        assert_eq!(openscl4_models::BUTTON_RESET_COMMAND, [0x04, 0x82]);
    }

    #[test]
    fn a3945_reports_and_writes_wearing_detection() {
        assert_eq!(openscl4_models::WEARING_DETECTION_COMMAND, [0x01, 0x81]);
        assert_eq!(openscl4_models::A3945_WEARING_DETECTION, 67);
        let state = ModelDriver::A3945
            .decode_confirmed_state(state_body(A3945_FRAME))
            .expect("A3945 confirmed state");
        assert_eq!(state.wearing_detection, Some(false));
        assert_eq!(state.wearing_detection_write(true), Ok([1]));
        assert_eq!(state.wearing_detection_write(false), Ok([0]));

        // An unrecognized byte decodes as unknown, not as a known flag value,
        // and cannot be written before the state reports it.
        for value in [2, u8::MAX] {
            let mut body = state_body(A3945_FRAME).to_vec();
            body[openscl4_models::A3945_WEARING_DETECTION] = value;
            let state = ModelDriver::A3945
                .decode_confirmed_state(&body)
                .expect("the rest of the state is still readable");
            assert_eq!(state.wearing_detection, None, "byte {value}");
            assert_eq!(
                state.wearing_detection_write(true),
                Err(ModelError::InvalidWearingDetectionWrite)
            );
        }

        // Only the A3945 registration mounts the legacy wearing-detection flag.
        for model in [ModelDriver::A3944, ModelDriver::A3948, ModelDriver::A3959] {
            let state = state_with_model(model);
            assert_eq!(state.wearing_detection, None, "{}", model.code());
            assert!(!model.capabilities().wearing_detection_write);
            assert_eq!(
                state.wearing_detection_write(true),
                Err(ModelError::InvalidWearingDetectionWrite),
                "{}",
                model.code()
            );
        }
    }

    #[test]
    fn a3959_decodes_its_sound_mode_sub_fields() {
        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        let modes = state.a3959_sound_modes().expect("A3959 sound modes");
        assert_eq!(modes.noise_canceling_mode, A3959NoiseCancelingMode::Manual);
        assert_eq!(modes.manual_noise_canceling, 5);
        assert_eq!(modes.adaptive_noise_canceling, 5);
        assert!(modes.wind_noise_suppression);
        assert!(!modes.wind_noise_detected);
        assert_eq!(modes.adaptive_sensitivity, 255);
        assert_eq!(modes.multi_scene, Some(A3959MultiScene::Outdoor));

        // The other family layouts carry no seven-byte sound-mode block.
        for model in [ModelDriver::A3944, ModelDriver::A3945, ModelDriver::A3948] {
            assert_eq!(
                state_with_model(model).a3959_sound_modes(),
                None,
                "{}",
                model.code()
            );
        }
    }

    #[test]
    fn a3959_submode_writes_change_one_field_and_preserve_the_rest() {
        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        // Every body starts from the measured block: ambient replaces the
        // repeated ambient byte with the mode, and only the requested field
        // changes.
        for (setting, expected) in [
            (
                A3959SoundModeSetting::NoiseCanceling(A3959NoiseCancelingMode::Adaptive),
                [0x00, 0x55, 0x00, 0x01, 0x01, 0xff, 0x01],
            ),
            (
                A3959SoundModeSetting::ManualNoiseCanceling(3),
                [0x00, 0x35, 0x00, 0x00, 0x01, 0xff, 0x01],
            ),
            (
                A3959SoundModeSetting::AdaptiveSensitivity(7),
                [0x00, 0x55, 0x00, 0x00, 0x01, 0x07, 0x01],
            ),
            (
                A3959SoundModeSetting::WindNoiseSuppression(false),
                [0x00, 0x55, 0x00, 0x00, 0x00, 0xff, 0x01],
            ),
        ] {
            assert_eq!(
                state.a3959_submode_write(setting),
                Ok(expected),
                "{setting:?}"
            );
        }
        // The wind-noise byte keeps its other bits when the suppression bit
        // changes.
        let mut body = state_body(A3959_FRAME).to_vec();
        body[68] = 0x03;
        let state = ModelDriver::A3959
            .decode_confirmed_state(&body)
            .expect("state with the detection bit");
        assert_eq!(
            state.a3959_submode_write(A3959SoundModeSetting::WindNoiseSuppression(false)),
            Ok([0x00, 0x55, 0x00, 0x00, 0x02, 0xff, 0x01])
        );

        // The multi-scene value itself is a single step while the fresh state
        // is already in the multi-scene noise-canceling mode.
        let mut body = state_body(A3959_FRAME).to_vec();
        body[67] = 2;
        let state = ModelDriver::A3959
            .decode_confirmed_state(&body)
            .expect("multi-scene state");
        assert_eq!(
            state.a3959_submode_write(A3959SoundModeSetting::MultiScene(A3959MultiScene::Indoor)),
            Ok([0x00, 0x55, 0x00, 0x02, 0x01, 0xff, 0x02])
        );
    }

    #[test]
    fn a3959_submodes_plan_the_legacy_migration_steps() {
        let mut normal = state_body(A3959_FRAME).to_vec();
        normal[64] = 2;
        normal[66] = 2;
        let normal = ModelDriver::A3959
            .decode_confirmed_state(&normal)
            .expect("normal ambient state");
        // The legacy planner first switches the ambient mode, then the field
        // whose requirement it enables.
        assert_eq!(
            normal.a3959_submode_writes(A3959SoundModeSetting::NoiseCanceling(
                A3959NoiseCancelingMode::Adaptive
            )),
            Ok(vec![
                [0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01],
                [0x00, 0x55, 0x00, 0x01, 0x01, 0xff, 0x01],
                [0x02, 0x55, 0x02, 0x01, 0x01, 0xff, 0x01],
            ])
        );
        assert_eq!(
            normal.a3959_submode_writes(A3959SoundModeSetting::WindNoiseSuppression(false)),
            Ok(vec![
                [0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01],
                [0x00, 0x55, 0x00, 0x00, 0x00, 0xff, 0x01],
                [0x02, 0x55, 0x02, 0x00, 0x00, 0xff, 0x01],
            ])
        );

        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        assert_eq!(
            state.a3959_submode_writes(A3959SoundModeSetting::MultiScene(A3959MultiScene::Indoor)),
            Ok(vec![
                [0x00, 0x55, 0x00, 0x02, 0x01, 0xff, 0x01],
                [0x00, 0x55, 0x00, 0x02, 0x01, 0xff, 0x02],
                [0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x02],
            ])
        );
        assert_eq!(
            state.a3959_submode_write_target(A3959SoundModeSetting::MultiScene(
                A3959MultiScene::Indoor
            )),
            Ok(Some([0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x02]))
        );

        let mut adaptive = state_body(A3959_FRAME).to_vec();
        adaptive[67] = 1;
        let adaptive = ModelDriver::A3959
            .decode_confirmed_state(&adaptive)
            .expect("adaptive noise-canceling state");
        assert_eq!(
            adaptive.a3959_submode_writes(A3959SoundModeSetting::ManualNoiseCanceling(2)),
            Ok(vec![
                [0x00, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01],
                [0x00, 0x25, 0x00, 0x00, 0x01, 0xff, 0x01],
                [0x00, 0x25, 0x00, 0x01, 0x01, 0xff, 0x01],
            ])
        );
    }

    #[test]
    fn a3959_submodes_refuse_undocumented_control_bytes_before_any_write() {
        let mut body = state_body(A3959_FRAME).to_vec();
        // An undocumented packed manual strength byte is preserved by a plan
        // that does not change it, but a plan that would rewrite it refuses.
        body[65] = 0x75;
        let state = ModelDriver::A3959
            .decode_confirmed_state(&body)
            .expect("state with an unknown packed byte");
        assert_eq!(
            state.a3959_submode_writes(A3959SoundModeSetting::MultiScene(A3959MultiScene::Indoor)),
            Ok(vec![
                [0x00, 0x75, 0x00, 0x02, 0x01, 0xff, 0x01],
                [0x00, 0x75, 0x00, 0x02, 0x01, 0xff, 0x02],
                [0x00, 0x75, 0x00, 0x00, 0x01, 0xff, 0x02],
            ]),
            "an unchanged unknown byte is preserved byte for byte"
        );
    }
    #[test]
    fn a3959_submodes_refuse_values_the_legacy_settings_do_not_offer() {
        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        for setting in [
            A3959SoundModeSetting::ManualNoiseCanceling(0),
            A3959SoundModeSetting::ManualNoiseCanceling(6),
            A3959SoundModeSetting::AdaptiveSensitivity(11),
            A3959SoundModeSetting::AdaptiveSensitivity(u8::MAX),
        ] {
            assert_eq!(
                state.a3959_submode_write(setting),
                Err(ModelError::InvalidSoundModeWrite),
                "{setting:?}"
            );
        }
        for model in [ModelDriver::A3944, ModelDriver::A3945, ModelDriver::A3948] {
            assert_eq!(
                state_with_model(model)
                    .a3959_submode_write(A3959SoundModeSetting::AdaptiveSensitivity(3)),
                Err(ModelError::InvalidSoundModeWrite),
                "{}",
                model.code()
            );
        }
    }

    #[test]
    fn a3959_submode_read_back_matches_the_requested_field_only() {
        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        assert!(
            state.a3959_submode_matches(A3959SoundModeSetting::NoiseCanceling(
                A3959NoiseCancelingMode::Manual
            ))
        );
        assert!(
            !state.a3959_submode_matches(A3959SoundModeSetting::NoiseCanceling(
                A3959NoiseCancelingMode::Adaptive
            ))
        );
        assert_eq!(
            state.a3959_submode_observed(A3959SoundModeSetting::NoiseCanceling(
                A3959NoiseCancelingMode::Adaptive
            )),
            Some(A3959SoundModeSetting::NoiseCanceling(
                A3959NoiseCancelingMode::Manual
            ))
        );
        assert_eq!(
            state
                .a3959_submode_observed(A3959SoundModeSetting::MultiScene(A3959MultiScene::Indoor)),
            Some(A3959SoundModeSetting::MultiScene(A3959MultiScene::Outdoor))
        );
        // The multi-scene byte 3 is the legacy Custom value the A3959 setting
        // handler does not offer; it is not a confirmed requested scenario.
        let mut body = state_body(A3959_FRAME).to_vec();
        body[67] = 2;
        body[70] = 3;
        let state = ModelDriver::A3959
            .decode_confirmed_state(&body)
            .expect("custom multi-scene state");
        assert_eq!(
            state
                .a3959_submode_observed(A3959SoundModeSetting::MultiScene(A3959MultiScene::Indoor)),
            None
        );
        assert!(
            !state
                .a3959_submode_matches(A3959SoundModeSetting::MultiScene(A3959MultiScene::Indoor))
        );
    }

    #[test]
    fn the_family_reports_its_measured_offsets() {
        assert_eq!(A3944_EQUALIZER_PRESET, 32..34);
        assert_eq!(A3944_EQUALIZER_BANDS, 34..44);
        assert_eq!(A3945_EQUALIZER_PRESET, 32..34);
        assert_eq!(A3945_EQUALIZER_LEFT_BANDS, 34..44);
        assert_eq!(A3945_EQUALIZER_RIGHT_BANDS, 44..54);
        assert_eq!(A3945_GAMING_MODE, 68);
        assert_eq!(A3948_EQUALIZER_PRESET, 32..34);
        assert_eq!(A3948_EQUALIZER_BANDS, 34..44);
        assert_eq!(A3959_EQUALIZER_PRESET, 32..34);
        assert_eq!(A3959_EQUALIZER_BANDS, 34..44);
        assert_eq!(A3959_AMBIENT_SOUND_MODE_CYCLE, 63);
        assert_eq!(A3959_SOUND_MODE_FIELDS, 64..71);
        assert_eq!(A3959_AUTO_POWER_OFF, 75..77);
        assert_eq!(A3959_GAMING_MODE, 78);
        assert_eq!(A3949_GAMING_MODE, 71);
        assert_eq!(A3944_BUTTONS, 55..67);
        assert_eq!(A3944_TOUCH_TONE, 72);
        assert_eq!(A3945_BUTTONS, 54..66);
        assert_eq!(A3945_TOUCH_TONE, 66);
        assert_eq!(openscl4_models::A3945_WEARING_DETECTION, 67);
        assert_eq!(A3948_BUTTONS, 55..67);
        assert_eq!(A3948_TOUCH_TONE, 72);
        assert_eq!(A3959_BUTTONS, 55..63);
        assert_eq!(A3959_TOUCH_TONE, 72);
    }

    #[test]
    fn reads_and_writes_the_a3959_ambient_sound_mode_cycle() {
        let model = ModelDriver::A3959;
        let measured = state_body(A3959_FRAME);
        assert_eq!(A3959_AMBIENT_SOUND_MODE_CYCLE, 63);
        // The measured cycle byte keeps the three mode flags in bits 0-2. Its
        // reserved upper bits are outside the transferred setting: the legacy
        // `AmbientSoundModeCycle` structure reads only the three low bits.
        assert_eq!(measured[A3959_AMBIENT_SOUND_MODE_CYCLE], 0x33);
        let state = model
            .decode_confirmed_state(measured)
            .expect("A3959 confirmed state");
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: false,
            }))
        );
        assert!(model.capabilities().ambient_sound_mode_cycle_write);

        let cycle = AmbientSoundModeCycle {
            noise_canceling: true,
            transparency: false,
            normal: true,
        };
        let write = state
            .ambient_sound_mode_cycle_write(cycle)
            .expect("the shared cycle is writable");
        // The legacy `SetAmbientSoundModeCycle` builder sends one encoded flag
        // byte; the reserved upper bits stay outside the transferred setting.
        assert_eq!(write.body, [0x05]);
        assert_eq!(write.expected, AmbientSoundModeCycleState::Shared(cycle));

        // A fresh read-back that keeps the reserved upper bits still confirms
        // the write, because only the three low bits are the setting.
        let mut candidate = measured.to_vec();
        candidate[A3959_AMBIENT_SOUND_MODE_CYCLE] = 0x35;
        let refreshed = model
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert!(refreshed.ambient_sound_mode_cycle_matches(write.expected));
    }

    #[test]
    fn every_documented_a3959_cycle_combination_is_writable() {
        // The legacy `AmbientSoundModeCycle` structure defines every combination
        // of the three flags and nothing else; the request type has no field
        // outside those flags, so there is no unsupported-mode request to
        // refuse before a frame.
        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        for bits in 0u8..8 {
            let cycle = AmbientSoundModeCycle {
                noise_canceling: bits & 1 != 0,
                transparency: bits & 2 != 0,
                normal: bits & 4 != 0,
            };
            let write = state
                .ambient_sound_mode_cycle_write(cycle)
                .expect("a documented cycle combination");
            assert_eq!(write.body, [bits]);
        }
    }

    #[test]
    fn a3945_does_not_register_the_ambient_sound_mode_cycle_write() {
        let model = ModelDriver::A3945;
        assert!(!model.capabilities().ambient_sound_mode_cycle_write);
        let state = model
            .decode_confirmed_state(state_body(A3945_FRAME))
            .expect("A3945 confirmed state");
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
    fn family_state_lengths_and_tail_padding_differ_by_model() {
        // (model, frame, documented parser prefix, complete measured layout)
        for (model, frame, parsed, measured) in [
            (ModelDriver::A3944, A3944_FRAME, 73, 88),
            (ModelDriver::A3945, A3945_FRAME, 72, 72),
            (ModelDriver::A3948, A3948_FRAME, 88, 88),
        ] {
            let body = state_body(frame);
            assert_eq!(body.len(), measured);
            assert!(
                model.decode_confirmed_state(body).is_some(),
                "{} complete measured layout",
                model.code()
            );
            // The tolerant decoder reads exactly the documented parser prefix.
            assert!(
                model.decode_state(&body[..parsed]).is_ok(),
                "{} parsed prefix",
                model.code()
            );
            assert_eq!(
                model.decode_state(&body[..parsed - 1]),
                Err(ModelError::IncompleteState),
                "{} shorter than its parser documents",
                model.code()
            );
            // One byte short of the measured layout never confirms writes.
            assert!(
                model
                    .decode_confirmed_state(&body[..measured - 1])
                    .is_none(),
                "{} shortened measured layout",
                model.code()
            );
            // A trailing byte stays readable for diagnostics but never confirms writes.
            let mut extended = body.to_vec();
            extended.push(0xAA);
            assert!(model.decode_state(&extended).is_ok(), "{}", model.code());
            assert!(
                model.decode_confirmed_state(&extended).is_none(),
                "{} extended measured layout",
                model.code()
            );
        }

        // A3944 documents a 73-byte parser prefix while A3948 documents the
        // complete 88-byte measured body including its trailing padding.
        let a3944 = state_body(A3944_FRAME);
        let prefix = ModelDriver::A3944
            .decode_state(&a3944[..73])
            .expect("A3944 parsed prefix");
        assert_eq!(prefix.model, ModelDriver::A3944);
        assert!(
            ModelDriver::A3944
                .decode_confirmed_state(&a3944[..73])
                .is_none()
        );
        let a3948 = state_body(A3948_FRAME);
        assert_eq!(
            ModelDriver::A3948.decode_state(&a3948[..73]),
            Err(ModelError::IncompleteState)
        );

        // The unread 15-byte tail cannot change a decoded state or confirm a write.
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
        ] {
            let body = state_body(frame);
            let decoded = model
                .decode_confirmed_state(body)
                .expect("measured family state");
            let mut changed_tail = body.to_vec();
            for byte in &mut changed_tail[73..88] {
                *byte ^= 0xFF;
            }
            assert_eq!(
                model.decode_confirmed_state(&changed_tail),
                Some(decoded),
                "{} ignores its unread tail",
                model.code()
            );
        }
    }

    #[test]
    fn family_shared_state_fields_follow_the_documented_offsets() {
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3945, A3945_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
        ] {
            let body = state_body(frame);
            let decoded = |body: &[u8]| {
                model.decode_confirmed_state(body).unwrap_or_else(|| {
                    panic!("{} confirmed family state", model.code());
                })
            };

            // Battery levels and charging flags at 2, 3 and 4, 5 on the five-step scale.
            let mut changed = body.to_vec();
            changed[2] = 5;
            changed[3] = 2;
            changed[4] = 1;
            changed[5] = 0;
            let state = decoded(&changed);
            assert_eq!(
                state.battery.left,
                Some(100),
                "{} left battery",
                model.code()
            );
            assert_eq!(
                state.battery.right,
                Some(40),
                "{} right battery",
                model.code()
            );
            assert_eq!(
                state.battery_charging_left,
                Some(true),
                "{} left charging flag",
                model.code()
            );
            assert_eq!(
                state.battery_charging_right,
                Some(false),
                "{} right charging flag",
                model.code()
            );
            for offset in [2, 3] {
                let mut out_of_scale = body.to_vec();
                out_of_scale[offset] = 6;
                assert_eq!(
                    model.decode_state(&out_of_scale),
                    Err(ModelError::InvalidBattery),
                    "{} battery offset {offset}",
                    model.code()
                );
            }

            // Firmware versions at 6..11 and 11..16.
            let mut changed = body.to_vec();
            changed[6..11].copy_from_slice(b"12.34");
            changed[11..16].copy_from_slice(b"56.78");
            let state = decoded(&changed);
            assert_eq!(
                firmware(&state),
                versions("12.34", "56.78"),
                "{} firmware",
                model.code()
            );
            let mut invalid_firmware = body.to_vec();
            invalid_firmware[6..11].copy_from_slice(b"XX.XX");
            assert_eq!(
                model.decode_state(&invalid_firmware),
                Err(ModelError::InvalidFirmware),
                "{} invalid left firmware",
                model.code()
            );
        }
    }

    #[test]
    fn family_serial_tws_and_case_rules_stay_model_specific() {
        for (model, frame, other_serial) in [
            (
                ModelDriver::A3944,
                A3944_FRAME,
                b"3945TEST00000000".as_slice(),
            ),
            (
                ModelDriver::A3945,
                A3945_FRAME,
                b"3948TEST00000000".as_slice(),
            ),
            (
                ModelDriver::A3948,
                A3948_FRAME,
                b"3944TEST00000000".as_slice(),
            ),
        ] {
            let body = state_body(frame);
            let mut foreign = body.to_vec();
            foreign[16..32].copy_from_slice(other_serial);
            assert_eq!(
                model.decode_state(&foreign),
                Err(ModelError::UnknownModel),
                "{} rejects another family serial",
                model.code()
            );
            assert!(
                model.decode_confirmed_state(&foreign).is_none(),
                "{} confirms only its own serial",
                model.code()
            );

            for (value, expected) in [
                (0, Some(false)),
                (1, Some(true)),
                (2, Some(false)),
                (u8::MAX, Some(false)),
            ] {
                let mut tws = body.to_vec();
                tws[1] = value;
                assert_eq!(
                    model
                        .decode_confirmed_state(&tws)
                        .expect("confirmed TWS state")
                        .tws_connected,
                    expected,
                    "{} TWS byte {value}",
                    model.code()
                );
            }
        }

        // A3945 carries the case battery at offset 69 on the five-step scale.
        let mut case = state_body(A3945_FRAME).to_vec();
        case[69] = 5;
        assert_eq!(
            ModelDriver::A3945
                .decode_confirmed_state(&case)
                .expect("case battery")
                .battery
                .case,
            Some(100)
        );
        case[69] = 6;
        assert_eq!(
            ModelDriver::A3945.decode_state(&case),
            Err(ModelError::InvalidBattery)
        );
        // The other layouts have no case field at that offset.
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
        ] {
            let mut body = state_body(frame).to_vec();
            body[69] = 5;
            let state = model
                .decode_confirmed_state(&body)
                .expect("confirmed family state");
            assert_eq!(state.battery.case, None, "{}", model.code());
        }
    }

    #[test]
    fn family_equalizer_preset_and_absent_marker_are_read_at_the_documented_offsets() {
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3945, A3945_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
        ] {
            let body = state_body(frame);
            let mut preset = body.to_vec();
            preset[32..34].copy_from_slice(&[0x34, 0x12]);
            let state = model
                .decode_confirmed_state(&preset)
                .expect("state with a little-endian preset");
            assert_eq!(
                state.equalizer.expect("equalizer").preset_id,
                0x1234,
                "{} preset id",
                model.code()
            );

            // A band block that starts with the absent marker reports no curve.
            let mut absent = body.to_vec();
            absent[34] = u8::MAX;
            let state = model
                .decode_confirmed_state(&absent)
                .expect("state with an absent first channel");
            assert_eq!(state.equalizer_left, None, "{}", model.code());
            if model == ModelDriver::A3945 {
                // The second channel remains readable and becomes the public curve.
                assert!(state.equalizer_right.is_some());
                assert_eq!(state.equalizer, state.equalizer_right);
            } else {
                assert_eq!(state.equalizer, None, "{}", model.code());
            }
        }

        // A3945 reads the second channel from the next ten-byte block.
        let mut absent_right = state_body(A3945_FRAME).to_vec();
        absent_right[44] = u8::MAX;
        let state = ModelDriver::A3945
            .decode_confirmed_state(&absent_right)
            .expect("state with an absent second channel");
        assert_eq!(state.equalizer_right, None);
        assert!(state.equalizer_left.is_some());
        assert_eq!(state.equalizer, state.equalizer_left);
    }

    #[test]
    fn family_flag_bytes_decode_only_zero_or_one() {
        for (model, frame, touch_tone) in [
            (ModelDriver::A3944, A3944_FRAME, A3944_TOUCH_TONE),
            (ModelDriver::A3945, A3945_FRAME, A3945_TOUCH_TONE),
            (ModelDriver::A3948, A3948_FRAME, A3948_TOUCH_TONE),
        ] {
            let body = state_body(frame);
            for value in [0u8, 1, 2, u8::MAX] {
                let mut changed = body.to_vec();
                changed[touch_tone] = value;
                let state = model
                    .decode_confirmed_state(&changed)
                    .expect("confirmed touch-tone state");
                let expected = match value {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                };
                assert_eq!(
                    state.touch_tone,
                    expected,
                    "{} touch tone {value}",
                    model.code()
                );
            }
        }

        // A3945's model-specific flags use the same mapping at their own offsets.
        let body = state_body(A3945_FRAME);
        for value in [0u8, 1, 2, u8::MAX] {
            let expected = match value {
                0 => Some(false),
                1 => Some(true),
                _ => None,
            };
            let mut gaming = body.to_vec();
            gaming[A3945_GAMING_MODE] = value;
            let state = ModelDriver::A3945
                .decode_confirmed_state(&gaming)
                .expect("confirmed A3945 gaming flag state");
            assert_eq!(state.gaming_mode, expected, "A3945 gaming mode {value}");

            let mut wearing = body.to_vec();
            wearing[openscl4_models::A3945_WEARING_DETECTION] = value;
            let state = ModelDriver::A3945
                .decode_confirmed_state(&wearing)
                .expect("confirmed A3945 wearing flag state");
            assert_eq!(
                state.wearing_detection, expected,
                "A3945 wearing detection {value}"
            );
        }
    }

    #[test]
    fn a3944_and_a3948_share_the_button_entry_order_and_enabled_byte_rule() {
        let entries = [
            0x00, 0x12, 0x00, 0x34, 0x01, 0x56, 0x01, 0x78, 0x00, 0x9A, 0x01, 0xBC,
        ];
        let order = [
            FamilyButton::LeftSinglePress,
            FamilyButton::RightSinglePress,
            FamilyButton::LeftDoublePress,
            FamilyButton::RightDoublePress,
            FamilyButton::LeftLongPress,
            FamilyButton::RightLongPress,
        ];
        let mut configurations = Vec::new();
        for (model, frame) in [
            (ModelDriver::A3944, A3944_FRAME),
            (ModelDriver::A3948, A3948_FRAME),
        ] {
            let mut body = state_body(frame).to_vec();
            body[55..67].copy_from_slice(&entries);
            let state = model
                .decode_confirmed_state(&body)
                .expect("confirmed family button state");
            let buttons = state.family_buttons.expect("family buttons");
            for (index, button) in order.into_iter().enumerate() {
                let action = entries[index * 2 + 1];
                assert_eq!(
                    buttons.status(button),
                    Some(FamilyButtonStatus {
                        enabled: None,
                        tws_enabled: None,
                        connected_action: action & 0x0F,
                        disconnected_action: action >> 4,
                    }),
                    "{} {button:?}",
                    model.code()
                );
            }
            configurations.push(buttons);
        }
        assert_eq!(configurations[0], configurations[1]);

        // A3945 has its own order: single presses come last and the enabled
        // byte is decoded.
        let mut body = state_body(A3945_FRAME).to_vec();
        body[54..66].copy_from_slice(&entries);
        let state = ModelDriver::A3945
            .decode_confirmed_state(&body)
            .expect("A3945 button state");
        let buttons = state.family_buttons.expect("A3945 family buttons");
        assert_eq!(
            buttons.status(FamilyButton::LeftDoublePress),
            Some(FamilyButtonStatus {
                enabled: Some(false),
                tws_enabled: None,
                connected_action: 2,
                disconnected_action: 1,
            })
        );
        assert_eq!(
            buttons.status(FamilyButton::LeftSinglePress),
            Some(FamilyButtonStatus {
                enabled: Some(false),
                tws_enabled: None,
                connected_action: 0x9A,
                disconnected_action: 0x9A,
            })
        );
    }

    #[test]
    fn family_equalizer_writes_keep_each_models_state_guards() {
        let setting = EqualizerSetting {
            preset_id: 2,
            volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
        };
        let invalid = || EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, 135],
        };

        // A3944 ignores its state argument entirely: empty, short and disconnected
        // states all produce the same DRC body, and only the curve is validated.
        let a3944_write = ModelDriver::A3944
            .equalizer_write_body(setting, state_body(A3944_FRAME))
            .expect("valid A3944 write");
        assert_eq!(a3944_write.len(), 22);
        assert_eq!(
            ModelDriver::A3944.equalizer_write_body(setting, &[]),
            Ok(a3944_write.clone())
        );
        let mut disconnected = state_body(A3944_FRAME).to_vec();
        disconnected[1] = 0;
        assert_eq!(
            ModelDriver::A3944.equalizer_write_body(setting, &disconnected),
            Ok(a3944_write.clone())
        );
        assert_eq!(
            ModelDriver::A3944.equalizer_write_body(invalid(), &[]),
            Err(ModelError::InvalidEqualizerWrite)
        );

        // A3945 requires a 72-byte state and both earbuds connected before
        // validating the curve.
        let a3945_state = state_body(A3945_FRAME);
        let a3945_write = ModelDriver::A3945
            .equalizer_write_body(setting, a3945_state)
            .expect("valid A3945 write");
        assert_eq!(a3945_write.len(), 22);
        assert_eq!(
            ModelDriver::A3945.equalizer_write_body(invalid(), &a3945_state[..71]),
            Err(ModelError::IncompleteState)
        );
        let mut a3945_disconnected = a3945_state.to_vec();
        a3945_disconnected[1] = 0;
        assert_eq!(
            ModelDriver::A3945.equalizer_write_body(setting, &a3945_disconnected),
            Err(ModelError::InvalidEqualizerWrite)
        );
        // The length check admits a longer state, as before.
        let mut a3945_longer = a3945_state.to_vec();
        a3945_longer.push(0);
        assert_eq!(
            ModelDriver::A3945.equalizer_write_body(setting, &a3945_longer),
            Ok(a3945_write)
        );

        // A3948 requires all 88 documented bytes and the TWS-connected flag
        // before validating the curve. Its unread trailing padding and extra
        // trailing bytes do not affect the body; the shared DRC payload matches
        // the A3944 write for the same curve.
        let a3948_state = state_body(A3948_FRAME);
        let a3948_write = ModelDriver::A3948
            .equalizer_write_body(setting, a3948_state)
            .expect("valid A3948 write");
        assert_eq!(a3948_write.len(), 22);
        assert_eq!(a3948_write, a3944_write);
        assert_eq!(
            ModelDriver::A3948.equalizer_write_body(invalid(), &a3948_state[..87]),
            Err(ModelError::IncompleteState)
        );
        for tws in [0, 2, u8::MAX] {
            let mut disconnected = a3948_state.to_vec();
            disconnected[1] = tws;
            assert_eq!(
                ModelDriver::A3948.equalizer_write_body(setting, &disconnected),
                Err(ModelError::InvalidEqualizerWrite),
                "TWS byte {tws}"
            );
            // The TWS guard precedes curve validation.
            assert_eq!(
                ModelDriver::A3948.equalizer_write_body(invalid(), &disconnected),
                Err(ModelError::InvalidEqualizerWrite)
            );
        }
        assert_eq!(
            ModelDriver::A3948.equalizer_write_body(invalid(), a3948_state),
            Err(ModelError::InvalidEqualizerWrite)
        );
        let mut changed_tail = a3948_state.to_vec();
        changed_tail[73..].fill(0xA5);
        assert_eq!(
            ModelDriver::A3948.equalizer_write_body(setting, &changed_tail),
            Ok(a3948_write.clone())
        );
        let mut a3948_longer = a3948_state.to_vec();
        a3948_longer.push(0);
        assert_eq!(
            ModelDriver::A3948.equalizer_write_body(setting, &a3948_longer),
            Ok(a3948_write)
        );
    }

    fn state_body(frame: &[u8]) -> &[u8] {
        assert_eq!(frame[5..7], [0x01, 0x01]);
        assert_eq!(
            usize::from(u16::from_le_bytes([frame[7], frame[8]])),
            frame.len()
        );
        &frame[9..frame.len() - 1]
    }

    fn firmware(state: &openscl4_models::DeviceState) -> (Option<String>, Option<String>) {
        (
            state.firmware_left.map(|version| version.to_string()),
            state.firmware_right.map(|version| version.to_string()),
        )
    }

    fn versions(left: &str, right: &str) -> (Option<String>, Option<String>) {
        (Some(left.to_owned()), Some(right.to_owned()))
    }

    fn state_with_model(model: ModelDriver) -> openscl4_models::DeviceState {
        model
            .decode_confirmed_state(state_body(match model {
                ModelDriver::A3944 => A3944_FRAME,
                ModelDriver::A3945 => A3945_FRAME,
                ModelDriver::A3948 => A3948_FRAME,
                _ => A3959_FRAME,
            }))
            .expect("confirmed family state")
    }
    #[test]
    fn a3959_reads_the_residual_flags_and_refuses_unknown_bytes() {
        let state = ModelDriver::A3959
            .decode_confirmed_state(state_body(A3959_FRAME))
            .expect("A3959 confirmed state");
        assert_eq!(state.touch_tone, Some(true));
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(state.surround_sound, Some(false));
        assert_eq!(state.settings.low_battery_prompt, Some(true));

        let mut body = state_body(A3959_FRAME).to_vec();
        body[74] = 2;
        body[77] = 9;
        let state = ModelDriver::A3959
            .decode_confirmed_state(&body)
            .expect("state with undocumented flags");
        assert_eq!(state.surround_sound, None);
        assert_eq!(state.settings.low_battery_prompt, None);
    }
}
