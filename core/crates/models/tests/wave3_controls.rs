#![forbid(unsafe_code)]

//! Wave 3 managed groups: the packed A3035/A3040/A3062 sound-mode blocks, the
//! D1202 family block and the documented A3028/A3029 state layouts.
//!
//! The fixtures are the committed measured states (`core/data/*`); the A3028
//! bodies are the captures documented by the inherited parser tests for GitHub
//! issue 141 and flathub issue 34 (`a3028/packets/state_update_packet.rs`).

#[cfg(test)]
mod tests {
    use openscl4_models::{
        AutoPowerOff, ManagedSoundModeField, ManagedSoundModeWrite, ModelDriver, ModelError,
        SoundMode, SpatialAudioMode, SpatialAudioWrite, registry,
    };

    const A3035_STATE: &[u8] = include_bytes!("../../../data/a3035-state-reference.bin");
    const A3040_STATE: &[u8] = include_bytes!("../../../data/a3040-state-reference.bin");
    const A3062_STATE: &[u8] = include_bytes!("../../../data/a3062-pilot-state.bin");
    const D1202_STATE: &[u8] = include_bytes!("../../../data/d1202-pilot-state.bin");
    const D1202C_STATE: &[u8] = include_bytes!("../../../data/d1202c-pilot-state.bin");

    /// The 67-byte A3028 state body of GitHub issue 141.
    ///
    /// The inherited parser test carries this capture; the body is the sixty
    /// measured state bytes followed by the documented seven-byte `ExtraFields`
    /// block (`unknown1`, touch control, dual connections, auto power off and
    /// the two prompt tones).
    const A3028_ISSUE_141_BODY: &[u8] = &[
        0x05, 0x00, 0x0e, 0x00, 0x78, 0x96, 0x96, 0x8c, 0xa0, 0xaa, 0x96, 0xa0, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x34, 0x2e, 0x33, 0x33, 0x33,
        0x30, 0x32, 0x38, 0x36, 0x44, 0x43, 0x38, 0x39, 0x33, 0x34, 0x34, 0x34, 0x37, 0x39, 0x38,
        0x00, 0x00, 0x01, 0x01, 0x01, 0x01, 0x01,
    ];

    /// The 70-byte A3028 state body of flathub issue 34.
    ///
    /// The capture carries a ten-byte tail after the serial instead of the
    /// documented seven-byte `ExtraFields` block. The inherited parser accepts
    /// the state by leaving the tail unread; the modular decoder accepts the
    /// length as a confirmed base state and reports no auto power off value.
    const A3028_FLATHUB_ISSUE_34_BODY: &[u8] = &[
        0x05, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x01, 0x01, 0x00, 0x00, 0x30, 0x35, 0x2e, 0x31, 0x39, 0x33,
        0x30, 0x32, 0x38, 0x42, 0x33, 0x42, 0x43, 0x32, 0x34, 0x38, 0x35, 0x30, 0x45, 0x38, 0x38,
        0x00, 0x01, 0x01, 0x01, 0x00, 0x01, 0x01, 0x03, 0x04, 0x03,
    ];

    /// One complete inbound frame is nine header bytes, the body, and a checksum.
    fn body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x01, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    fn state(model: ModelDriver, fixture: &[u8]) -> openscl4_models::DeviceState {
        model.decode_state(body(fixture)).expect("measured state")
    }

    fn managed(state: openscl4_models::DeviceState, field: ManagedSoundModeField) -> Option<u8> {
        state.managed_sound_mode_value(field)
    }

