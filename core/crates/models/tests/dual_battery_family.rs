#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        AmbientSoundModeCycle, AmbientSoundModeCycleState, AutoPowerOff, AutoPowerOffSetting,
        DualButton, EQUALIZER_COMMAND, EQUALIZER_WITHOUT_HEAR_ID_COMMAND, EqualizerSetting,
        HostDevice, ModelDriver, ModelError, SoundMode, TwsStatus, registry,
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
        let a3028 = ModelDriver::A3028.capabilities();
        assert!(!a3028.button_configuration_write);
        assert!(!a3028.ambient_sound_mode_cycle_write);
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

    // Golden no-hear-id `03 86` body built independently from the legacy
    // `SetEqualizerAndCustomHearId::body` no-hear-id branch: the requested curve
    // for both channels, the absent marker in every hear-id field, a zero
    // timestamp, the state's hear-id type and the same DRC block as `03 87`.
    const A3952_EQUALIZER_WITHOUT_HEAR_ID: [u8; 90] = [
        0x12, 0x00, 0xa0, 0x96, 0x82, 0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xa0, 0x96, 0x82,
        0x78, 0x64, 0x5a, 0x50, 0x50, 0x78, 0x00, 0xff, 0xff, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
        0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7b, 0x7a, 0x78, 0x79, 0x76,
        0x76, 0x75, 0x74, 0x78, 0x00, 0x7b, 0x7a, 0x78, 0x79, 0x76, 0x76, 0x75, 0x74, 0x78, 0x00,
    ];

    #[test]
    fn selects_the_a3952_equalizer_command_from_the_state_age_range() {
        // A3952 uses `03 87` while the state reports hear-id support and the
        // legacy `03 86` format when the age-range byte is the absent marker.
        let supported = ModelDriver::A3952
            .equalizer_write(SMALL_SPEAKERS, body(fixture(ModelDriver::A3952)))
            .expect("age range 2 selects the hear-id format");
        assert_eq!(supported.command(), EQUALIZER_COMMAND);
        assert_eq!(supported.body(), A3952_EQUALIZER_WRITE.as_slice());

        let mut without = body(fixture(ModelDriver::A3952)).to_vec();
        without[54] = u8::MAX;
        let write = ModelDriver::A3952
            .equalizer_write(SMALL_SPEAKERS, &without)
            .expect("absent age range selects the 03 86 format");
        assert_eq!(write.command(), EQUALIZER_WITHOUT_HEAR_ID_COMMAND);
        assert_eq!(write.body(), A3952_EQUALIZER_WITHOUT_HEAR_ID.as_slice());

        // A3936 forces the hear-id form even though its recorded state reports no
        // age range.
        let forced = ModelDriver::A3936
            .equalizer_write(SMALL_SPEAKERS, body(fixture(ModelDriver::A3936)))
            .expect("A3936 forces the hear-id form");
        assert_eq!(forced.command(), EQUALIZER_COMMAND);
        assert_eq!(forced.body(), A3936_EQUALIZER_WRITE.as_slice());
        let mut absent = body(fixture(ModelDriver::A3936)).to_vec();
        absent[54] = u8::MAX;
        assert_eq!(
            ModelDriver::A3936
                .equalizer_write(SMALL_SPEAKERS, &absent)
                .expect("the force flag overrides the absent age range")
                .command(),
            EQUALIZER_COMMAND
        );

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
    #[test]
    fn reads_the_shared_flag_bytes_of_each_dual_battery_model() {
        use openscl4_models::{ExtendedSoundModeSetting, NoiseCancelingMode, TransparencyMode};

        let a3936 = state(ModelDriver::A3936);
        assert_eq!(a3936.tws_connected, Some(true));
        assert_eq!(a3936.touch_tone, Some(false));
        assert_eq!(a3936.settings.ldac, Some(false));
        assert_eq!(a3936.dual_connections, Some(true));
        assert_eq!(a3936.wearing_detection, None);
        assert_eq!(a3936.settings.wearing_tone, None);
        assert_eq!(a3936.settings.surround_sound, None);

        let a3952 = state(ModelDriver::A3952);
        assert_eq!(a3952.tws_connected, Some(true));
        assert_eq!(a3952.touch_tone, Some(true));
        assert_eq!(a3952.wearing_detection, Some(true));
        assert_eq!(a3952.settings.ldac, Some(false));
        assert_eq!(a3952.settings.wearing_tone, Some(false));
        // The legacy A3952 registration has no dual-connections module.
        assert_eq!(a3952.dual_connections, None);
        assert_eq!(a3952.settings.surround_sound, None);

        let a3968 = state(ModelDriver::A3968);
        assert_eq!(a3968.tws_connected, Some(true));
        assert_eq!(a3968.touch_tone, Some(false));
        assert_eq!(a3968.dual_connections, Some(true));
        assert_eq!(a3968.settings.surround_sound, Some(true));
        // The legacy A3968 registration has no LDAC or wearing module.
        assert_eq!(a3968.settings.ldac, None);
        assert_eq!(a3968.wearing_detection, None);

        // The sub-mode capabilities follow the same registrations.
        for model in [ModelDriver::A3936, ModelDriver::A3952, ModelDriver::A3968] {
            assert!(model.capabilities().extended_sound_mode_write, "{model:?}");
            for setting in [
                ExtendedSoundModeSetting::Transparency(TransparencyMode::VocalMode),
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Manual),
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Adaptive),
                ExtendedSoundModeSetting::ManualNoiseCanceling(1),
                ExtendedSoundModeSetting::ManualNoiseCanceling(3),
                ExtendedSoundModeSetting::WindNoiseSuppression(true),
            ] {
                assert!(
                    model.supports_extended_sound_mode(setting),
                    "{model:?} {setting:?}"
                );
            }
            for setting in [
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Transportation),
                ExtendedSoundModeSetting::ManualNoiseCanceling(0),
                ExtendedSoundModeSetting::ManualNoiseCanceling(4),
                ExtendedSoundModeSetting::EnvironmentDetection(true),
            ] {
                assert!(
                    !model.supports_extended_sound_mode(setting),
                    "{model:?} {setting:?}"
                );
            }
        }
    }

    #[test]
    fn unknown_flag_bytes_stay_unknown_and_refuse_every_write() {
        let flags = [
            (ModelDriver::A3936, vec![123usize, 126, 127]),
            (ModelDriver::A3952, vec![127, 128, 133, 136]),
            (ModelDriver::A3968, vec![124, 126, 127]),
        ];
        for (model, offsets) in flags {
            for offset in offsets {
                let mut candidate = body(fixture(model)).to_vec();
                candidate[offset] = 2;
                let state = model
                    .decode_state(&candidate)
                    .expect("the other fields stay readable");
                let unknown_flags = [
                    state.touch_tone,
                    state.wearing_detection,
                    state.settings.ldac,
                    state.settings.wearing_tone,
                    state.dual_connections,
                    state.settings.surround_sound,
                ];
                assert!(
                    unknown_flags.contains(&None),
                    "{model:?} offset {offset} must not decode as a known flag"
                );
            }
        }

        let mut a3936 = body(fixture(ModelDriver::A3936)).to_vec();
        a3936[123] = 2;
        a3936[126] = 2;
        a3936[127] = 2;
        let a3936 = ModelDriver::A3936
            .decode_state(&a3936)
            .expect("unknown flags keep the state readable");
        assert_eq!(
            a3936.touch_tone_write(false),
            Err(ModelError::InvalidTouchToneWrite)
        );
        assert_eq!(a3936.ldac_write(true), Err(ModelError::InvalidLdacWrite));
        assert_eq!(
            a3936.dual_connections_write(true),
            Err(ModelError::InvalidDualConnectionsWrite)
        );

        let mut a3952 = body(fixture(ModelDriver::A3952)).to_vec();
        a3952[128] = 2;
        a3952[133] = 2;
        a3952[136] = 2;
        let a3952 = ModelDriver::A3952
            .decode_state(&a3952)
            .expect("unknown flags keep the state readable");
        assert_eq!(
            a3952.wearing_detection_write(false),
            Err(ModelError::InvalidWearingDetectionWrite)
        );
        assert_eq!(
            a3952.wearing_tone_write(false),
            Err(ModelError::InvalidWearingToneWrite)
        );
        assert_eq!(a3952.ldac_write(true), Err(ModelError::InvalidLdacWrite));

        let mut a3968 = body(fixture(ModelDriver::A3968)).to_vec();
        a3968[124] = 2;
        a3968[126] = 2;
        a3968[127] = 2;
        let a3968 = ModelDriver::A3968
            .decode_state(&a3968)
            .expect("unknown flags keep the state readable");
        assert_eq!(
            a3968.surround_sound_write(false),
            Err(ModelError::InvalidSurroundSoundWrite)
        );
        assert_eq!(
            a3968.dual_connections_write(false),
            Err(ModelError::InvalidDualConnectionsWrite)
        );
        assert_eq!(
            a3968.touch_tone_write(false),
            Err(ModelError::InvalidTouchToneWrite)
        );
    }

    #[test]
    fn the_dual_battery_models_read_tws_connected_from_their_status() {
        for model in [ModelDriver::A3936, ModelDriver::A3952, ModelDriver::A3968] {
            assert_eq!(state(model).tws_connected, Some(true), "{model:?}");
            let mut disconnected = body(fixture(model)).to_vec();
            disconnected[1] = 0;
            assert_eq!(
                model
                    .decode_state(&disconnected)
                    .expect("one-earbud state")
                    .tws_connected,
                Some(false),
                "{model:?}"
            );
            disconnected[1] = 2;
            assert_eq!(
                model
                    .decode_state(&disconnected)
                    .expect("state with an unknown connected byte")
                    .tws_connected,
                None,
                "{model:?}"
            );
        }
    }

    #[test]
    fn the_a3968_surround_sound_flag_is_writable() {
        let a3968 = state(ModelDriver::A3968);
        assert_eq!(a3968.surround_sound_write(false), Ok([0]));
        assert_eq!(a3968.surround_sound_write(true), Ok([1]));
        for model in [ModelDriver::A3936, ModelDriver::A3952] {
            assert_eq!(
                state(model).surround_sound_write(true),
                Err(ModelError::InvalidSurroundSoundWrite),
                "{model:?}"
            );
        }
    }

    #[test]
    fn the_dual_submode_writes_keep_every_neighbouring_byte() {
        use openscl4_models::{
            ExtendedSoundModeSetting, ExtendedSubmodeControls, NoiseCancelingMode, TransparencyMode,
        };

        let a3936 = state(ModelDriver::A3936);
        assert_eq!(
            a3936.extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Ok(vec![vec![0x02, 0x20, 0x00, 0x01, 0x00, 0x00]])
        );
        assert_eq!(
            a3936.extended_submode_write_target(ExtendedSoundModeSetting::WindNoiseSuppression(
                true
            )),
            Ok(Some(ExtendedSubmodeControls::Six([
                0x02, 0x30, 0x00, 0x01, 0x01, 0x00
            ])))
        );

        let a3952 = state(ModelDriver::A3952);
        assert_eq!(
            a3952.extended_submode_write_target(ExtendedSoundModeSetting::NoiseCanceling(
                NoiseCancelingMode::Adaptive
            )),
            Ok(Some(ExtendedSubmodeControls::Six([
                0x02, 0x30, 0x00, 0x01, 0x01, 0x01
            ])))
        );

        let a3968 = state(ModelDriver::A3968);
        // The legacy writer of the A3968 replaces the unexposed tail with FF.
        assert_eq!(
            a3968.extended_submode_write_target(ExtendedSoundModeSetting::Transparency(
                TransparencyMode::FullyTransparent
            )),
            Ok(Some(ExtendedSubmodeControls::Six([
                0x00, 0x32, 0x00, 0x00, 0x00, 0xff
            ])))
        );

        // An unknown neighbour of a single-frame model is preserved exactly.
        let mut candidate = body(fixture(ModelDriver::A3936)).to_vec();
        candidate[118] = 0x3f;
        candidate[120] = 9;
        candidate[122] = 0xaa;
        let a3936 = ModelDriver::A3936
            .decode_state(&candidate)
            .expect("single-frame models do not refuse unknown neighbours");
        assert_eq!(
            a3936.extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(1)),
            Ok(vec![vec![0x02, 0x1f, 0x00, 0x09, 0x00, 0xaa]])
        );

        // The A3952 ordered migration refuses an unknown control byte instead of
        // normalizing it into a known value.
        let mut candidate = body(fixture(ModelDriver::A3952)).to_vec();
        candidate[123] = 5;
        let a3952 = ModelDriver::A3952
            .decode_state(&candidate)
            .expect("the state itself stays readable");
        assert_eq!(
            a3952.extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(1)),
            Err(ModelError::UnknownSoundModeField("transparency mode"))
        );
    }

    #[test]
    fn a_changed_read_only_wind_detected_bit_does_not_fail_the_controls_match() {
        use openscl4_models::ExtendedSubmodeControls;

        for model in [ModelDriver::A3936, ModelDriver::A3952, ModelDriver::A3968] {
            let state = state(model);
            let observed = state.dual_submode_block().expect("six-byte block");
            let matches = |block: [u8; 6]| {
                state.extended_submode_controls_match(ExtendedSubmodeControls::Six(block))
            };
            assert!(matches(observed), "{model:?} matches its unchanged block");

            // The wind-detection bit is read-only and can change between the
            // pre-read and the read-back, so it never fails an otherwise
            // matching confirmation.
            let mut detected = observed;
            detected[4] ^= 0b10;
            assert!(
                matches(detected),
                "{model:?} masks the read-only wind-detection bit"
            );

            // Every other byte still has to match.
            let mut changed = observed;
            changed[2] ^= 0x01;
            assert!(
                !matches(changed),
                "{model:?} still refuses a changed writable byte"
            );
        }
    }
}
