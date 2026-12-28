#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        AutoPowerOff, AutoPowerOffSetting, Button, ColorfulLights, ColorfulLightsMode,
        ColorfulLightsSetting, EqualizerSetting, Gesture, HostDevice, ModelDriver, ModelError,
        RgbColor, SoundMode, StereoEqualizer, paired_layout, registry,
    };

    const A3330_STATE: &[u8] = include_bytes!("../../../data/a3330-paired-state.bin");
    const A3388_STATE: &[u8] = include_bytes!("../../../data/a3388-paired-state.bin");
    const A3876_STATE: &[u8] = include_bytes!("../../../data/a3876-paired-state.bin");
    const D1101_STATE: &[u8] = include_bytes!("../../../data/d1101-paired-state.bin");
    const A3062_STATE: &[u8] = include_bytes!("../../../data/a3062-pilot-state.bin");

    /// The reference curve used by the legacy DRC test, extended with the two
    /// invisible bands' defaults.
    const REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [-60, 60, 23, 120, 22, -120, -4, 16, 0, -120],
    };
    /// The reference curve encoded on the wire, from the legacy fixed example.
    const REFERENCE_BANDS: [u8; 10] = [0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00];
    /// A ten-band curve with every gain at zero, as the reference states report.
    const ZERO_BANDS: [u8; 10] = [0x78; 10];

    fn body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x01, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    #[test]
    fn identifies_each_paired_model_from_its_measured_state() {
        for (fixture, model) in [
            (A3330_STATE, ModelDriver::A3330),
            (A3388_STATE, ModelDriver::A3388),
            (A3876_STATE, ModelDriver::A3876),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let body = body(fixture);
            assert_eq!(registry::identify_state(body), Ok(model), "{model:?}");
        }
    }

    #[test]
    fn identifies_each_paired_model_from_its_identity_layout() {
        for (fixture, model) in [
            (A3330_STATE, ModelDriver::A3330),
            (A3388_STATE, ModelDriver::A3388),
            (A3876_STATE, ModelDriver::A3876),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let body = body(fixture);
            let mut identity = Vec::with_capacity(26);
            identity.extend_from_slice(&body[4..14]);
            identity.extend_from_slice(&body[14..30]);
            assert_eq!(identity.len(), 26);
            assert_eq!(ModelDriver::identify(&identity), Ok(model), "{model:?}");
        }
    }

    #[test]
    fn confirmed_layout_requires_the_measured_capture_length() {
        for (fixture, model) in [
            (A3330_STATE, ModelDriver::A3330),
            (A3388_STATE, ModelDriver::A3388),
            (A3876_STATE, ModelDriver::A3876),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let body = body(fixture);
            assert!(
                model.decode_confirmed_state(body).is_some(),
                "measured {} state",
                model.code()
            );
            let mut short = body.to_vec();
            short.pop();
            assert!(
                model.decode_confirmed_state(&short).is_none(),
                "one byte short for {}",
                model.code()
            );
            let mut extra = body.to_vec();
            extra.push(0);
            assert!(
                model.decode_confirmed_state(&extra).is_none(),
                "trailing byte for {}",
                model.code()
            );
        }
    }

    #[test]
    fn rejects_a_state_whose_serial_names_another_model() {
        for (fixture, model) in [
            (A3330_STATE, ModelDriver::A3330),
            (A3388_STATE, ModelDriver::A3388),
            (A3876_STATE, ModelDriver::A3876),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let mut body = body(fixture).to_vec();
            body[14..30].copy_from_slice(b"9999TEST00000000");
            assert!(model.decode_confirmed_state(&body).is_none());
            assert_eq!(
                registry::identify_state(&body),
                Err(ModelError::UnknownModel)
            );
        }
    }

    #[test]
    fn reads_the_a3330_state() {
        let state = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(state.model, ModelDriver::A3330);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(40));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("04.27".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|version| version.to_string()),
            Some("04.27".to_owned())
        );
        let paired = state.paired.expect("paired readings");
        assert_eq!(paired.tws.connected, Some(true));
        assert_eq!(paired.tws.host, HostDevice::Right);
        assert_eq!(paired.buttons_enabled, Some(true));
        assert_eq!(paired.touch_tone, Some(true));
        assert_eq!(paired.low_battery_prompt, Some(true));
        assert_eq!(paired.dual_connections_enabled, Some(false));
        assert_eq!(paired.ldac, None);
        assert_eq!(paired.colorful_lights, None);
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [11, 15, 16, 11, 4, 0, 0, 0, 0, 0],
            })
        );
        assert_eq!(state.sound_mode, None);
    }

    #[test]
    fn reads_the_a3388_state() {
        let state = ModelDriver::A3388
            .decode_confirmed_state(body(A3388_STATE))
            .expect("confirmed A3388 state");
        assert_eq!(state.battery.left, Some(90));
        assert_eq!(state.battery.right, Some(90));
        assert_eq!(state.battery.case, Some(80));
        let paired = state.paired.expect("paired readings");
        assert_eq!(paired.tws.host, HostDevice::Left);
        assert_eq!(paired.touch_tone, Some(true));
        assert_eq!(paired.low_battery_prompt, Some(true));
        assert_eq!(paired.dual_connections_enabled, Some(true));
        assert_eq!(paired.buttons_enabled, Some(true));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 5,
                volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, -120, -120],
            })
        );
    }

    #[test]
    fn reads_the_a3876_state_and_its_light_settings() {
        let state = ModelDriver::A3876
            .decode_confirmed_state(body(A3876_STATE))
            .expect("confirmed A3876 state");
        assert_eq!(state.battery.left, Some(60));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, None);
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("03.15".to_owned())
        );
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        let paired = state.paired.expect("paired readings");
        assert_eq!(
            paired.colorful_lights,
            Some(ColorfulLights {
                enabled: Some(true),
                brightness: Some(4),
                auto_lights_off_minutes: Some(45),
                mode: Some(ColorfulLightsMode::Breathing),
                color: RgbColor {
                    red: 23,
                    green: 187,
                    blue: 239,
                },
            })
        );
        assert_eq!(paired.volume_balance, Some(0));
        assert_eq!(paired.voice_prompt, Some(true));
        assert_eq!(paired.dual_connections_enabled, Some(true));
        assert_eq!(paired.touch_tone, None);
        assert_eq!(state.equalizer.map(|eq| eq.preset_id), Some(0xfefe));
    }

    #[test]
    fn reads_the_d1101_state_ldac_and_flags() {
        let state = ModelDriver::D1101
            .decode_confirmed_state(body(D1101_STATE))
            .expect("confirmed D1101 state");
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(10));
        assert_eq!(state.battery.case, None);
        let paired = state.paired.expect("paired readings");
        assert_eq!(paired.ldac, Some(false));
        assert_eq!(paired.buttons_enabled, Some(true));
        assert_eq!(paired.low_battery_prompt, Some(true));
        assert_eq!(paired.dual_connections_enabled, Some(true));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [40, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            })
        );
    }

    #[test]
    fn an_absent_earbud_or_case_is_not_a_confirmed_level() {
        // A3388 captures with one earbud out of the case report the case byte
        // as 0xFF; the legacy handler reports no level for it.
        let mut body = body(A3388_STATE).to_vec();
        body[35] = u8::MAX;
        body[2] = u8::MAX;
        let state = ModelDriver::A3388
            .decode_confirmed_state(&body)
            .expect("the rest of the state is readable");
        assert_eq!(state.battery.case, None);
        assert_eq!(state.battery.left, None);
        assert_eq!(state.battery.right, Some(90));
    }

    #[test]
    fn writes_the_a3330_drc_curve() {
        let state = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(ModelDriver::A3330.equalizer_command(), [0x02, 0x83]);
        assert_eq!(
            state
                .model
                .equalizer_write_body(REFERENCE_CURVE, body(A3330_STATE)),
            Ok(vec![
                0xfe, 0xfe, // preset
                0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, // curve
                0x6d, 0x86, 0x70, 0x88, 0x7b, 0x66, 0x7e, 0x79, 0x78, 0x00, // DRC
            ])
        );
    }

    #[test]
    fn writes_the_a3388_two_channel_curve() {
        let state = ModelDriver::A3388
            .decode_confirmed_state(body(A3388_STATE))
            .expect("confirmed A3388 state");
        assert_eq!(ModelDriver::A3388.equalizer_command(), [0x02, 0x83]);
        assert_eq!(
            state
                .model
                .equalizer_write_body(REFERENCE_CURVE, body(A3388_STATE)),
            Ok(vec![
                0xfe, 0xfe, // preset
                0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, // left
                0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, // right
            ])
        );
    }

    #[test]
    fn writes_the_a3876_first_channel_with_drc() {
        let state = ModelDriver::A3876
            .decode_confirmed_state(body(A3876_STATE))
            .expect("confirmed A3876 state");
        assert_eq!(ModelDriver::A3876.equalizer_command(), [0x02, 0x83]);
        assert_eq!(
            state
                .model
                .equalizer_write_body(REFERENCE_CURVE, body(A3876_STATE)),
            Ok(vec![
                0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x6d, 0x86,
                0x70, 0x88, 0x7b, 0x66, 0x7e, 0x79, 0x78, 0x00,
            ])
        );
    }

    #[test]
    fn writes_the_d1101_two_channel_curve_on_the_plain_equalizer_command() {
        let state = ModelDriver::D1101
            .decode_confirmed_state(body(D1101_STATE))
            .expect("confirmed D1101 state");
        assert_eq!(ModelDriver::D1101.equalizer_command(), [0x02, 0x81]);
        assert_eq!(
            state
                .model
                .equalizer_write_body(REFERENCE_CURVE, body(D1101_STATE)),
            Ok(vec![
                0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x3c, 0xb4,
                0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00,
            ])
        );
    }

    #[test]
    fn gaming_mode_is_writable_only_on_the_a3876() {
        let a3876 = ModelDriver::A3876
            .decode_confirmed_state(body(A3876_STATE))
            .expect("confirmed A3876 state");
        assert_eq!(a3876.gaming_mode_write(true), Ok([1]));
        assert_eq!(a3876.gaming_mode_write(false), Ok([0]));

        let a3330 = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(
            a3330.gaming_mode_write(true),
            Err(ModelError::InvalidGamingModeWrite)
        );
    }

    #[test]
    fn auto_power_off_follows_each_model_duration_table() {
        for (fixture, model) in [
            (A3876_STATE, ModelDriver::A3876),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed state");
            let duration = state.auto_power_off.expect("reported value").duration;
            let write = state
                .auto_power_off_write(AutoPowerOffSetting::Disabled)
                .expect("supported disable");
            assert_eq!(write.body(), [0, duration]);
            assert_eq!(
                write.expected(),
                AutoPowerOff {
                    enabled: false,
                    duration,
                }
            );
            let write = state
                .auto_power_off_write(AutoPowerOffSetting::Enabled(3))
                .expect("last supported duration");
            assert_eq!(write.body(), [1, 3]);
            assert_eq!(
                state.auto_power_off_write(AutoPowerOffSetting::Enabled(4)),
                Err(ModelError::InvalidAutoPowerOffWrite)
            );
        }

        let a3330 = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(
            a3330.auto_power_off_write(AutoPowerOffSetting::Disabled),
            Err(ModelError::InvalidAutoPowerOffWrite)
        );
    }

    #[test]
    fn buttons_enabled_and_ldac_are_model_specific_writes() {
        let d1101 = ModelDriver::D1101
            .decode_confirmed_state(body(D1101_STATE))
            .expect("confirmed D1101 state");
        // The wire flag is inverted: enabling the buttons writes zero.
        assert_eq!(d1101.buttons_enabled_write(true), Ok([0]));
        assert_eq!(d1101.buttons_enabled_write(false), Ok([1]));
        assert_eq!(d1101.ldac_write(true), Ok([1]));
        assert_eq!(d1101.ldac_write(false), Ok([0]));

        let a3330 = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(a3330.buttons_enabled_write(false), Ok([1]));
        assert_eq!(a3330.ldac_write(true), Err(ModelError::InvalidLdacWrite));

        let a3876 = ModelDriver::A3876
            .decode_confirmed_state(body(A3876_STATE))
            .expect("confirmed A3876 state");
        assert_eq!(
            a3876.buttons_enabled_write(true),
            Err(ModelError::InvalidButtonsEnabledWrite)
        );
        assert_eq!(a3876.ldac_write(true), Err(ModelError::InvalidLdacWrite));
    }

    #[test]
    fn capabilities_separate_the_paired_models() {
        let a3330 = ModelDriver::A3330.capabilities();
        assert!(a3330.equalizer_write);
        assert!(a3330.buttons_enabled_write);
        assert!(a3330.case_battery);
        assert!(!a3330.ldac_write);
        assert!(!a3330.colorful_lights);
        assert!(!a3330.gaming_mode_write);
        assert!(a3330.touch_tone_write);
        assert!(a3330.low_battery_prompt_write);
        assert!(!a3330.voice_prompt_write);
        assert!(a3330.call_button_configuration_write);
        assert!(a3330.dual_connections_write);
        assert!(a3330.dual_connections_peer_read);
        assert!(a3330.dual_connections_peer_forget);
        assert!(a3330.dual_connections_peer_connect);

        let a3388 = ModelDriver::A3388.capabilities();
        assert!(a3388.case_battery);
        assert!(!a3388.ldac_write);
        assert!(a3388.touch_tone_write);
        assert!(a3388.low_battery_prompt_write);
        assert!(!a3388.voice_prompt_write);
        assert!(!a3388.call_button_configuration_write);
        assert!(a3388.dual_connections_peer_read);
        assert!(a3388.dual_connections_peer_connect);

        let a3876 = ModelDriver::A3876.capabilities();
        assert!(a3876.equalizer_write);
        assert!(a3876.gaming_mode_write);
        assert!(a3876.auto_power_off_write);
        assert!(a3876.colorful_lights);
        assert!(a3876.volume_balance);
        assert!(!a3876.case_battery);
        assert!(!a3876.buttons_enabled_write);
        assert!(!a3876.touch_tone_write);
        assert!(!a3876.low_battery_prompt_write);
        assert!(a3876.voice_prompt_write);
        assert!(a3876.dual_connections_peer_read);
        assert!(a3876.dual_connections_peer_connect);

        let d1101 = ModelDriver::D1101.capabilities();
        assert!(d1101.equalizer_write);
        assert!(d1101.auto_power_off_write);
        assert!(d1101.ldac_write);
        assert!(d1101.buttons_enabled_write);
        assert!(!d1101.case_battery);
        assert!(!d1101.gaming_mode_write);
        assert!(!d1101.touch_tone_write);
        assert!(d1101.low_battery_prompt_write);
        assert!(!d1101.voice_prompt_write);
        assert!(d1101.dual_connections_peer_read);
        assert!(d1101.dual_connections_peer_forget);
        assert!(d1101.dual_connections_peer_connect);
    }

    #[test]
    fn the_paired_models_keep_the_ten_band_path_and_no_sound_mode() {
        let state = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(state.sound_mode, None);
        assert_eq!(ModelDriver::A3330.equalizer_bands(), 10);
        assert!(ModelDriver::A3330.equalizer_is_writable(REFERENCE_CURVE));
        assert_eq!(
            ModelDriver::A3330
                .equalizer_write_body(
                    EqualizerSetting {
                        preset_id: 0,
                        volume_adjustments: [0; 10],
                    },
                    body(A3330_STATE),
                )
                .map(|body| body.len()),
            Ok(22)
        );
    }

    #[test]
    fn rejects_unrecognized_tws_host_values() {
        let mut body = body(A3330_STATE).to_vec();
        body[0] = 2;
        assert_eq!(
            ModelDriver::A3330.decode_state(&body),
            Err(ModelError::InvalidStateValue)
        );
        assert!(ModelDriver::A3330.decode_confirmed_state(&body).is_none());
    }

    #[test]
    fn absent_equalizer_block_reports_no_curve() {
        let mut body = body(A3330_STATE).to_vec();
        body[52] = u8::MAX;
        let state = ModelDriver::A3330
            .decode_confirmed_state(&body)
            .expect("the rest of the state is readable");
        assert_eq!(state.equalizer, None);
    }

    #[test]
    fn paired_models_have_no_sound_mode_command() {
        assert_eq!(
            ModelDriver::A3330.decode_state(&[0; 10]),
            Err(ModelError::IncompleteState)
        );
        assert_eq!(SoundMode::Normal.code(), "Normal");
        assert!(!ModelDriver::A3876.capabilities().ambient_sound_mode_write);
    }

    #[test]
    fn reads_the_a3876_equalizer_channels_independently() {
        let mut body = body(A3876_STATE).to_vec();
        body[36..38].copy_from_slice(&[0xfe, 0xfe]);
        body[38..48].copy_from_slice(&REFERENCE_BANDS);
        body[48..58].copy_from_slice(&ZERO_BANDS);
        let state = ModelDriver::A3876
            .decode_confirmed_state(&body)
            .expect("confirmed A3876 state");
        assert_eq!(state.equalizer, Some(REFERENCE_CURVE));
        assert_eq!(state.equalizer_left, Some(REFERENCE_CURVE));
        assert_eq!(
            state.equalizer_right,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            }),
            "the second channel keeps its own confirmed curve"
        );
    }

    #[test]
    fn a_stereo_write_needs_a_state_that_reports_both_channels() {
        let expected = StereoEqualizer {
            left: Some(REFERENCE_CURVE),
            right: Some(REFERENCE_CURVE),
        };
        let state = ModelDriver::A3876
            .decode_confirmed_state(body(A3876_STATE))
            .expect("confirmed state");
        assert!(state.reports_equalizer_channels(expected));

        let mut absent = body(A3876_STATE).to_vec();
        // 0xFF marks an equalizer channel the device does not report.
        absent[48] = u8::MAX;
        let state = ModelDriver::A3876
            .decode_confirmed_state(&absent)
            .expect("the rest of the state is readable");
        assert_eq!(
            state.equalizer_left,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(state.equalizer_right, None);
        assert!(!state.reports_equalizer_channels(expected));

        // A single-channel write expects no second channel.
        let single = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert!(single.reports_equalizer_channels(
            ModelDriver::A3330.equalizer_expected_state(REFERENCE_CURVE)
        ));
    }

    #[test]
    fn a_single_reported_curve_fills_the_channels_the_legacy_model_carries() {
        for (fixture, model) in [
            (A3388_STATE, ModelDriver::A3388),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed state");
            let curve = state.equalizer.expect("reported curve");
            assert_eq!(state.equalizer_left, Some(curve), "{model:?}");
            assert_eq!(
                state.equalizer_right,
                Some(curve),
                "{model:?} repeats the single measured curve for both channels"
            );
        }

        let a3330 = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(a3330.equalizer_left, a3330.equalizer);
        assert_eq!(
            a3330.equalizer_right, None,
            "the A3330 state reports one channel"
        );
    }

    /// The A3388 and D1101 state models carry two equalizer channels but parse
    /// one measured curve and repeat it for both. The repeated channel is a
    /// documented legacy rule, not a second measurement, so a write can only be
    /// confirmed against the one measured curve.
    #[test]
    fn a_repeated_equalizer_channel_is_not_read_back_evidence() {
        for (fixture, model) in [
            (A3388_STATE, ModelDriver::A3388),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let layout = paired_layout(model).expect("paired layout");
            assert_eq!(
                layout.equalizer_channels, 2,
                "{model:?} keeps the two channels of the legacy state model"
            );
            assert!(
                layout.equalizer_right_bands.is_none(),
                "{model:?} measures one equalizer curve"
            );

            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed state");
            let measured = state.equalizer_left.expect("measured curve");
            assert_eq!(
                state.equalizer_right,
                Some(measured),
                "{model:?} repeats the one measured curve for the second channel"
            );

            // The fresh read-back is expected to report only the measured curve:
            // the repeated second channel must not count as a second measurement.
            assert_eq!(
                model.equalizer_expected_state(REFERENCE_CURVE),
                StereoEqualizer {
                    left: Some(REFERENCE_CURVE),
                    right: None,
                },
                "{model:?}"
            );
        }
    }

    #[test]
    fn an_equalizer_write_expects_only_the_separately_measured_channels() {
        let both = StereoEqualizer {
            left: Some(REFERENCE_CURVE),
            right: Some(REFERENCE_CURVE),
        };
        // The A3876 state measures both channels, so both are confirmed.
        assert_eq!(
            ModelDriver::A3876.equalizer_expected_state(REFERENCE_CURVE),
            both
        );
        // The A3330, A3388 and D1101 states report one measured curve.
        let one = StereoEqualizer {
            left: Some(REFERENCE_CURVE),
            right: None,
        };
        for model in [ModelDriver::A3330, ModelDriver::A3388, ModelDriver::D1101] {
            assert_eq!(
                model.equalizer_expected_state(REFERENCE_CURVE),
                one,
                "{model:?}"
            );
        }
        // Models with one decoded curve keep confirming through that curve.
        assert_eq!(
            ModelDriver::A3062.equalizer_expected_state(REFERENCE_CURVE),
            StereoEqualizer {
                left: Some(REFERENCE_CURVE),
                right: None,
            }
        );
    }

    #[test]
    fn an_equalizer_write_needs_both_earbuds_when_the_model_reports_them() {
        for (fixture, model) in [
            (A3330_STATE, ModelDriver::A3330),
            (A3388_STATE, ModelDriver::A3388),
            (A3876_STATE, ModelDriver::A3876),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            let connected = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed state");
            assert_eq!(connected.tws_connected, Some(true), "{model:?}");
            assert!(connected.equalizer_write_available(), "{model:?}");

            let mut disconnected = body(fixture).to_vec();
            // Body offset 1 is the measured TWS connection flag.
            disconnected[1] = 0;
            let disconnected = model
                .decode_confirmed_state(&disconnected)
                .expect("confirmed one-earbud state");
            assert_eq!(disconnected.tws_connected, Some(false), "{model:?}");
            assert!(
                !disconnected.equalizer_write_available(),
                "{model:?} cannot confirm an equalizer write with one earbud"
            );
        }

        let headphones = ModelDriver::A3062
            .decode_confirmed_state(body(A3062_STATE))
            .expect("confirmed A3062 state");
        assert_eq!(headphones.tws_connected, None);
        assert!(headphones.equalizer_write_available());
    }

    #[test]
    fn an_ldac_write_needs_both_earbuds() {
        let connected = ModelDriver::D1101
            .decode_confirmed_state(body(D1101_STATE))
            .expect("confirmed state");
        assert!(connected.ldac_write_available());

        let mut disconnected = body(D1101_STATE).to_vec();
        // Body offset 1 is the measured TWS connection flag.
        disconnected[1] = 0;
        let disconnected = ModelDriver::D1101
            .decode_confirmed_state(&disconnected)
            .expect("confirmed one-earbud state");
        assert_eq!(disconnected.tws_connected, Some(false));
        assert!(
            !disconnected.ldac_write_available(),
            "LDAC is read-only with one earbud"
        );

        let headphones = ModelDriver::A3062
            .decode_confirmed_state(body(A3062_STATE))
            .expect("confirmed A3062 state");
        // The A3062 reports LDAC in its settings snapshot and confirms the
        // write with the dedicated 01 7F request.
        assert!(headphones.ldac_write_available());
    }

    #[test]
    fn unknown_flag_bytes_are_not_confirmed_values() {
        let mut raw = body(A3876_STATE).to_vec();
        raw[79] = 0x02;
        let state = ModelDriver::A3876
            .decode_confirmed_state(&raw)
            .expect("confirmed state");
        assert_eq!(
            state.gaming_mode, None,
            "an unmeasured gaming-mode byte is unknown"
        );
        raw[79] = 1;
        assert_eq!(
            ModelDriver::A3876
                .decode_confirmed_state(&raw)
                .expect("confirmed state")
                .gaming_mode,
            Some(true)
        );

        let mut raw = body(D1101_STATE).to_vec();
        raw[57] = 0x02;
        let state = ModelDriver::D1101
            .decode_confirmed_state(&raw)
            .expect("confirmed state");
        assert_eq!(state.paired.and_then(|paired| paired.ldac), None);
        raw[57] = 1;
        assert_eq!(
            ModelDriver::D1101
                .decode_confirmed_state(&raw)
                .expect("confirmed state")
                .paired
                .and_then(|paired| paired.ldac),
            Some(true)
        );

        let mut raw = body(D1101_STATE).to_vec();
        raw[54] = 0x02;
        let state = ModelDriver::D1101
            .decode_confirmed_state(&raw)
            .expect("confirmed state");
        assert_eq!(state.paired.and_then(|paired| paired.buttons_enabled), None);
        raw[54] = 1;
        assert_eq!(
            ModelDriver::D1101
                .decode_confirmed_state(&raw)
                .expect("confirmed state")
                .paired
                .and_then(|paired| paired.buttons_enabled),
            Some(false)
        );
    }

    #[test]
    fn an_unknown_tws_byte_is_not_a_confirmed_disconnection() {
        // Body offset 1 is the measured TWS connection flag. The legacy parser
        // accepts only 0 and 1, so any other byte is unknown rather than a
        // confirmed disconnection in either representation.
        let state = ModelDriver::A3330
            .decode_confirmed_state(&with_byte(A3330_STATE, 1, 2))
            .expect("the rest of the state is readable");
        assert_eq!(state.tws_connected, None);
        assert_eq!(
            state.paired.expect("paired readings").tws.connected,
            None,
            "an unmeasured connection byte is not a confirmed disconnection"
        );

        for (byte, expected) in [(0, Some(false)), (1, Some(true))] {
            let state = ModelDriver::A3330
                .decode_confirmed_state(&with_byte(A3330_STATE, 1, byte))
                .expect("confirmed state");
            assert_eq!(state.tws_connected, expected, "byte {byte}");
            assert_eq!(
                state.paired.expect("paired readings").tws.connected,
                expected,
                "byte {byte}"
            );
        }
    }

    #[test]
    fn auto_power_off_accepts_only_the_model_duration_table() {
        let mut raw = body(A3876_STATE).to_vec();
        for duration in 0..=3 {
            raw[76] = 1;
            raw[77] = duration;
            assert_eq!(
                ModelDriver::A3876
                    .decode_confirmed_state(&raw)
                    .expect("confirmed state")
                    .auto_power_off,
                Some(AutoPowerOff {
                    enabled: true,
                    duration,
                }),
                "index {duration}"
            );
        }
        for duration in [4, u8::MAX] {
            raw[77] = duration;
            assert_eq!(
                ModelDriver::A3876
                    .decode_confirmed_state(&raw)
                    .expect("confirmed state")
                    .auto_power_off,
                None,
                "index {duration} is outside the A3876 table"
            );
        }
        raw[76] = 0x02;
        raw[77] = 1;
        assert_eq!(
            ModelDriver::A3876
                .decode_confirmed_state(&raw)
                .expect("confirmed state")
                .auto_power_off,
            None,
            "an unmeasured enabled byte is unknown"
        );
    }

    #[test]
    fn disabling_auto_power_off_keeps_an_in_table_index() {
        let mut raw = body(A3876_STATE).to_vec();
        raw[76] = 1;
        raw[77] = 3;
        let state = ModelDriver::A3876
            .decode_confirmed_state(&raw)
            .expect("confirmed state");
        let write = state
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("supported disable");
        assert_eq!(write.body(), [0, 3]);
        assert_eq!(
            write.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 3,
            }
        );

        raw[77] = 4;
        let unknown = ModelDriver::A3876
            .decode_confirmed_state(&raw)
            .expect("the rest of the state is readable");
        assert_eq!(unknown.auto_power_off, None);
        assert_eq!(
            unknown.auto_power_off_write(AutoPowerOffSetting::Disabled),
            Err(ModelError::InvalidAutoPowerOffWrite)
        );
    }

    /// Patches one body byte of a paired reference state.
    fn with_byte(fixture: &[u8], offset: usize, byte: u8) -> Vec<u8> {
        let mut body = body(fixture).to_vec();
        body[offset] = byte;
        body
    }

    #[test]
    fn reads_the_button_gestures_of_each_paired_state() {
        for (model, fixture, expected) in [
            (
                ModelDriver::A3330,
                A3330_STATE,
                &[
                    (Button::Left, Gesture::Double, Some(1), Some(6)),
                    (Button::Right, Gesture::Double, Some(0), Some(6)),
                    (Button::Left, Gesture::Triple, Some(3), Some(3)),
                    (Button::Right, Gesture::Triple, Some(3), Some(3)),
                    (Button::Left, Gesture::Long, Some(6), None),
                    (Button::Right, Gesture::Long, Some(6), None),
                ][..],
            ),
            (
                ModelDriver::A3388,
                A3388_STATE,
                &[
                    (Button::Left, Gesture::Double, Some(6), Some(6)),
                    (Button::Right, Gesture::Double, Some(6), Some(6)),
                    (Button::Left, Gesture::Triple, Some(2), Some(3)),
                    (Button::Right, Gesture::Triple, Some(3), Some(3)),
                ][..],
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                &[
                    (Button::Left, Gesture::Single, None, None),
                    (Button::Right, Gesture::Single, Some(6), None),
                    (Button::Left, Gesture::Double, Some(3), None),
                    (Button::Right, Gesture::Double, Some(3), Some(6)),
                    (Button::Left, Gesture::Triple, None, None),
                    (Button::Right, Gesture::Triple, Some(5), None),
                    (Button::Left, Gesture::Long, None, None),
                    (Button::Right, Gesture::Long, Some(0), None),
                ][..],
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                &[
                    (Button::Left, Gesture::Single, Some(6), Some(6)),
                    (Button::Right, Gesture::Single, Some(6), None),
                    (Button::Left, Gesture::Double, Some(2), Some(3)),
                    (Button::Right, Gesture::Double, Some(3), None),
                    (Button::Left, Gesture::Triple, None, None),
                    (Button::Right, Gesture::Triple, None, None),
                    (Button::Left, Gesture::Long, Some(1), None),
                    (Button::Right, Gesture::Long, Some(0), None),
                ][..],
            ),
        ] {
            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed paired state");
            let buttons = state
                .paired
                .and_then(|paired| paired.buttons)
                .expect("button block");
            for (button, gesture, connected, disconnected) in expected {
                let status = buttons
                    .status(*button, *gesture)
                    .unwrap_or_else(|| panic!("{model:?} {button:?} {gesture:?}"));
                assert_eq!(
                    status.action(true),
                    *connected,
                    "{model:?} {button:?} {gesture:?} connected half"
                );
                assert_eq!(
                    status.action(false),
                    *disconnected,
                    "{model:?} {button:?} {gesture:?} disconnected half"
                );
            }
        }

        // Gestures a model does not register report no status at all.
        let a3330 = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state")
            .paired
            .and_then(|paired| paired.buttons)
            .expect("button block");
        assert_eq!(a3330.status(Button::Left, Gesture::Single), None);
        let a3388 = ModelDriver::A3388
            .decode_confirmed_state(body(A3388_STATE))
            .expect("confirmed A3388 state")
            .paired
            .and_then(|paired| paired.buttons)
            .expect("button block");
        assert_eq!(a3388.status(Button::Left, Gesture::Long), None);
    }

    #[test]
    fn unknown_button_action_bytes_are_not_confirmed_values() {
        for (model, fixture, offset, button, gesture, action) in [
            (
                ModelDriver::A3330,
                A3330_STATE,
                37,
                Button::Left,
                Gesture::Double,
                0,
            ),
            (
                ModelDriver::A3388,
                A3388_STATE,
                37,
                Button::Left,
                Gesture::Double,
                0,
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                61,
                Button::Left,
                Gesture::Double,
                0,
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                45,
                Button::Left,
                Gesture::Double,
                2,
            ),
        ] {
            // 0x07 is outside every paired action table and is not the 0xF marker.
            let raw = with_byte(fixture, offset, 0x07);
            let state = model
                .decode_confirmed_state(&raw)
                .expect("the rest of the state is readable");
            assert_eq!(
                state
                    .paired
                    .and_then(|paired| paired.buttons)
                    .and_then(|buttons| buttons.status(button, gesture)),
                None,
                "{model:?} unknown action byte"
            );
            assert_eq!(
                state.paired_button_write(button, gesture, action),
                Err(ModelError::InvalidButtonWrite),
                "{model:?} refuses the write before a frame"
            );
        }

        // The legacy TWS parser accepts only 0 and 1 for the connection flag.
        let raw = with_byte(A3330_STATE, 1, 2);
        let state = ModelDriver::A3330
            .decode_confirmed_state(&raw)
            .expect("the rest of the state is readable");
        assert_eq!(
            state.tws_connected, None,
            "an unmeasured connection byte is unknown"
        );
        assert_eq!(
            state.paired_button_write(Button::Left, Gesture::Double, 3),
            Err(ModelError::InvalidButtonWrite),
            "the TWS half cannot be selected from an unknown connection byte"
        );
    }

    #[test]
    fn writes_button_actions_with_the_legacy_side_and_button_id() {
        for (model, fixture, button, gesture, action, expected) in [
            (
                ModelDriver::A3330,
                A3330_STATE,
                Button::Left,
                Gesture::Double,
                3,
                [0, 0, 0x63],
            ),
            (
                ModelDriver::A3330,
                A3330_STATE,
                Button::Right,
                Gesture::Triple,
                5,
                [1, 5, 0x35],
            ),
            (
                ModelDriver::A3388,
                A3388_STATE,
                Button::Left,
                Gesture::Triple,
                6,
                [0, 5, 0x36],
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                Button::Left,
                Gesture::Single,
                0,
                [0, 2, 0xF0],
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                Button::Right,
                Gesture::Long,
                3,
                [1, 1, 0xF3],
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                Button::Left,
                Gesture::Double,
                14,
                [0, 0, 0xFE],
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                Button::Left,
                Gesture::Single,
                2,
                [0, 2, 0x62],
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                Button::Left,
                Gesture::Double,
                5,
                [0, 0, 0x35],
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                Button::Right,
                Gesture::Long,
                1,
                [1, 1, 0xF1],
            ),
        ] {
            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed paired state");
            let write = state
                .paired_button_write(button, gesture, action)
                .unwrap_or_else(|error| panic!("{model:?} {button:?} {gesture:?}: {error}"));
            assert_eq!(
                write.body(),
                expected,
                "{model:?} {button:?} {gesture:?} action {action}"
            );
            assert!(write.expected().tws_connected());
            assert!(
                !write.expected().matches(state),
                "the unchanged state carries the old action and cannot confirm the write"
            );
        }

        // The half selected by the TWS status at write time is the changed one.
        let disconnected = with_byte(A3330_STATE, 1, 0);
        let state = ModelDriver::A3330
            .decode_confirmed_state(&disconnected)
            .expect("confirmed one-earbud state");
        let write = state
            .paired_button_write(Button::Left, Gesture::Double, 3)
            .expect("the disconnected half is writable");
        assert_eq!(write.body(), [0, 0, 0x31]);
        assert!(!write.expected().tws_connected());
    }

    #[test]
    fn refuses_button_actions_outside_the_model_table() {
        for (model, fixture, button, gesture, action) in [
            (
                ModelDriver::A3330,
                A3330_STATE,
                Button::Left,
                Gesture::Double,
                4,
            ),
            (
                ModelDriver::A3388,
                A3388_STATE,
                Button::Left,
                Gesture::Double,
                14,
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                Button::Left,
                Gesture::Double,
                4,
            ),
            (
                ModelDriver::A3876,
                A3876_STATE,
                Button::Left,
                Gesture::Single,
                14,
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                Button::Left,
                Gesture::Long,
                6,
            ),
            (
                ModelDriver::D1101,
                D1101_STATE,
                Button::Left,
                Gesture::Double,
                0,
            ),
            // A gesture the model does not register.
            (
                ModelDriver::A3330,
                A3330_STATE,
                Button::Left,
                Gesture::Single,
                0,
            ),
            (
                ModelDriver::A3388,
                A3388_STATE,
                Button::Left,
                Gesture::Long,
                0,
            ),
        ] {
            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed paired state");
            assert_eq!(
                state.paired_button_write(button, gesture, action),
                Err(ModelError::InvalidButtonWrite),
                "{model:?} {button:?} {gesture:?} action {action}"
            );
        }
    }

    #[test]
    fn button_reset_needs_the_model_registration() {
        for (model, fixture) in [
            (ModelDriver::A3330, A3330_STATE),
            (ModelDriver::A3388, A3388_STATE),
            (ModelDriver::A3876, A3876_STATE),
        ] {
            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed paired state");
            assert_eq!(state.button_reset(), Ok(()), "{model:?}");
        }

        // The D1101 legacy driver does not register the reset module, so the
        // `04 82` action has no evidence for this model.
        let d1101 = ModelDriver::D1101
            .decode_confirmed_state(body(D1101_STATE))
            .expect("confirmed D1101 state");
        assert_eq!(d1101.button_reset(), Err(ModelError::InvalidButtonReset));

        let headphones = ModelDriver::A3062
            .decode_confirmed_state(body(A3062_STATE))
            .expect("confirmed A3062 state");
        assert_eq!(
            headphones.button_reset(),
            Err(ModelError::InvalidButtonReset)
        );
        assert_eq!(
            headphones.paired_button_write(Button::Left, Gesture::Double, 0),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn unknown_light_and_balance_bytes_are_not_confirmed_values() {
        for (offset, value, setting) in [
            (67, 2, ColorfulLightsSetting::Enabled(true)),
            (68, 0, ColorfulLightsSetting::Brightness(4)),
            (69, 121, ColorfulLightsSetting::AutoLightsOffMinutes(45)),
            (
                70,
                4,
                ColorfulLightsSetting::Mode(ColorfulLightsMode::Breathing),
            ),
        ] {
            let raw = with_byte(A3876_STATE, offset, value);
            let state = ModelDriver::A3876
                .decode_confirmed_state(&raw)
                .expect("the rest of the state is readable");
            let lights = state
                .paired
                .and_then(|paired| paired.colorful_lights)
                .expect("lights block");
            match offset {
                67 => assert_eq!(lights.enabled, None, "offset {offset}"),
                68 => assert_eq!(lights.brightness, None, "offset {offset}"),
                69 => assert_eq!(lights.auto_lights_off_minutes, None, "offset {offset}"),
                _ => assert_eq!(lights.mode, None, "offset {offset}"),
            }
            assert_eq!(
                state.colorful_lights_write(setting),
                Err(ModelError::InvalidColorfulLightsWrite),
                "offset {offset} refuses the write before a frame"
            );
        }

        for (value, expected) in [
            (0, None),
            (93, None),
            (94, Some(-6)),
            (100, Some(0)),
            (106, Some(6)),
            (107, None),
            (255, None),
        ] {
            let raw = with_byte(A3876_STATE, 80, value);
            let state = ModelDriver::A3876
                .decode_confirmed_state(&raw)
                .expect("the rest of the state is readable");
            assert_eq!(
                state.paired.and_then(|paired| paired.volume_balance),
                expected,
                "balance byte {value}"
            );
            if expected.is_none() {
                assert_eq!(
                    state.volume_balance_write(0),
                    Err(ModelError::InvalidVolumeBalanceWrite)
                );
            }
        }
    }

    #[test]
    fn writes_the_a3876_colorful_lights_with_the_legacy_builders() {
        let state = ModelDriver::A3876
            .decode_confirmed_state(body(A3876_STATE))
            .expect("confirmed A3876 state");
        for (setting, command, body) in [
            (
                ColorfulLightsSetting::Enabled(false),
                [0x0E, 0x87],
                &[0][..],
            ),
            (ColorfulLightsSetting::Brightness(7), [0x0E, 0x82], &[7][..]),
            (
                ColorfulLightsSetting::AutoLightsOffMinutes(30),
                [0x0E, 0x84],
                &[30][..],
            ),
            (
                ColorfulLightsSetting::Mode(ColorfulLightsMode::Flash),
                [0x0E, 0x86],
                &[2][..],
            ),
            (
                ColorfulLightsSetting::Color(RgbColor {
                    red: 1,
                    green: 2,
                    blue: 3,
                }),
                [0x0E, 0x85],
                &[1, 2, 3][..],
            ),
        ] {
            assert_eq!(setting.command(), command);
            let write = state
                .colorful_lights_write(setting)
                .expect("the measured state admits the field");
            assert_eq!(write.body(), body);
            assert_eq!(write.expected(), setting);
        }

        for setting in [
            ColorfulLightsSetting::Brightness(0),
            ColorfulLightsSetting::Brightness(11),
            ColorfulLightsSetting::AutoLightsOffMinutes(0),
            ColorfulLightsSetting::AutoLightsOffMinutes(121),
        ] {
            assert_eq!(
                state.colorful_lights_write(setting),
                Err(ModelError::InvalidColorfulLightsWrite)
            );
        }

        for (model, fixture) in [
            (ModelDriver::A3330, A3330_STATE),
            (ModelDriver::A3388, A3388_STATE),
            (ModelDriver::D1101, D1101_STATE),
        ] {
            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed paired state");
            assert_eq!(
                state.colorful_lights_write(ColorfulLightsSetting::Enabled(true)),
                Err(ModelError::InvalidColorfulLightsWrite),
                "{model:?}"
            );
            assert_eq!(
                state.volume_balance_write(0),
                Err(ModelError::InvalidVolumeBalanceWrite),
                "{model:?}"
            );
        }
    }

    #[test]
    fn writes_the_a3876_volume_balance() {
        let state = ModelDriver::A3876
            .decode_confirmed_state(body(A3876_STATE))
            .expect("confirmed A3876 state");
        for (balance, byte) in [(-6, 94), (0, 100), (3, 103), (6, 106)] {
            let write = state
                .volume_balance_write(balance)
                .expect("the measured state admits the balance");
            assert_eq!(write.body(), [byte]);
            assert_eq!(write.expected(), balance);
        }
        for balance in [-7, 7] {
            assert_eq!(
                state.volume_balance_write(balance),
                Err(ModelError::InvalidVolumeBalanceWrite),
                "balance {balance} is outside the legacy range"
            );
        }
    }

    #[test]
    fn reads_the_c30i_call_button_table_and_its_gestures() {
        let state = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        let calls = state
            .paired
            .expect("paired readings")
            .call_buttons
            .expect("the A3330 registers a second call-button table");
        // The measured body 63-66 is 01 01 00 00: the connected pair reports
        // AnswerCall (id 1) for both double presses and DeclineCall (id 0) for
        // both long presses; the disconnected half of every entry is 0.
        for (button, gesture, connected, disconnected) in [
            (Button::Left, Gesture::Double, Some(1), Some(0)),
            (Button::Right, Gesture::Double, Some(1), Some(0)),
            (Button::Left, Gesture::Long, Some(0), Some(0)),
            (Button::Right, Gesture::Long, Some(0), Some(0)),
        ] {
            let status = calls
                .status(button, gesture)
                .expect("the registered call gesture");
            assert_eq!(status.action(true), connected, "{button:?} {gesture:?}");
            assert_eq!(status.action(false), disconnected, "{button:?} {gesture:?}");
        }
        // The table is the second legacy registration: four entries, state body
        // 63-66, buttons double and long of each side, actions DeclineCall and
        // AnswerCall.
        let entries =
            openscl4_models::call_button_entries(ModelDriver::A3330).expect("the A3330 call table");
        assert_eq!(entries.len(), 4);
        assert_eq!(
            entries
                .iter()
                .map(|entry| (
                    entry.button,
                    entry.gesture,
                    entry.state_offset,
                    entry.button_id
                ))
                .collect::<Vec<_>>(),
            vec![
                (Button::Left, Gesture::Double, 63, 0),
                (Button::Right, Gesture::Double, 64, 0),
                (Button::Left, Gesture::Long, 65, 1),
                (Button::Right, Gesture::Long, 66, 1),
            ]
        );
        for action in [0, 1] {
            assert!(ModelDriver::A3330.call_button_action_supported(
                Button::Left,
                Gesture::Double,
                action
            ));
        }
        assert!(!ModelDriver::A3330.call_button_action_supported(Button::Left, Gesture::Double, 2));
        assert!(!ModelDriver::A3330.call_button_supported(Button::Left, Gesture::Single));

        for (fixture, model) in [
            (A3388_STATE, ModelDriver::A3388),
            (A3876_STATE, ModelDriver::A3876),
            (D1101_STATE, ModelDriver::D1101),
        ] {
            assert_eq!(
                model
                    .decode_confirmed_state(body(fixture))
                    .expect("confirmed state")
                    .paired
                    .expect("paired readings")
                    .call_buttons,
                None,
                "{model:?} registers no second table"
            );
            assert_eq!(openscl4_models::call_button_entries(model), None);
        }
    }

    #[test]
    fn writes_call_button_actions_with_their_own_command_table() {
        let state = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(
            openscl4_models::CALL_BUTTON_CONFIGURATION_COMMAND,
            [0x04, 0x87]
        );

        // Left double press is `01` in the measured body: the connected half
        // carries AnswerCall. Writing DeclineCall keeps the other half.
        let write = state
            .call_button_write(Button::Left, Gesture::Double, Some(0))
            .expect("the table offers DeclineCall");
        assert_eq!(write.body(), [0, 0, 0x00]);
        let confirmed = ModelDriver::A3330
            .decode_confirmed_state(&with_byte(A3330_STATE, 63, 0x00))
            .expect("confirmed call-button state");
        assert!(confirmed.paired_button_write_matches(write.expected()));

        // A disable writes the known `0xF` marker into the selected half.
        let write = state
            .call_button_write(Button::Left, Gesture::Double, None)
            .expect("the legacy table disables an individual entry");
        assert_eq!(write.body(), [0, 0, 0x0F]);
        let confirmed = ModelDriver::A3330
            .decode_confirmed_state(&with_byte(A3330_STATE, 63, 0x0F))
            .expect("confirmed disabled call button");
        assert!(confirmed.paired_button_write_matches(write.expected()));

        // Right long press is `00`: writing AnswerCall sets the low nibble.
        let write = state
            .call_button_write(Button::Right, Gesture::Long, Some(1))
            .expect("the table offers AnswerCall");
        assert_eq!(write.body(), [1, 1, 0x01]);

        // An entry or action outside the legacy table is a typed refusal.
        for (button, gesture, action) in [
            (Button::Left, Gesture::Single, Some(0)),
            (Button::Left, Gesture::Double, Some(2)),
            (Button::Right, Gesture::Long, Some(3)),
        ] {
            assert_eq!(
                state.call_button_write(button, gesture, action),
                Err(ModelError::InvalidButtonWrite),
                "{button:?} {gesture:?} {action:?}"
            );
        }
        let a3388 = ModelDriver::A3388
            .decode_confirmed_state(body(A3388_STATE))
            .expect("confirmed A3388 state");
        assert_eq!(
            a3388.call_button_write(Button::Left, Gesture::Double, Some(0)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn writes_the_touch_tone_prompt_and_voice_flags_from_the_paired_layout() {
        let a3330 = ModelDriver::A3330
            .decode_confirmed_state(body(A3330_STATE))
            .expect("confirmed A3330 state");
        assert_eq!(a3330.touch_tone_enabled(), Some(true));
        assert_eq!(a3330.low_battery_prompt_enabled(), Some(true));
        assert_eq!(a3330.voice_prompt_enabled(), None);
        assert_eq!(a3330.touch_tone_write(false), Ok([0]));
        assert_eq!(a3330.low_battery_prompt_write(false), Ok([0]));
        assert_eq!(
            a3330.voice_prompt_write(true),
            Err(ModelError::InvalidVoicePromptWrite)
        );

        let a3388 = ModelDriver::A3388
            .decode_confirmed_state(body(A3388_STATE))
            .expect("confirmed A3388 state");
        assert_eq!(a3388.touch_tone_enabled(), Some(true));
        assert_eq!(a3388.low_battery_prompt_enabled(), Some(true));
        assert_eq!(a3388.touch_tone_write(true), Ok([1]));
        assert_eq!(a3388.low_battery_prompt_write(true), Ok([1]));

        let a3876 = ModelDriver::A3876
            .decode_confirmed_state(body(A3876_STATE))
            .expect("confirmed A3876 state");
        assert_eq!(a3876.touch_tone_enabled(), None);
        assert_eq!(a3876.low_battery_prompt_enabled(), None);
        assert_eq!(a3876.voice_prompt_enabled(), Some(true));
        assert_eq!(
            a3876.voice_prompt_write(false),
            Ok(([0x01, 0x90], vec![0])),
            "the V20i writes the bulk-state flag on the legacy 01 90 command"
        );
        assert_eq!(a3876.voice_prompt_write(true), Ok(([0x01, 0x90], vec![1])));

        let d1101 = ModelDriver::D1101
            .decode_confirmed_state(body(D1101_STATE))
            .expect("confirmed D1101 state");
        assert_eq!(d1101.touch_tone_enabled(), None);
        assert_eq!(d1101.low_battery_prompt_enabled(), Some(true));
        assert_eq!(d1101.low_battery_prompt_write(false), Ok([0]));
        for (fixture, model, offset) in [
            (A3330_STATE, ModelDriver::A3330, 46),
            (A3388_STATE, ModelDriver::A3388, 46),
            (D1101_STATE, ModelDriver::D1101, 52),
        ] {
            let unknown = with_byte(fixture, offset, 0xFE);
            let state = model
                .decode_confirmed_state(&unknown)
                .expect("the rest of the state is readable");
            assert_eq!(
                state.low_battery_prompt_enabled(),
                None,
                "{model:?} unknown prompt byte"
            );
            assert_eq!(
                state.low_battery_prompt_write(true),
                Err(ModelError::InvalidLowBatteryPromptWrite),
                "{model:?}"
            );
        }
        let unknown_touch = with_byte(A3330_STATE, 45, 0xFE);
        let state = ModelDriver::A3330
            .decode_confirmed_state(&unknown_touch)
            .expect("the rest of the state is readable");
        assert_eq!(state.touch_tone_enabled(), None);
        assert_eq!(
            state.touch_tone_write(true),
            Err(ModelError::InvalidTouchToneWrite)
        );
        let unknown_voice = with_byte(A3876_STATE, 75, 0xFE);
        let state = ModelDriver::A3876
            .decode_confirmed_state(&unknown_voice)
            .expect("the rest of the state is readable");
        assert_eq!(state.voice_prompt_enabled(), None);
        assert_eq!(
            state.voice_prompt_write(false),
            Err(ModelError::InvalidVoicePromptWrite)
        );
    }

    #[test]
    fn each_paired_model_writes_its_own_dual_connections_flag() {
        for (fixture, model, offset) in [
            (A3330_STATE, ModelDriver::A3330, 47),
            (A3388_STATE, ModelDriver::A3388, 47),
            (A3876_STATE, ModelDriver::A3876, 81),
            (D1101_STATE, ModelDriver::D1101, 53),
        ] {
            let state = model
                .decode_confirmed_state(body(fixture))
                .expect("confirmed state");
            assert_eq!(state.dual_connections_write(true), Ok([1]), "{model:?}");
            assert_eq!(state.dual_connections_write(false), Ok([0]), "{model:?}");
            let unknown = with_byte(fixture, offset, 0xFE);
            let state = model
                .decode_confirmed_state(&unknown)
                .expect("the rest of the state is readable");
            assert_eq!(
                state.dual_connections_enabled(),
                None,
                "{model:?} unknown multipoint byte"
            );
            assert_eq!(
                state.dual_connections_write(true),
                Err(ModelError::InvalidDualConnectionsWrite),
                "{model:?}"
            );
        }
    }
}