    #[test]
    fn the_packed_a3035_block_reports_its_measured_sub_modes() {
        let state = state(ModelDriver::A3035, A3035_STATE);
        assert_eq!(
            managed(state, ManagedSoundModeField::ManualNoiseCanceling),
            Some(5)
        );
        // The measured packed byte is 0x50: the low nibble decodes through the
        // legacy 1..=5 clamp, so it reports 1 rather than 0.
        assert_eq!(
            managed(state, ManagedSoundModeField::AdaptiveNoiseCancelingLevel),
            Some(1)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::NoiseCancelingMode),
            Some(0),
            "the A3035 registration calls its first sub-mode Custom"
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::WindNoiseSuppression),
            Some(1)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::ManualTransparency),
            Some(5)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::TransparencyMode),
            None,
            "the A3035 has no transparency sub-mode select"
        );
    }

    #[test]
    fn the_packed_a3040_block_reports_its_measured_sub_modes() {
        let state = state(ModelDriver::A3040, A3040_STATE);
        assert_eq!(
            managed(state, ManagedSoundModeField::ManualNoiseCanceling),
            Some(5)
        );
        // The A3040 adaptive level keeps its legacy 0..=5 range.
        assert_eq!(
            managed(state, ManagedSoundModeField::AdaptiveNoiseCancelingLevel),
            Some(0)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::TransparencyMode),
            Some(0),
            "the A3040 registration calls its first transparency sub-mode TalkMode"
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::NoiseCancelingMode),
            Some(1)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::WindNoiseSuppression),
            Some(0)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::ManualTransparency),
            Some(5)
        );
    }

    #[test]
    fn the_packed_a3062_block_reports_its_measured_sub_modes() {
        let state = state(ModelDriver::A3062, A3062_STATE);
        assert_eq!(
            managed(state, ManagedSoundModeField::ManualNoiseCanceling),
            Some(1)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::AdaptiveNoiseCancelingLevel),
            Some(1)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::NoiseCancelingMode),
            Some(0)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::WindNoiseSuppression),
            Some(0)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::ManualTransparency),
            Some(1)
        );
        assert_eq!(
            managed(state, ManagedSoundModeField::TransparencyMode),
            None,
            "the A3062 has no transparency sub-mode select"
        );
    }

    #[test]
    fn the_packed_families_echo_the_fields_a_write_does_not_change() {
        let a3035 = state(ModelDriver::A3035, A3035_STATE);
        assert_eq!(
            a3035
                .managed_sound_mode_write(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::ManualNoiseCanceling,
                    value: 3,
                })
                .expect("measured write"),
            [0x00, 0x31, 0x00, 0x00, 0x01, 0x05],
            "the mode, the sub-mode, the wind flag and the transparency strength stay"
        );
        assert_eq!(
            a3035
                .managed_sound_mode_write(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::WindNoiseSuppression,
                    value: 0,
                })
                .expect("measured write"),
            [0x00, 0x51, 0x00, 0x00, 0x00, 0x05]
        );

        let a3040 = state(ModelDriver::A3040, A3040_STATE);
        assert_eq!(
            a3040
                .managed_sound_mode_write(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::NoiseCancelingMode,
                    value: 0,
                })
                .expect("measured write"),
            [0x00, 0x50, 0x00, 0x00, 0x00, 0x05]
        );
        assert_eq!(
            a3040
                .managed_sound_mode_write(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::ManualTransparency,
                    value: 2,
                })
                .expect("measured write"),
            [0x00, 0x50, 0x00, 0x01, 0x00, 0x02]
        );

        let a3062 = state(ModelDriver::A3062, A3062_STATE);
        assert_eq!(
            a3062
                .managed_sound_mode_write(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::ManualNoiseCanceling,
                    value: 4,
                })
                .expect("measured write"),
            [0x02, 0x41, 0x01, 0x00, 0x00, 0x01]
        );
        assert_eq!(
            a3062
                .managed_sound_mode_write(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::WindNoiseSuppression,
                    value: 1,
                })
                .expect("measured write"),
            [0x02, 0x11, 0x01, 0x00, 0x01, 0x01]
        );
    }

    #[test]
    fn a_packed_write_is_confirmed_by_the_state_it_produces() {
        for (model, fixture, field, value) in [
            (
                ModelDriver::A3035,
                A3035_STATE,
                ManagedSoundModeField::ManualNoiseCanceling,
                3,
            ),
            (
                ModelDriver::A3040,
                A3040_STATE,
                ManagedSoundModeField::ManualTransparency,
                2,
            ),
            (
                ModelDriver::A3062,
                A3062_STATE,
                ManagedSoundModeField::NoiseCancelingMode,
                1,
            ),
        ] {
            let state = state(model, fixture);
            let write = ManagedSoundModeWrite { field, value };
            let write_body = state
                .managed_sound_mode_write(write)
                .expect("measured write");
            // The measured write body is the state's sound-mode field block, so
            // applying it to the fixture reproduces the state the device reports.
            let mut confirmed = body(fixture).to_vec();
            let offsets = match model {
                ModelDriver::A3035 => (69, 75),
                ModelDriver::A3040 => (49, 55),
                ModelDriver::A3062 => (69, 75),
                _ => unreachable!(),
            };
            confirmed[offsets.0..offsets.1].copy_from_slice(&write_body);
            let confirmed = model.decode_state(&confirmed).expect("confirmed state");
            assert!(
                confirmed.managed_sound_mode_matches(write),
                "{model:?} did not report the requested field"
            );
        }
    }

    #[test]
    fn the_packed_families_refuse_values_outside_their_legacy_ranges() {
        for (model, fixture) in [
            (ModelDriver::A3035, A3035_STATE),
            (ModelDriver::A3040, A3040_STATE),
            (ModelDriver::A3062, A3062_STATE),
        ] {
            let state = state(model, fixture);
            for write in [
                ManagedSoundModeWrite {
                    field: ManagedSoundModeField::ManualNoiseCanceling,
                    value: 0,
                },
                ManagedSoundModeWrite {
                    field: ManagedSoundModeField::ManualNoiseCanceling,
                    value: 6,
                },
                ManagedSoundModeWrite {
                    field: ManagedSoundModeField::ManualTransparency,
                    value: 0,
                },
                ManagedSoundModeWrite {
                    field: ManagedSoundModeField::NoiseCancelingMode,
                    value: 2,
                },
                ManagedSoundModeWrite {
                    field: ManagedSoundModeField::WindNoiseSuppression,
                    value: 2,
                },
                ManagedSoundModeWrite {
                    field: ManagedSoundModeField::RealTimeAdaptiveNoiseCanceling,
                    value: 1,
                },
            ] {
                assert_eq!(
                    state.managed_sound_mode_write(write),
                    Err(ModelError::InvalidSoundModeWrite),
                    "{model:?} accepted {write:?}"
                );
            }
        }
        // Only the A3040 reports a transparency sub-mode select; the A3035 and
        // A3062 keep the byte but have no registration entry for it.
        assert_eq!(
            state(ModelDriver::A3040, A3040_STATE).managed_sound_mode_write(
                ManagedSoundModeWrite {
                    field: ManagedSoundModeField::TransparencyMode,
                    value: 1,
                }
            ),
            Ok(vec![0x00, 0x50, 0x01, 0x01, 0x00, 0x05])
        );
        for (model, fixture) in [
            (ModelDriver::A3035, A3035_STATE),
            (ModelDriver::A3062, A3062_STATE),
        ] {
            assert_eq!(
                state(model, fixture).managed_sound_mode_write(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::TransparencyMode,
                    value: 0,
                }),
                Err(ModelError::InvalidSoundModeWrite),
                "{model:?} accepted a transparency sub-mode it does not register"
            );
        }
    }

    #[test]
    fn the_d1202_family_reports_its_measured_seven_byte_block() {
        let p31i = state(ModelDriver::D1202, D1202_STATE);
        assert_eq!(
            managed(p31i, ManagedSoundModeField::ManualNoiseCanceling),
            Some(5)
        );
        assert_eq!(
            managed(p31i, ManagedSoundModeField::AdaptiveNoiseCancelingLevel),
            Some(0),
            "the captured adaptive byte is the named Weak level"
        );
        assert_eq!(
            managed(p31i, ManagedSoundModeField::TransparencyMode),
            Some(0)
        );
        assert_eq!(
            managed(p31i, ManagedSoundModeField::NoiseCancelingMode),
            Some(0)
        );
        assert_eq!(
            managed(p31i, ManagedSoundModeField::WindNoiseSuppression),
            Some(0)
        );
        assert_eq!(
            managed(p31i, ManagedSoundModeField::MultiSceneNoiseCanceling),
            Some(0)
        );
        assert_eq!(
            managed(p31i, ManagedSoundModeField::RealTimeAdaptiveNoiseCanceling),
            Some(0)
        );

        let r60i = state(ModelDriver::D1202C, D1202C_STATE);
        assert_eq!(
            managed(r60i, ManagedSoundModeField::ManualNoiseCanceling),
            Some(4)
        );
        assert_eq!(
            managed(r60i, ManagedSoundModeField::AdaptiveNoiseCancelingLevel),
            Some(1)
        );
        assert_eq!(
            managed(r60i, ManagedSoundModeField::TransparencyMode),
            Some(1)
        );
        assert_eq!(
            managed(r60i, ManagedSoundModeField::WindNoiseSuppression),
            Some(1)
        );
    }

    #[test]
    fn the_d1202_family_changes_one_byte_through_the_measured_frame() {
        let p31i = state(ModelDriver::D1202, D1202_STATE);
        assert_eq!(
            p31i.managed_sound_mode_write(ManagedSoundModeWrite {
                field: ManagedSoundModeField::ManualNoiseCanceling,
                value: 3,
            })
            .expect("measured write"),
            [0x00, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            p31i.managed_sound_mode_write(ManagedSoundModeWrite {
                field: ManagedSoundModeField::RealTimeAdaptiveNoiseCanceling,
                value: 1,
            })
            .expect("measured write"),
            [0x00, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01]
        );

        let r60i = state(ModelDriver::D1202C, D1202C_STATE);
        assert_eq!(
            r60i.managed_sound_mode_write(ManagedSoundModeWrite {
                field: ManagedSoundModeField::WindNoiseSuppression,
                value: 0,
            })
            .expect("measured write"),
            [0x00, 0x41, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00]
        );
        assert_eq!(
            r60i.managed_sound_mode_write(ManagedSoundModeWrite {
                field: ManagedSoundModeField::MultiSceneNoiseCanceling,
                value: 2,
            })
            .expect("measured write"),
            [0x00, 0x41, 0x01, 0x00, 0x01, 0x00, 0x02, 0x00]
        );
    }

    #[test]
    fn the_d1202_family_write_is_confirmed_by_the_state_it_produces() {
        for (model, fixture, field, value) in [
            (
                ModelDriver::D1202,
                D1202_STATE,
                ManagedSoundModeField::NoiseCancelingMode,
                2,
            ),
            (
                ModelDriver::D1202C,
                D1202C_STATE,
                ManagedSoundModeField::TransparencyMode,
                0,
            ),
            (
                ModelDriver::D1202,
                D1202_STATE,
                ManagedSoundModeField::MultiSceneNoiseCanceling,
                1,
            ),
        ] {
            let state = state(model, fixture);
            let write = ManagedSoundModeWrite { field, value };
            let body = state
                .managed_sound_mode_write(write)
                .expect("measured write");
            let mut confirmed = self::body(fixture).to_vec();
            confirmed[119..127].copy_from_slice(&body[..8]);
            let confirmed = model.decode_state(&confirmed).expect("confirmed state");
            assert!(
                confirmed.managed_sound_mode_matches(write),
                "{model:?} did not report the requested field"
            );
        }
    }

    #[test]
    fn the_d1202_family_refuses_the_fields_it_does_not_report() {
        let state = state(ModelDriver::D1202, D1202_STATE);
        for write in [
            ManagedSoundModeWrite {
                field: ManagedSoundModeField::ManualTransparency,
                value: 3,
            },
            ManagedSoundModeWrite {
                field: ManagedSoundModeField::RealTimeAdaptiveNoiseCanceling,
                value: 2,
            },
            ManagedSoundModeWrite {
                field: ManagedSoundModeField::ManualNoiseCanceling,
                value: 0,
            },
            ManagedSoundModeWrite {
                field: ManagedSoundModeField::NoiseCancelingMode,
                value: 3,
            },
            ManagedSoundModeWrite {
                field: ManagedSoundModeField::MultiSceneNoiseCanceling,
                value: 3,
            },
        ] {
            assert_eq!(
                state.managed_sound_mode_write(write),
                Err(ModelError::InvalidSoundModeWrite),
                "accepted {write:?}"
            );
        }
    }

    #[test]
    fn the_d1202_spatial_audio_mode_changes_through_the_control_frame() {
        let raw = body(D1202_STATE);
        let state = state(ModelDriver::D1202, D1202_STATE);
        assert_eq!(
            state.spatial_audio.map(|audio| audio.mode),
            Some(SpatialAudioMode::Music)
        );
        let commands = state
            .spatial_audio_commands(
                SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Movie),
                    music_mode: None,
                },
                raw,
            )
            .expect("the captured state carries the controls");
        assert_eq!(2, commands.len(), "the mode change enables then disables");
        assert_eq!(
            Some(SpatialAudioMode::Movie),
            commands
                .last()
                .and_then(|command| command.expected().mode.into())
        );
    }

    #[test]
    fn the_documented_a3028_github_issue_141_state_reports_auto_power_off() {
        assert_eq!(67, A3028_ISSUE_141_BODY.len());
        let state = ModelDriver::A3028
            .decode_state(A3028_ISSUE_141_BODY)
            .expect("the documented capture decodes");
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );
        assert_eq!(
            state.sound_mode,
            Some(SoundMode::NoiseCanceling),
            "the captured sound-mode bytes start with the noise-canceling value"
        );
        assert_eq!(
            state
                .auto_power_off_write(openscl4_models::AutoPowerOffSetting::Disabled)
                .map(|write| write.body().to_vec()),
            Ok(vec![0, 1])
        );
    }

    #[test]
    fn the_documented_a3028_flathub_issue_34_state_is_a_base_state_only() {
        assert_eq!(70, A3028_FLATHUB_ISSUE_34_BODY.len());
        let state = ModelDriver::A3028
            .decode_state(A3028_FLATHUB_ISSUE_34_BODY)
            .expect("the documented capture is accepted");
        assert_eq!(
            state.sound_mode,
            Some(SoundMode::Transparency),
            "the captured sound-mode byte is the transparency value"
        );
        assert_eq!(
            state.auto_power_off, None,
            "the ten-byte tail is not the documented seven-byte extra-fields block"
        );
        assert_eq!(
            state.auto_power_off_write(openscl4_models::AutoPowerOffSetting::Disabled),
            Err(ModelError::InvalidAutoPowerOffWrite)
        );
    }

    /// The new 70-byte branch must still select A3028 for the documented body.
    ///
    /// The 70-byte length is shared with the paired A3330 capture, so a body of
    /// that length is selected as A3028 only when its serial names the family.
    /// The documented flathub issue 34 packet does; the paired capture does not
    /// and stays with the paired layout, so `identify_state` reports it as its
    /// own model (covered by the paired tests) instead of a malformed A3028.
    #[test]
    fn the_documented_70_byte_a3028_body_identifies_the_model() {
        assert_eq!(
            registry::identify_state(A3028_FLATHUB_ISSUE_34_BODY),
            Ok(ModelDriver::A3028),
            "the documented 70-byte capture carries the family serial"
        );
        assert_eq!(
            registry::identify_state(A3028_ISSUE_141_BODY),
            Ok(ModelDriver::A3028),
            "the documented 67-byte capture keeps its measured layout"
        );
    }

    #[test]
    fn the_undocumented_state_lengths_stay_rejected() {
        for length in [59, 61, 66, 68, 69, 71] {
            assert_eq!(
                ModelDriver::A3028.decode_state(&vec![0; length]),
                Err(ModelError::IncompleteState),
                "the {length}-byte body is not a documented layout"
            );
        }
    }

    #[test]
    fn the_paired_layouts_report_the_measured_touch_tone() {
        for (model, bytes) in [
            (
                ModelDriver::A3330,
                include_bytes!("../../../data/a3330-paired-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3388,
                include_bytes!("../../../data/a3388-paired-state.bin").as_slice(),
            ),
        ] {
            let state = state(model, bytes);
            assert_eq!(
                state.paired.and_then(|paired| paired.touch_tone),
                Some(true),
                "{model:?} reports the paired touch-tone flag"
            );
            assert_eq!(
                state.touch_tone_enabled(),
                Some(true),
                "{model:?} exposes the paired flag to the catalog"
            );
            assert_eq!(
                state.managed_sound_mode_value(ManagedSoundModeField::ManualNoiseCanceling),
                None,
                "{model:?} has no managed sound-mode block"
            );
        }
    }
}
