#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        AmbientSoundModeCycle, AmbientSoundModeCycleState, AutoPowerOff, AutoPowerOffSetting,
        DualButton, EqualizerSetting, HostDevice, ModelDriver, ModelError, SoundMode, TwsStatus,
        registry,
    };

    fn body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x01, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    fn state(model: ModelDriver) -> openscl4_models::DeviceState {
        model
            .decode_confirmed_state(body(fixture(model)))
            .expect("confirmed state")
    }

    fn fixture(model: ModelDriver) -> &'static [u8] {
        match model {
            ModelDriver::A3936 => include_bytes!("../../../data/a3936-pilot-state.bin"),
            ModelDriver::A3952 => include_bytes!("../../../data/a3952-pilot-state.bin"),
            ModelDriver::A3968 => include_bytes!("../../../data/a3968-pilot-state.bin"),
            _ => unreachable!("dual-battery model"),
        }
    }

    fn signature_curve() -> EqualizerSetting {
        EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
        }
    }

    /// A distinctive writable curve with a non-zero preset id.
    const SMALL_SPEAKERS: EqualizerSetting = EqualizerSetting {
        preset_id: 0x0012,
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    };

    const ALL_MODES: AmbientSoundModeCycle = AmbientSoundModeCycle {
        noise_canceling: true,
        transparency: true,
        normal: true,
    };

    #[test]
    fn identifies_every_registered_dual_battery_code_from_its_state() {
        for model in [ModelDriver::A3936, ModelDriver::A3952, ModelDriver::A3968] {
            assert_eq!(registry::identify_state(body(fixture(model))), Ok(model));
            assert_eq!(registry::by_code(model.code()), Some(model));
        }
    }

    #[test]
    fn state_only_discovery_rejects_an_unregistered_serial() {
        for model in [ModelDriver::A3936, ModelDriver::A3952, ModelDriver::A3968] {
            let mut unknown = body(fixture(model)).to_vec();
            unknown[16..32].copy_from_slice(b"9999UNKNOWN00000");
            assert_eq!(
                registry::identify_state(&unknown),
                Err(ModelError::UnknownModel)
            );
        }
    }

    #[test]
    fn reads_the_a3936_space_a40_state() {
        let state = state(ModelDriver::A3936);
        assert_eq!(state.model, ModelDriver::A3936);
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(60));
        assert_eq!(state.battery.case, Some(80));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("04.19".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|version| version.to_string()),
            Some("04.19".to_owned())
        );
        assert_eq!(state.equalizer, Some(signature_curve()));
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        assert_eq!(
            state.tws_status,
            Some(TwsStatus {
                host: HostDevice::Right,
                connected: Some(true),
            })
        );
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(ALL_MODES))
        );
        assert_eq!(state.firmware_device, None);
    }

    #[test]
    fn reads_the_a3952_liberty_3_pro_state() {
        let state = state(ModelDriver::A3952);
        assert_eq!(state.model, ModelDriver::A3952);
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(state.battery.left, Some(80));
        assert_eq!(state.battery.right, Some(80));
        assert_eq!(state.battery.case, Some(80));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("04.96".to_owned())
        );
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [-60; 10],
            })
        );
        assert_eq!(state.gaming_mode, None);
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: false,
            }))
        );
    }

    #[test]
    fn reads_the_a3968_sport_x20_state() {
        let state = state(ModelDriver::A3968);
        assert_eq!(state.model, ModelDriver::A3968);
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(40));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("01.65".to_owned())
        );
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(state.gaming_mode, None);
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        assert_eq!(
            state.tws_status,
            Some(TwsStatus {
                host: HostDevice::Left,
                connected: Some(true),
            })
        );
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Tws {
                enabled: ALL_MODES,
                disconnected: AmbientSoundModeCycle {
                    noise_canceling: true,
                    transparency: true,
                    normal: false,
                },
            })
        );
    }

    #[test]
    fn rejects_a_state_whose_serial_names_another_model() {
        assert!(
            ModelDriver::A3952
                .decode_confirmed_state(body(fixture(ModelDriver::A3936)))
                .is_none()
        );
        assert!(
            ModelDriver::A3936
                .decode_confirmed_state(body(fixture(ModelDriver::A3968)))
                .is_none()
        );
    }

    #[test]
    fn admits_only_the_recorded_state_lengths() {
        for (model, accepted, rejected) in [
            (ModelDriver::A3936, vec![143], vec![142, 144]),
            (ModelDriver::A3952, vec![140, 153], vec![139, 141, 154]),
            (ModelDriver::A3968, vec![130, 143], vec![129, 131, 144]),
        ] {
            let full = body(fixture(model));
            for length in accepted {
                let mut candidate = full.to_vec();
                candidate.resize(length, 0);
                assert!(
                    model.decode_confirmed_state(&candidate).is_some(),
                    "{model:?} rejected its {length}-byte layout"
                );
            }
            for length in rejected {
                let mut candidate = full.to_vec();
                candidate.resize(length, 0);
                assert!(
                    model.decode_confirmed_state(&candidate).is_none(),
                    "{model:?} accepted a {length}-byte body"
                );
            }
        }
        assert_eq!(
            ModelDriver::A3936.decode_state(&[0; 142]),
            Err(ModelError::IncompleteState)
        );
    }

    #[test]
    fn the_family_capabilities_follow_the_writes_the_session_confirms() {
        for model in [ModelDriver::A3936, ModelDriver::A3952, ModelDriver::A3968] {
            let capabilities = model.capabilities();
            assert!(capabilities.ambient_sound_mode_write, "{model:?}");
            assert!(capabilities.auto_power_off_write, "{model:?}");
            assert!(capabilities.button_configuration_write, "{model:?}");
            assert!(capabilities.ambient_sound_mode_cycle_write, "{model:?}");
            assert!(capabilities.equalizer_write, "{model:?}");
            assert!(!capabilities.positioned_sound_mode_write, "{model:?}");
        }
        assert!(ModelDriver::A3936.capabilities().gaming_mode_write);
        assert!(!ModelDriver::A3952.capabilities().gaming_mode_write);
        assert!(!ModelDriver::A3968.capabilities().gaming_mode_write);
        for model in [ModelDriver::A3028] {
            let capabilities = model.capabilities();
            assert!(!capabilities.button_configuration_write, "{model:?}");
            assert!(!capabilities.ambient_sound_mode_cycle_write, "{model:?}");
        }
        // The A3949 registers the per-button, reset and touch-tone settings.
        let a3949 = ModelDriver::A3949.capabilities();
        assert!(a3949.button_configuration_write);
        assert!(a3949.button_reset);
        assert!(a3949.touch_tone_write);
        assert!(!a3949.ambient_sound_mode_cycle_write);
        // The A3062 reports the single ambient-cycle byte, but its button
        // settings are the double-press configuration, not per-button state.
        let a3062 = ModelDriver::A3062.capabilities();
        assert!(!a3062.button_configuration_write);
        assert!(a3062.ambient_sound_mode_cycle_write);
    }

    #[test]
    fn reads_the_tws_aware_button_block_of_each_model() {
        let a3936 = state(ModelDriver::A3936);
        assert_eq!(
            a3936.dual_button_action(DualButton::LeftDoublePress),
            Some(3)
        );
        assert_eq!(
            a3936.dual_button_action(DualButton::RightLongPress),
            Some(9)
        );
        assert_eq!(a3936.dual_button_action(DualButton::LeftSinglePress), None);

        let a3952 = state(ModelDriver::A3952);
        assert_eq!(
            a3952.dual_button_action(DualButton::LeftDoublePress),
            Some(3)
        );
        assert_eq!(
            a3952.dual_button_action(DualButton::RightLongPress),
            Some(4)
        );
        assert_eq!(a3952.dual_button_action(DualButton::LeftSinglePress), None);

        let a3968 = state(ModelDriver::A3968);
        assert_eq!(
            a3968.dual_button_action(DualButton::LeftSinglePress),
            Some(1)
        );
        assert_eq!(
            a3968.dual_button_action(DualButton::RightSinglePress),
            Some(6)
        );
        assert_eq!(
            a3968.dual_button_action(DualButton::LeftDoublePress),
            Some(0)
        );
        assert_eq!(
            a3968.dual_button_action(DualButton::RightDoublePress),
            Some(3)
        );
        assert_eq!(
            a3968.dual_button_action(DualButton::RightLongPress),
            Some(4)
        );
    }

    #[test]
    fn writes_a_button_action_with_the_preserved_tws_half() {
        let a3936 = state(ModelDriver::A3936);
        let write = a3936
            .dual_button_write(DualButton::LeftDoublePress, Some(6))
            .expect("writable button");
        assert_eq!(write.body, [0x00, 0x00, 0x66]);
        assert_eq!(
            a3936.dual_button_write_matches(DualButton::LeftDoublePress, write.expected),
            Some(false)
        );
        let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
        candidate[109] = 0x66;
        let refreshed = ModelDriver::A3936
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert_eq!(
            refreshed.dual_button_write_matches(DualButton::LeftDoublePress, write.expected),
            Some(true)
        );
        assert_eq!(
            refreshed.dual_button_action(DualButton::LeftDoublePress),
            Some(6)
        );

        let a3968 = state(ModelDriver::A3968);
        let write = a3968
            .dual_button_write(DualButton::LeftSinglePress, None)
            .expect("the action-only model can disable a button");
        assert_eq!(write.body, [0x00, 0x02, 0x6f]);
        let mut candidate = body(fixture(ModelDriver::A3968)).to_vec();
        candidate[110] = 0x6f;
        let refreshed = ModelDriver::A3968
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert_eq!(
            refreshed.dual_button_write_matches(DualButton::LeftSinglePress, write.expected),
            Some(true)
        );
        assert_eq!(
            refreshed.dual_button_action(DualButton::LeftSinglePress),
            None
        );
        assert_eq!(
            refreshed.dual_button_action(DualButton::RightSinglePress),
            Some(6)
        );
    }

    #[test]
    fn disables_a_button_with_the_enabled_flag_frame() {
        let a3936 = state(ModelDriver::A3936);
        // The recorded left double press is enabled in both TWS halves; the legacy
        // disable keeps the action byte and clears only the connected half of the
        // enabled byte.
        let write = a3936
            .dual_button_write(DualButton::LeftDoublePress, None)
            .expect("the enabled-flag model can disable a button");
        assert_eq!(write.command, [0x04, 0x83]);
        assert_eq!(write.body, [0x00, 0x00, 0x10]);
        assert!(write.follow_up.is_none());

        let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
        candidate[108] = 0x10;
        let refreshed = ModelDriver::A3936
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert_eq!(
            refreshed.dual_button_write_matches(DualButton::LeftDoublePress, write.expected),
            Some(true)
        );
        assert_eq!(
            refreshed.dual_button_action(DualButton::LeftDoublePress),
            None
        );
        assert_eq!(
            refreshed.dual_button_action(DualButton::RightDoublePress),
            Some(6)
        );

        let a3952 = state(ModelDriver::A3952);
        let write = a3952
            .dual_button_write(DualButton::LeftDoublePress, None)
            .expect("the enabled-flag model can disable a button");
        assert_eq!(write.command, [0x04, 0x83]);
        assert_eq!(write.body, [0x00, 0x00, 0x10]);
    }

    #[test]
    fn enables_a_disabled_button_and_sets_its_action_with_two_frames() {
        let a3936 = state(ModelDriver::A3936);
        // The recorded left single press is disabled in both TWS halves. Enabling it
        // and applying action 6 needs the action frame followed by the enabled-flag
        // frame, in the legacy order.
        let write = a3936
            .dual_button_write(DualButton::LeftSinglePress, Some(6))
            .expect("the two-frame enable is expressible");
        assert_eq!(write.command, [0x04, 0x81]);
        assert_eq!(write.body, [0x00, 0x02, 0x16]);
        let follow_up = write.follow_up.expect("the enabled-flag frame follows");
        assert_eq!(follow_up.command, [0x04, 0x83]);
        assert_eq!(follow_up.body, [0x00, 0x02, 0x01]);

        let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
        candidate[104] = 0x01;
        candidate[105] = 0x16;
        let refreshed = ModelDriver::A3936
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert_eq!(
            refreshed.dual_button_write_matches(DualButton::LeftSinglePress, write.expected),
            Some(true)
        );
        assert_eq!(
            refreshed.dual_button_action(DualButton::LeftSinglePress),
            Some(6)
        );
        assert_eq!(
            refreshed.dual_button_action(DualButton::RightSinglePress),
            None
        );

        let a3952 = state(ModelDriver::A3952);
        let write = a3952
            .dual_button_write(DualButton::LeftSinglePress, Some(6))
            .expect("the two-frame enable is expressible");
        assert_eq!(write.command, [0x04, 0x81]);
        assert_eq!(write.body, [0x00, 0x02, 0x66]);
        let follow_up = write.follow_up.expect("the enabled-flag frame follows");
        assert_eq!(follow_up.command, [0x04, 0x83]);
        assert_eq!(follow_up.body, [0x00, 0x02, 0x01]);
    }

    #[test]
    fn refuses_button_actions_the_legacy_registration_does_not_offer() {
        let a3936 = state(ModelDriver::A3936);
        // The legacy registration offers no action 7 on a double press.
        assert_eq!(
            a3936.dual_button_write(DualButton::LeftDoublePress, Some(7)),
            Err(ModelError::InvalidButtonWrite)
        );

        let a3968 = state(ModelDriver::A3968);
        // A3968 offers only the minimal action set on its single presses.
        assert_eq!(
            a3968.dual_button_write(DualButton::LeftSinglePress, Some(7)),
            Err(ModelError::InvalidButtonWrite)
        );
        assert_eq!(
            a3968.dual_button_write(DualButton::LeftDoublePress, Some(9)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn writes_the_ambient_sound_mode_cycle_and_preserves_the_other_variant() {
        let a3936 = state(ModelDriver::A3936);
        let cycle = AmbientSoundModeCycle {
            noise_canceling: false,
            transparency: true,
            normal: true,
        };
        let write = a3936
            .ambient_sound_mode_cycle_write(cycle)
            .expect("writable cycle");
        assert_eq!(write.body, [0x06]);
        assert_eq!(write.expected, AmbientSoundModeCycleState::Shared(cycle));
        let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
        candidate[116] = 0x06;
        let refreshed = ModelDriver::A3936
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert!(refreshed.ambient_sound_mode_cycle_matches(write.expected));

        let a3968 = state(ModelDriver::A3968);
        let enabled = AmbientSoundModeCycle {
            noise_canceling: true,
            transparency: false,
            normal: true,
        };
        let write = a3968
            .ambient_sound_mode_cycle_write(enabled)
            .expect("writable TWS cycle");
        // The disconnected cycle keeps its reported `0b011` nibble.
        assert_eq!(write.body, [0x35]);
        assert_eq!(
            write.expected,
            AmbientSoundModeCycleState::Tws {
                enabled,
                disconnected: AmbientSoundModeCycle {
                    noise_canceling: true,
                    transparency: true,
                    normal: false,
                },
            }
        );
        let mut candidate = body(fixture(ModelDriver::A3968)).to_vec();
        candidate[116] = 0x35;
        let refreshed = ModelDriver::A3968
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert!(refreshed.ambient_sound_mode_cycle_matches(write.expected));
    }

    #[test]
    fn the_tws_dependent_writes_need_a_recognized_tws_status() {
        // A state with an unrecognized TWS byte stays readable, but the
        // TWS-dependent writes are refused instead of guessing a half.
        let mut candidate = body(fixture(ModelDriver::A3968)).to_vec();
        candidate[1] = 0x02;
        let a3968 = ModelDriver::A3968
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert_eq!(a3968.tws_status, None);
        assert_eq!(
            a3968.ambient_sound_mode_cycle_write(ALL_MODES),
            Err(ModelError::InvalidAmbientSoundModeCycleWrite)
        );
        assert_eq!(
            a3968.dual_button_write(DualButton::LeftSinglePress, Some(6)),
            Err(ModelError::ButtonUnavailable)
        );

        // The shared cycle does not depend on the TWS status.
        let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
        candidate[0] = 0x02;
        let a3936 = ModelDriver::A3936
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert_eq!(a3936.tws_status, None);
        a3936
            .ambient_sound_mode_cycle_write(ALL_MODES)
            .expect("the shared cycle does not depend on the TWS status");
        assert_eq!(
            a3936.dual_button_write(DualButton::LeftDoublePress, Some(6)),
            Err(ModelError::ButtonUnavailable)
        );
        assert_eq!(
            a3936.dual_button_write(DualButton::LeftDoublePress, None),
            Err(ModelError::ButtonUnavailable)
        );
        assert_eq!(
            a3936.dual_button_write(DualButton::LeftSinglePress, Some(6)),
            Err(ModelError::ButtonUnavailable)
        );
    }

    #[test]
    fn writes_the_space_a40_sound_mode_block() {
        let state = state(ModelDriver::A3936);
        assert_eq!(
            state.dual_sound_mode_write(SoundMode::NoiseCanceling),
            Ok(vec![0x00, 0x30, 0x00, 0x01, 0x00, 0x00])
        );
        assert_eq!(
            state.dual_sound_mode_write(SoundMode::Transparency),
            Ok(vec![0x01, 0x30, 0x00, 0x01, 0x00, 0x00])
        );
        assert_eq!(
            state.dual_sound_mode_write(SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );
    }

    #[test]
    fn writes_the_liberty_3_pro_sound_mode_block() {
        let state = state(ModelDriver::A3952);
        assert_eq!(
            state.dual_sound_mode_write(SoundMode::NoiseCanceling),
            Ok(vec![0x00, 0x30, 0x00, 0x00, 0x01, 0x01])
        );
    }

    #[test]
    fn writes_the_sport_x20_sound_mode_block_with_its_fixed_tail() {
        let state = state(ModelDriver::A3968);
        assert_eq!(
            state.dual_sound_mode_write(SoundMode::Transparency),
            Ok(vec![0x01, 0x32, 0x01, 0x00, 0x00, 0xff])
        );
    }

    #[test]
    fn the_duplicate_state_keeps_the_previous_mode_controls() {
        let state = state(ModelDriver::A3952);
        let write = state
            .dual_sound_mode_write(SoundMode::Transparency)
            .expect("valid write");
        assert_eq!(write[1..], [0x30, 0x00, 0x00, 0x01, 0x01]);
    }

    #[test]
    fn writes_auto_power_off_with_the_reported_duration_index() {
        let state = state(ModelDriver::A3936);
        let write = state
            .auto_power_off_write(AutoPowerOffSetting::Enabled(3))
            .expect("valid write");
        assert_eq!(write.body(), [1, 3]);
        assert_eq!(
            write.expected(),
            AutoPowerOff {
                enabled: true,
                duration: 3,
            }
        );
        let disable = state
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("valid write");
        assert_eq!(disable.body(), [0, 0]);
        assert_eq!(
            disable.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 0,
            }
        );
        assert_eq!(
            state.auto_power_off_write(AutoPowerOffSetting::Enabled(4)),
            Err(ModelError::InvalidAutoPowerOffWrite)
        );
    }

    #[test]
    fn writes_the_space_a40_gaming_mode_flag() {
        let a3936 = state(ModelDriver::A3936);
        assert_eq!(a3936.gaming_mode_write(true), Ok([1]));
        assert_eq!(a3936.gaming_mode_write(false), Ok([0]));
        for model in [ModelDriver::A3952, ModelDriver::A3968] {
            assert_eq!(
                state(model).gaming_mode_write(true),
                Err(ModelError::InvalidGamingModeWrite)
            );
        }
    }

    #[test]
    fn reads_both_equalizer_channels_of_the_family_state() {
        let a3936 = state(ModelDriver::A3936);
        assert_eq!(a3936.equalizer, Some(signature_curve()));
        assert_eq!(a3936.equalizer_right, Some(signature_curve()));

        let a3952 = state(ModelDriver::A3952);
        assert_eq!(
            a3952.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [-60; 10],
            })
        );
        // The recorded A3952 state leaves the second channel absent.
        assert_eq!(a3952.equalizer_right, None);

        let a3968 = state(ModelDriver::A3968);
        assert_eq!(
            a3968.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(a3968.equalizer_right, None);
    }

    // Golden `03 87` bodies built by the legacy `SetEqualizerAndCustomHearId`
    // encoder from the recorded states and the SMALL_SPEAKERS curve. The hear-id
    // block is copied from the state, the requested curve is repeated for both
    // channels, and the trailing block carries the legacy DRC curve.
    const A3936_EQUALIZER_WRITE: [u8; 92] = [
        0x12, 0x00, 0x00, 0x00, 0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xa0,
        0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0x00, 0xff, 0x00, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7b, 0x7a, 0x78,
        0x79, 0x76, 0x76, 0x75, 0x74, 0x78, 0x00, 0x7b, 0x7a, 0x78, 0x79, 0x76, 0x76, 0x75, 0x74,
        0x78, 0x00,
    ];
    const A3952_EQUALIZER_WRITE: [u8; 92] = [
        0x12, 0x00, 0x00, 0x00, 0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xa0,
        0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0x00, 0x02, 0x00, 0x78, 0x96, 0xb4,
        0xb4, 0x78, 0x78, 0x78, 0xb4, 0x00, 0x00, 0x78, 0xb4, 0xb4, 0xb4, 0x78, 0x96, 0xb4, 0xb4,
        0x00, 0x00, 0x65, 0x56, 0x8a, 0xf4, 0x00, 0x78, 0x96, 0xb4, 0xb4, 0x78, 0x78, 0x78, 0xb4,
        0x00, 0x00, 0x78, 0xb4, 0xb4, 0xb4, 0x78, 0x96, 0xb4, 0xb4, 0x00, 0x00, 0x7b, 0x7a, 0x78,
        0x79, 0x76, 0x76, 0x75, 0x74, 0x78, 0x00, 0x7b, 0x7a, 0x78, 0x79, 0x76, 0x76, 0x75, 0x74,
        0x78, 0x00,
    ];
    const A3968_EQUALIZER_WRITE: [u8; 92] = [
        0x12, 0x00, 0x00, 0x00, 0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xa0,
        0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0x00, 0x00, 0x00, 0x87, 0x72, 0x8c,
        0x8e, 0x96, 0x91, 0xa6, 0x86, 0x3c, 0x3c, 0x87, 0x72, 0x8c, 0x8e, 0x96, 0x91, 0xa6, 0x86,
        0x3c, 0x3c, 0xff, 0xff, 0xff, 0xff, 0x01, 0x97, 0x97, 0x8c, 0x8f, 0x97, 0x91, 0xa5, 0x86,
        0x3c, 0x00, 0x97, 0x97, 0x8c, 0x8f, 0x97, 0x91, 0xa5, 0x86, 0x3c, 0x00, 0x7b, 0x7a, 0x78,
        0x79, 0x76, 0x76, 0x75, 0x74, 0x78, 0x00, 0x7b, 0x7a, 0x78, 0x79, 0x76, 0x76, 0x75, 0x74,
        0x78, 0x00,
    ];

    #[test]
    fn writes_the_family_equalizer_body_from_the_fresh_state() {
        for (model, golden) in [
            (ModelDriver::A3936, A3936_EQUALIZER_WRITE),
            (ModelDriver::A3952, A3952_EQUALIZER_WRITE),
            (ModelDriver::A3968, A3968_EQUALIZER_WRITE),
        ] {
            assert_eq!(
                model.equalizer_write_body(SMALL_SPEAKERS, body(fixture(model))),
                Ok(golden.to_vec()),
                "{model:?}"
            );
        }
    }

    #[test]
    fn refuses_a_family_equalizer_write_the_legacy_command_cannot_carry() {
        // A3952 uses `03 87` only while the state reports hear-id support; a state
        // without it selects the untransferred `03 86` variant.
        let mut candidate = body(fixture(ModelDriver::A3952)).to_vec();
        candidate[54] = u8::MAX;
        assert_eq!(
            ModelDriver::A3952.equalizer_write_body(SMALL_SPEAKERS, &candidate),
            Err(ModelError::InvalidEqualizerWrite)
        );
        // A3936 forces the hear-id form even though its recorded state reports no
        // age range.
        ModelDriver::A3936
            .equalizer_write_body(SMALL_SPEAKERS, body(fixture(ModelDriver::A3936)))
            .expect("A3936 forces the hear-id form");

        // The legacy setting handler only writes the equalizer while both earbuds
        // are connected, and an unrecognized TWS byte is not a confirmed state.
        for connected in [0, 2] {
            let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
            candidate[1] = connected;
            assert_eq!(
                ModelDriver::A3936.equalizer_write_body(SMALL_SPEAKERS, &candidate),
                Err(ModelError::InvalidEqualizerWrite),
                "connected byte {connected}"
            );
        }
    }

    #[test]
    fn refuses_a_family_equalizer_write_from_a_truncated_state() {
        let short = &body(fixture(ModelDriver::A3936))[..54];
        assert_eq!(
            ModelDriver::A3936.equalizer_write_body(SMALL_SPEAKERS, short),
            Err(ModelError::IncompleteState)
        );
        let invalid = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, i16::MAX],
        };
        assert_eq!(
            ModelDriver::A3936.equalizer_write_body(invalid, body(fixture(ModelDriver::A3936))),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    #[test]
    fn an_absent_equalizer_block_reports_no_curve() {
        let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
        candidate[34] = u8::MAX;
        let state = ModelDriver::A3936
            .decode_state(&candidate)
            .expect("state with an absent curve");
        assert_eq!(state.equalizer, None);
        // The same absent marker is not a confirmed curve for the other layouts.
        let mut candidate = body(fixture(ModelDriver::A3968)).to_vec();
        candidate[40] = u8::MAX;
        assert_eq!(
            ModelDriver::A3968
                .decode_state(&candidate)
                .expect("state with an absent curve")
                .equalizer,
            None
        );
    }

    #[test]
    fn an_unrecognized_extra_field_is_not_a_confirmed_value() {
        let mut candidate = body(fixture(ModelDriver::A3952)).to_vec();
        candidate[139] = 4;
        let state = ModelDriver::A3952
            .decode_state(&candidate)
            .expect("state with an unrecognized duration");
        assert_eq!(state.auto_power_off, None);

        let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
        candidate[128] = 2;
        let state = ModelDriver::A3936
            .decode_state(&candidate)
            .expect("state with an unrecognized flag");
        assert_eq!(state.auto_power_off, None);
    }
}
