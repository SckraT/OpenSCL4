#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    #[cfg(feature = "peer-frame-internals")]
    use openscl4_models::PeerCommandBody;
    use openscl4_models::{
        A3035_AUTO_PLAY_PAUSE, A3035_AUTO_POWER_OFF, A3035_BATTERY_ALERT,
        A3035_BUTTON_CONFIGURATION, A3035_DUAL_CONNECTIONS, A3035_LDAC, A3035_LIMIT_HIGH_VOLUME,
        A3035_VOICE_PROMPT, A3040_AUTO_POWER_OFF, A3040_BUTTON_CONFIGURATION,
        A3040_DUAL_CONNECTIONS, A3040_LDAC, A3040_LIMIT_HIGH_VOLUME, A3040_LOW_BATTERY_PROMPT,
        A3040_VOICE_PROMPT, AmbientSoundModeCycle, AutoPowerOff, AutoPowerOffSetting, ButtonAction,
        DoublePressConfiguration, DualConnectionsPeers, EqualizerSetting, LimitHighVolume,
        ModelDriver, ModelError, SettingsSnapshot, SoundMode, VolumeLimitRefreshRate,
        decode_dual_connections_page, registry,
    };

    const A3035_STATE: &[u8] = include_bytes!("../../../data/a3035-state-reference.bin");
    const A3040_STATE: &[u8] = include_bytes!("../../../data/a3040-state-reference.bin");
    /// The A3035 legacy driver's two-peer list, split into pages for the shared
    /// container. Peer identifiers are synthetic; see `core/data/README.md`.
    const PEERS_PAGE_1: &[u8] = include_bytes!("../../../data/a3035-a3040-peers-page-1.bin");
    const PEERS_PAGE_2: &[u8] = include_bytes!("../../../data/a3035-a3040-peers-page-2.bin");
    const PEERS_AFTER_FORGET: &[u8] =
        include_bytes!("../../../data/a3035-a3040-peers-after-forget.bin");
    const PEER_ADDRESSES: [[u8; 6]; 2] = [
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
        [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
    ];
    const PEER_NAMES: [&str; 2] = ["Synthetic Peer One", "Synthetic Peer Two"];

    /// The measured curve in the A3035 reference: SoundcoreSignature preset 0.
    const A3035_REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0,
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    };
    /// The measured curve in the A3040 reference: preset 17 (Rock).
    const A3040_REFERENCE_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 17,
        volume_adjustments: [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
    };

    #[test]
    fn identifies_both_models_from_their_measured_state() {
        let a3035 = state_body(A3035_STATE, ModelDriver::A3035);
        let a3040 = state_body(A3040_STATE, ModelDriver::A3040);
        assert_eq!(registry::identify_state(&a3035), Ok(ModelDriver::A3035));
        assert_eq!(registry::identify_state(&a3040), Ok(ModelDriver::A3040));

        let mut unknown = a3035.clone();
        unknown[7..23].copy_from_slice(b"9999UNKNOWN00000");
        assert_eq!(
            registry::identify_state(&unknown),
            Err(ModelError::UnknownModel)
        );
    }

    #[test]
    fn rejects_a_state_whose_serial_names_the_other_model() {
        let a3035 = state_body(A3035_STATE, ModelDriver::A3035);
        assert!(ModelDriver::A3040.decode_confirmed_state(&a3035).is_none());
        let a3040 = state_body(A3040_STATE, ModelDriver::A3040);
        assert!(ModelDriver::A3035.decode_confirmed_state(&a3040).is_none());
    }

    #[test]
    fn admits_only_the_measured_state_lengths() {
        for (model, fixture, length) in [
            (ModelDriver::A3035, A3035_STATE, 95),
            (ModelDriver::A3040, A3040_STATE, 142),
        ] {
            let body = state_body(fixture, model);
            assert_eq!(body.len(), length);
            assert!(model.decode_confirmed_state(&body).is_some());
            for other in [length - 1, length + 1] {
                let mut resized = body.clone();
                resized.resize(other, 0);
                assert!(
                    model.decode_confirmed_state(&resized).is_none(),
                    "{model:?} accepted {other} bytes"
                );
            }
        }
    }

    #[test]
    fn reads_the_a3035_reference_state() {
        let state = confirmed(ModelDriver::A3035, A3035_STATE);
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.battery.device, Some(100));
        assert_eq!(
            state.firmware_device.map(|version| version.to_string()),
            Some("06.87".to_owned())
        );
        assert_eq!(state.equalizer, Some(A3035_REFERENCE_CURVE));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        assert_eq!(
            state.settings.button_double_press,
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );
        assert_eq!(
            state.settings.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: false,
            })
        );
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: false,
                db_limit: 90,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );
        assert_eq!(state.settings.dual_connections, Some(false));
        assert_eq!(state.settings.ldac, Some(true));
        assert_eq!(state.settings.auto_play_pause, Some(true));
        assert_eq!(state.settings.battery_alert, Some(true));
        assert_eq!(state.settings.voice_prompt, Some(true));
        assert_eq!(state.settings.low_battery_prompt, None);
    }

    #[test]
    fn reads_the_a3040_reference_state() {
        let state = confirmed(ModelDriver::A3040, A3040_STATE);
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.battery.device, Some(60));
        assert_eq!(
            state.firmware_device.map(|version| version.to_string()),
            Some("02.34".to_owned())
        );
        assert_eq!(state.equalizer, Some(A3040_REFERENCE_CURVE));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        assert_eq!(
            state.settings.button_double_press,
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );
        assert_eq!(
            state.settings.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: true,
            })
        );
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: false,
                db_limit: 90,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );
        assert_eq!(state.settings.dual_connections, Some(true));
        assert_eq!(state.settings.ldac, Some(false));
        assert_eq!(state.settings.auto_play_pause, None);
        assert_eq!(state.settings.battery_alert, None);
        assert_eq!(state.settings.voice_prompt, Some(true));
        assert_eq!(state.settings.low_battery_prompt, Some(true));
    }

    #[test]
    fn writes_the_a3035_reference_sound_modes() {
        let body = state_body(A3035_STATE, ModelDriver::A3035);
        let state = ModelDriver::A3035
            .decode_confirmed_state(&body)
            .expect("confirmed A3035 state");
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Normal),
            Ok(vec![0x02, 0x51, 0x02, 0x00, 0x01, 0x05])
        );
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::NoiseCanceling),
            Ok(vec![0x00, 0x51, 0x00, 0x00, 0x01, 0x05])
        );
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );
    }

    #[test]
    fn writes_the_a3040_reference_sound_modes() {
        let body = state_body(A3040_STATE, ModelDriver::A3040);
        let state = ModelDriver::A3040
            .decode_confirmed_state(&body)
            .expect("confirmed A3040 state");
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Normal),
            Ok(vec![0x02, 0x50, 0x00, 0x01, 0x00, 0x05])
        );
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Transparency),
            Ok(vec![0x01, 0x50, 0x00, 0x01, 0x00, 0x05])
        );
    }

    #[test]
    fn keeps_the_legacy_clamps_of_the_packed_controls() {
        let mut body = state_body(A3035_STATE, ModelDriver::A3035);
        body[70] = 0x00;
        let state = ModelDriver::A3035
            .decode_confirmed_state(&body)
            .expect("confirmed state with packed controls");
        // Both A3035 values clamp to 1, so the unused byte stays the ambient mode.
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Normal),
            Ok(vec![0x02, 0x11, 0x02, 0x00, 0x01, 0x05])
        );

        let mut body = state_body(A3040_STATE, ModelDriver::A3040);
        body[54] = 3;
        let state = ModelDriver::A3040
            .decode_confirmed_state(&body)
            .expect("confirmed state with a transparency level");
        // The A3040 parser keeps the raw custom transparency byte.
        assert_eq!(
            state.ambient_sound_mode_write(SoundMode::Normal),
            Ok(vec![0x02, 0x50, 0x00, 0x01, 0x00, 0x03])
        );
    }

    #[test]
    fn rejects_unrecognized_and_airplane_sound_modes() {
        for value in [3, 4, u8::MAX] {
            let mut body = state_body(A3035_STATE, ModelDriver::A3035);
            body[69] = value;
            assert_eq!(
                ModelDriver::A3035.decode_state(&body),
                Err(ModelError::UnknownSoundMode),
                "sound mode byte {value}"
            );
        }
    }

    #[test]
    fn writes_the_a3035_reference_custom_equalizer_body() {
        let body = state_body(A3035_STATE, ModelDriver::A3035);
        let setting = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-60, 0, 0, 0, 0, 0, 0, 60, 0, 0],
        };
        assert_eq!(
            ModelDriver::A3035.equalizer_write_body(setting, &body),
            Ok(vec![
                254, 254, // preset
                0, 0, // favorite music genre
                60, 120, 120, 120, 120, 120, 120, 180, 120, 120, // requested curve
                255, 255, // unknown hear-id block
                0,   // hear id disabled
                255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // hear-id volume
                0, 0, 0, 0, // hear-id time
                0, // hear-id type
                255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // custom hear-id curve
                112, 124, 119, 121, 119, 121, 116, 129, 120, 0, // dynamic range compression
                0, // unknown
            ])
        );
    }

    #[test]
    fn writes_the_a3035_reference_preset_equalizer_body() {
        let body = state_body(A3035_STATE, ModelDriver::A3035);
        let acoustic = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
        };
        assert_eq!(
            ModelDriver::A3035.equalizer_write_body(acoustic, &body),
            Ok(vec![
                1, 0, // Acoustic preset
                0, 0, // favorite music genre
                160, 130, 140, 140, 160, 160, 160, 140, 120, 0, // requested curve
                255, 255, 0, // disabled hear-id block
                255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // hear-id volume
                0, 0, 0, 0, // hear-id time
                0, // hear-id type
                255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // custom hear-id curve
                125, 118, 123, 120, 124, 122, 124, 121, 120, 0, // dynamic range compression
                0, // unknown
            ])
        );
    }

    #[test]
    fn writes_the_a3040_reference_signature_equalizer_body() {
        let body = state_body(A3040_STATE, ModelDriver::A3040);
        let signature = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
        };
        let write = ModelDriver::A3040
            .equalizer_write_body(signature, &body)
            .expect("measured signature write");
        assert_eq!(write.len(), 93);
        assert_eq!(&write[0..4], &[0, 0, 17, 0]);
        assert_eq!(
            &write[4..24],
            &[
                120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 120, 120, 120, 120, 120, 120, 120,
                120, 120, 0
            ]
        );
        assert_eq!(&write[24..27], &[0, 1, 0]);
        assert_eq!(
            &write[27..47],
            &[
                143, 143, 128, 138, 150, 150, 143, 143, 60, 60, 143, 143, 128, 138, 150, 150, 143,
                143, 60, 60
            ]
        );
        assert_eq!(&write[47..52], &[100, 152, 140, 205, 0]);
        assert_eq!(
            &write[52..72],
            &[
                143, 143, 128, 138, 150, 150, 143, 143, 60, 60, 143, 143, 128, 138, 150, 150, 143,
                143, 60, 60
            ]
        );
        assert_eq!(
            &write[72..92],
            &[
                120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 120, 120, 120, 120, 120, 120, 120,
                120, 120, 0
            ]
        );
        assert_eq!(write[92], 0);
    }

    #[test]
    fn writes_the_a3040_reference_custom_equalizer_body() {
        let body = state_body(A3040_STATE, ModelDriver::A3040);
        let setting = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
        };
        let write = ModelDriver::A3040
            .equalizer_write_body(setting, &body)
            .expect("measured custom write");
        assert_eq!(&write[0..4], &[254, 254, 17, 0]);
        assert_eq!(
            &write[4..24],
            &[
                180, 120, 120, 120, 120, 120, 120, 60, 120, 120, 180, 120, 120, 120, 120, 120, 120,
                60, 120, 120
            ]
        );
        assert_eq!(&write[24..27], &[0, 1, 0]);
        assert_eq!(
            &write[72..92],
            &[
                128, 116, 121, 119, 121, 119, 124, 111, 120, 0, 128, 116, 121, 119, 121, 119, 124,
                111, 120, 0
            ]
        );
        assert_eq!(write[92], 0);
    }

    #[test]
    fn writes_the_a3035_present_hear_id_blocks_verbatim() {
        let volume = [143, 143, 128, 138, 150, 150, 143, 143, 60, 60];
        let custom = [200, 201, 202, 203, 204, 205, 206, 207, 208, 255];
        let mut body = state_body(A3035_STATE, ModelDriver::A3035);
        body[63] = 42;
        body[38..48].copy_from_slice(&volume);
        body[48..52].copy_from_slice(&[1, 2, 3, 4]);
        body[52] = 2;
        body[53..63].copy_from_slice(&custom);
        let write = ModelDriver::A3035
            .equalizer_write_body(A3035_REFERENCE_CURVE, &body)
            .expect("present hear-id blocks are echoed");
        assert_eq!(
            write,
            vec![
                0, 0, // preset
                42, 0, // favorite music genre
                120, 120, 120, 120, 120, 120, 120, 120, 120, 0, // requested curve
                255, 255, 0, // hear id disabled
                143, 143, 128, 138, 150, 150, 143, 143, 60, 60, // hear-id volume
                1, 2, 3, 4, // hear-id time
                2, // hear-id type
                200, 201, 202, 203, 204, 205, 206, 207, 208, 255, // custom hear-id curve
                120, 120, 120, 120, 120, 120, 120, 120, 120, 0, // dynamic range compression
                0, // unknown
            ]
        );
    }

    #[test]
    fn writes_the_a3040_present_hear_id_blocks_in_its_channel_layout() {
        let volume_channel_1 = [143, 143, 128, 138, 150, 150, 143, 143, 60, 60];
        let volume_channel_2 = [130, 131, 132, 133, 134, 135, 136, 137, 138, 139];
        let custom_channel_1 = [200, 201, 202, 203, 204, 205, 206, 207, 208, 255];
        let mut body = state_body(A3040_STATE, ModelDriver::A3040);
        body[133..135].copy_from_slice(&[42, 7]);
        body[78..88].copy_from_slice(&volume_channel_1);
        body[88..98].copy_from_slice(&volume_channel_2);
        body[98..102].copy_from_slice(&[1, 2, 3, 4]);
        body[102] = 1;
        body[103..113].copy_from_slice(&custom_channel_1);
        // The write repeats the first custom channel and ignores this slot.
        body[113..123].copy_from_slice(&[9, 8, 7, 6, 5, 4, 3, 2, 1, 0]);
        let setting = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
        };
        let write = ModelDriver::A3040
            .equalizer_write_body(setting, &body)
            .expect("present hear-id blocks are echoed");
        assert_eq!(
            write,
            vec![
                0, 0, // preset
                42, 7, // favorite music genre
                120, 120, 120, 120, 120, 120, 120, 120, 120, 0, // requested curve, channel 1
                120, 120, 120, 120, 120, 120, 120, 120, 120, 0, // requested curve repeated
                0, 1, // measured constant
                0, // hear id disabled
                143, 143, 128, 138, 150, 150, 143, 143, 60, 60, // hear-id volume channel 1
                130, 131, 132, 133, 134, 135, 136, 137, 138, 139, // hear-id volume channel 2
                1, 2, 3, 4, // hear-id time
                1, // hear-id type
                200, 201, 202, 203, 204, 205, 206, 207, 208, 255, // custom hear-id channel 1
                200, 201, 202, 203, 204, 205, 206, 207, 208, 255, // custom channel repeated
                120, 120, 120, 120, 120, 120, 120, 120, 120,
                0, // dynamic range compression, channel 1
                120, 120, 120, 120, 120, 120, 120, 120, 120,
                0, // dynamic range compression repeated
                0, // unknown
            ]
        );
    }

    #[test]
    fn encodes_an_absent_hear_id_block_as_nine_ff_bytes_and_a_zero_last_byte() {
        let absent = [255, 255, 255, 255, 255, 255, 255, 255, 255, 0];
        let mut body = state_body(A3035_STATE, ModelDriver::A3035);
        body[38..48].copy_from_slice(&[255, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        body[53..63].copy_from_slice(&[255, 9, 8, 7, 6, 5, 4, 3, 2, 1]);
        let write = ModelDriver::A3035
            .equalizer_write_body(A3035_REFERENCE_CURVE, &body)
            .expect("absent hear-id blocks are encoded");
        assert_eq!(write.len(), 53);
        assert_eq!(&write[17..27], &absent, "hear-id volume block");
        assert_eq!(&write[32..42], &absent, "custom hear-id block");

        let mut body = state_body(A3040_STATE, ModelDriver::A3040);
        body[78..88].copy_from_slice(&[255, 1, 2, 3, 4, 5, 6, 7, 8, 9]);
        body[88..98].copy_from_slice(&[130, 131, 132, 133, 134, 135, 136, 137, 138, 139]);
        body[103..113].copy_from_slice(&[255, 9, 8, 7, 6, 5, 4, 3, 2, 1]);
        let write = ModelDriver::A3040
            .equalizer_write_body(A3040_REFERENCE_CURVE, &body)
            .expect("absent hear-id blocks are encoded");
        assert_eq!(write.len(), 93);
        assert_eq!(
            &write[27..47],
            &[
                255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // channel 1 absent
                130, 131, 132, 133, 134, 135, 136, 137, 138, 139, // channel 2 present
            ]
        );
        assert_eq!(
            &write[52..72],
            &[
                255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // custom channel 1 absent
                255, 255, 255, 255, 255, 255, 255, 255, 255, 0, // absent channel repeated
            ]
        );
    }

    #[test]
    fn maps_unknown_hear_id_types_to_initial_for_both_models() {
        for (model, fixture, type_offset, write_type_offset, setting) in [
            (
                ModelDriver::A3035,
                A3035_STATE,
                52,
                31,
                A3035_REFERENCE_CURVE,
            ),
            (
                ModelDriver::A3040,
                A3040_STATE,
                102,
                51,
                A3040_REFERENCE_CURVE,
            ),
        ] {
            for byte in [0u8, 1, 2, 3, 0xfe, 0xff] {
                let body = edited_state(fixture, model, &[(type_offset, byte)]);
                let write = model
                    .equalizer_write_body(setting, &body)
                    .expect("a state with any hear-id type byte still writes");
                assert_eq!(
                    write[write_type_offset],
                    if byte <= 2 { byte } else { 0 },
                    "{model:?} hear-id type byte {byte:#04x}"
                );
            }
        }
    }

    #[test]
    fn reads_the_limiter_block_at_each_models_offsets_without_limit_range_checks() {
        for (model, fixture, limiter) in [
            (ModelDriver::A3035, A3035_STATE, A3035_LIMIT_HIGH_VOLUME),
            (ModelDriver::A3040, A3040_STATE, A3040_LIMIT_HIGH_VOLUME),
        ] {
            for db_limit in [0u8, 75, 100, 255] {
                let body = edited_state(
                    fixture,
                    model,
                    &[
                        (limiter.start, 1),
                        (limiter.start + 1, db_limit),
                        (limiter.start + 2, 2),
                    ],
                );
                assert_eq!(
                    decode_confirmed(model, &body).settings.limit_high_volume,
                    Some(LimitHighVolume {
                        enabled: true,
                        db_limit,
                        refresh_rate: VolumeLimitRefreshRate::OneMinute,
                    }),
                    "{model:?} limiter limit {db_limit}"
                );
            }
        }
    }

    #[test]
    fn rejects_a_state_that_ends_before_the_hear_id_or_limiter_blocks() {
        for (model, fixture) in [
            (ModelDriver::A3035, A3035_STATE),
            (ModelDriver::A3040, A3040_STATE),
        ] {
            let body = state_body(fixture, model);
            for length in [0, body.len() - 1] {
                assert_eq!(
                    model.decode_state(&body[..length]),
                    Err(ModelError::IncompleteState),
                    "{model:?} short state with {length} bytes"
                );
            }
        }
    }

    #[test]
    fn rejects_equalizer_writes_unless_the_state_has_the_exact_confirmed_layout() {
        for (model, fixture, setting) in [
            (ModelDriver::A3035, A3035_STATE, A3035_REFERENCE_CURVE),
            (ModelDriver::A3040, A3040_STATE, A3040_REFERENCE_CURVE),
        ] {
            let body = state_body(fixture, model);
            for length in [body.len() - 1, body.len() + 1] {
                let mut resized = body.clone();
                resized.resize(length, 0);
                assert_eq!(
                    model.equalizer_write_body(setting, &resized),
                    Err(ModelError::InvalidEqualizerWrite),
                    "{model:?} equalizer write accepted {length} state bytes"
                );
            }
        }
    }

    #[test]
    fn rejects_equalizer_writes_outside_the_shared_curve_range() {
        let body = state_body(A3035_STATE, ModelDriver::A3035);
        let mut setting = A3035_REFERENCE_CURVE;
        setting.volume_adjustments[0] = 135;
        assert_eq!(
            ModelDriver::A3035.equalizer_write_body(setting, &body),
            Err(ModelError::InvalidEqualizerWrite)
        );
        let short = &body[..94];
        assert_eq!(
            ModelDriver::A3035.equalizer_write_body(A3035_REFERENCE_CURVE, short),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    #[test]
    fn reads_auto_power_off_only_inside_the_model_table() {
        for (model, fixture, offset) in [
            (ModelDriver::A3035, A3035_STATE, A3035_AUTO_POWER_OFF.start),
            (ModelDriver::A3040, A3040_STATE, A3040_AUTO_POWER_OFF.start),
        ] {
            for duration in 0..=3 {
                let body = edited_state(fixture, model, &[(offset, 1), (offset + 1, duration)]);
                assert_eq!(
                    decode_confirmed(model, &body).auto_power_off,
                    Some(AutoPowerOff {
                        enabled: true,
                        duration,
                    }),
                    "{model:?} duration {duration}"
                );
            }
            let mut body = edited_state(fixture, model, &[(offset, 1)]);
            for duration in [4, u8::MAX] {
                body[offset + 1] = duration;
                assert_eq!(
                    decode_confirmed(model, &body).auto_power_off,
                    None,
                    "{model:?} accepted duration index {duration}"
                );
            }
            body[offset] = 2;
            body[offset + 1] = 1;
            assert_eq!(
                decode_confirmed(model, &body).auto_power_off,
                None,
                "{model:?} accepted an unknown enabled byte"
            );

            let unknown = edited_state(fixture, model, &[(offset, 1), (offset + 1, 4)]);
            assert_eq!(
                decode_confirmed(model, &unknown)
                    .auto_power_off_write(AutoPowerOffSetting::Disabled),
                Err(ModelError::InvalidAutoPowerOffWrite),
                "{model:?} encoded a disable from an unsupported index"
            );
        }
    }

    #[test]
    fn reads_the_button_configuration_states() {
        for (model, fixture, offset) in [
            (ModelDriver::A3035, A3035_STATE, A3035_BUTTON_CONFIGURATION),
            (ModelDriver::A3040, A3040_STATE, A3040_BUTTON_CONFIGURATION),
        ] {
            let disabled = edited_state(fixture, model, &[(offset, 0x0f)]);
            assert_eq!(
                decode_confirmed(model, &disabled)
                    .settings
                    .button_double_press,
                Some(DoublePressConfiguration::Disabled),
                "{model:?} explicit disable"
            );
            let action = edited_state(fixture, model, &[(offset, 7)]);
            assert_eq!(
                decode_confirmed(model, &action)
                    .settings
                    .button_double_press,
                Some(DoublePressConfiguration::Action(ButtonAction::BassUp)),
                "{model:?} known action"
            );
            let unknown = edited_state(fixture, model, &[(offset, 0xfe)]);
            assert_eq!(
                decode_confirmed(model, &unknown)
                    .settings
                    .button_double_press,
                None,
                "{model:?} unknown byte"
            );
        }
        // An unknown byte and an absent field both report no confirmed value,
        // which is distinct from the explicit disable.
        assert_eq!(
            openscl4_models::SettingsSnapshot::default().button_double_press,
            None
        );
    }

    /// Boolean settings flags decode only from the documented `0` and `1`
    /// bytes. Any other byte leaves the setting unavailable, so it can neither
    /// confirm an enable nor a disable.
    #[test]
    fn reads_boolean_settings_flags_only_from_documented_values() {
        type Reader = fn(&SettingsSnapshot) -> Option<bool>;
        let a3035_flags: &[(usize, Reader)] = &[
            (A3035_DUAL_CONNECTIONS, |settings| settings.dual_connections),
            (A3035_LDAC, |settings| settings.ldac),
            (A3035_AUTO_PLAY_PAUSE, |settings| settings.auto_play_pause),
            (A3035_BATTERY_ALERT, |settings| settings.battery_alert),
            (A3035_VOICE_PROMPT, |settings| settings.voice_prompt),
        ];
        let a3040_flags: &[(usize, Reader)] = &[
            (A3040_DUAL_CONNECTIONS, |settings| settings.dual_connections),
            (A3040_LDAC, |settings| settings.ldac),
            (A3040_VOICE_PROMPT, |settings| settings.voice_prompt),
            (A3040_LOW_BATTERY_PROMPT, |settings| {
                settings.low_battery_prompt
            }),
        ];
        for (model, fixture, flags, limiter) in [
            (
                ModelDriver::A3035,
                A3035_STATE,
                a3035_flags,
                A3035_LIMIT_HIGH_VOLUME.start,
            ),
            (
                ModelDriver::A3040,
                A3040_STATE,
                a3040_flags,
                A3040_LIMIT_HIGH_VOLUME.start,
            ),
        ] {
            for &(offset, read) in flags {
                for (byte, expected) in [(0u8, Some(false)), (1u8, Some(true)), (0xfe, None)] {
                    let body = edited_state(fixture, model, &[(offset, byte)]);
                    assert_eq!(
                        read(&decode_confirmed(model, &body).settings),
                        expected,
                        "{model:?} flag at body offset {offset} with byte {byte:#04x}"
                    );
                }
            }
            for (byte, expected) in [(0u8, Some(false)), (1u8, Some(true)), (0xfe, None)] {
                let body = edited_state(fixture, model, &[(limiter, byte)]);
                assert_eq!(
                    decode_confirmed(model, &body)
                        .settings
                        .limit_high_volume
                        .map(|limit| limit.enabled),
                    expected,
                    "{model:?} limiter enable at body offset {limiter} with byte {byte:#04x}"
                );
            }
        }
    }

    /// The limiter's refresh rate decodes only from the documented `0`, `1` and
    /// `2` wire values. Any other byte is not a rate, so it leaves the whole
    /// limiter unavailable instead of falling back to `RealTime` and proving a
    /// write the device never reported.
    #[test]
    fn reads_the_high_volume_refresh_rate_only_from_documented_values() {
        assert_eq!(
            VolumeLimitRefreshRate::decode(0),
            Some(VolumeLimitRefreshRate::RealTime)
        );
        assert_eq!(
            VolumeLimitRefreshRate::decode(1),
            Some(VolumeLimitRefreshRate::TenSeconds)
        );
        assert_eq!(
            VolumeLimitRefreshRate::decode(2),
            Some(VolumeLimitRefreshRate::OneMinute)
        );
        for unknown in [3, 0x7f, 0xfe, 0xff] {
            assert_eq!(
                VolumeLimitRefreshRate::decode(unknown),
                None,
                "unknown refresh rate {unknown:#04x}"
            );
        }

        for (model, fixture, limiter) in [
            (ModelDriver::A3035, A3035_STATE, A3035_LIMIT_HIGH_VOLUME),
            (ModelDriver::A3040, A3040_STATE, A3040_LIMIT_HIGH_VOLUME),
        ] {
            let refresh_offset = limiter.end - 1;
            for (byte, expected) in [
                (0u8, VolumeLimitRefreshRate::RealTime),
                (1u8, VolumeLimitRefreshRate::TenSeconds),
                (2u8, VolumeLimitRefreshRate::OneMinute),
            ] {
                let body = edited_state(fixture, model, &[(refresh_offset, byte)]);
                assert_eq!(
                    decode_confirmed(model, &body)
                        .settings
                        .limit_high_volume
                        .map(|limit| limit.refresh_rate),
                    Some(expected),
                    "{model:?} documented refresh rate {byte}"
                );
            }
            for unknown in [3u8, 0xfe] {
                let body = edited_state(fixture, model, &[(refresh_offset, unknown)]);
                assert_eq!(
                    decode_confirmed(model, &body).settings.limit_high_volume,
                    None,
                    "{model:?} unknown refresh rate {unknown:#04x}"
                );
            }
        }
    }

    #[test]
    fn writes_the_reference_auto_power_off_values() {
        let a3035 = ModelDriver::A3035
            .decode_confirmed_state(&state_body(A3035_STATE, ModelDriver::A3035))
            .expect("confirmed A3035 state");
        let disabled = a3035
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("supported disable");
        assert_eq!(disabled.body(), [0, 2]);
        assert_eq!(
            disabled.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 2,
            }
        );
        let enabled = a3035
            .auto_power_off_write(AutoPowerOffSetting::Enabled(3))
            .expect("supported enable");
        assert_eq!(enabled.body(), [1, 3]);
        assert_eq!(
            enabled.expected(),
            AutoPowerOff {
                enabled: true,
                duration: 3,
            }
        );
        assert_eq!(
            a3035.auto_power_off_write(AutoPowerOffSetting::Enabled(4)),
            Err(ModelError::InvalidAutoPowerOffWrite)
        );

        let a3040 = ModelDriver::A3040
            .decode_confirmed_state(&state_body(A3040_STATE, ModelDriver::A3040))
            .expect("confirmed A3040 state");
        let disabled = a3040
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("supported disable");
        assert_eq!(disabled.body(), [0, 0]);
        let enabled = a3040
            .auto_power_off_write(AutoPowerOffSetting::Enabled(2))
            .expect("supported enable");
        assert_eq!(enabled.body(), [1, 2]);
    }

    #[test]
    fn model_capabilities_cover_the_transferred_settings() {
        let a3035 = ModelDriver::A3035.capabilities();
        assert!(a3035.ambient_sound_mode_write);
        assert!(a3035.equalizer_write);
        assert!(a3035.auto_power_off_write);
        assert!(a3035.button_configuration_write);
        assert!(a3035.button_double_press_write);
        assert!(a3035.ambient_sound_mode_cycle_write);
        assert!(a3035.limit_high_volume_write);
        assert!(a3035.dual_connections_write);
        assert!(a3035.dual_connections_peer_read);
        assert!(a3035.dual_connections_peer_forget);
        assert!(a3035.ldac_write);
        assert!(a3035.auto_play_pause_write);
        assert!(a3035.battery_alert_write);
        assert!(a3035.voice_prompt_write);
        assert!(!a3035.low_battery_prompt_write);
        assert!(!a3035.positioned_sound_mode_write);
        assert!(!a3035.gaming_mode_write);

        let a3040 = ModelDriver::A3040.capabilities();
        assert!(a3040.low_battery_prompt_write);
        assert!(!a3040.auto_play_pause_write);
        assert!(!a3040.battery_alert_write);
        assert_eq!(ModelDriver::A3035.equalizer_bands(), 10);
        assert_eq!(ModelDriver::A3040.equalizer_bands(), 10);
        assert_eq!(
            registry::by_code("A3035").map(ModelDriver::code),
            Some("A3035")
        );
        assert_eq!(
            registry::by_code("A3040").map(ModelDriver::code),
            Some("A3040")
        );
        // The integration registry keeps every ported model of both waves.
        assert_eq!(registry::DRIVERS.len(), 40);
    }

    #[test]
    fn reads_the_dual_connections_peer_pages_without_publishing_identifiers() {
        for model in [ModelDriver::A3035, ModelDriver::A3040] {
            let page_1 = model
                .decode_dual_connections_page(frame_body(PEERS_PAGE_1))
                .expect("first reference peer page");
            let page_2 = model
                .decode_dual_connections_page(frame_body(PEERS_PAGE_2))
                .expect("second reference peer page");
            assert_eq!((page_1.total(), page_1.index()), (2, 1));
            assert_eq!((page_2.total(), page_2.index()), (2, 2));
            assert_eq!(flags(&page_1), vec![true]);
            assert_eq!(flags(&page_2), vec![true]);

            let list = DualConnectionsPeers::from_pages(vec![page_1.clone(), page_2.clone()]);
            assert_eq!(list.len(), 2);
            assert_eq!(flags_of_list(&list), vec![true, true]);
            let without = list.without(1).expect("a supported removal");
            assert_eq!(without.len(), 1);
            assert_eq!(flags_of_list(&without), vec![true]);
            assert_eq!(list.without(2), None);
            // Both peers report the same connection flag, so only the retained
            // identifiers distinguish the lists: removing peer two leaves a
            // value unequal to the list holding peer one.
            assert_ne!(without, list.without(0).expect("the other removal"));

            // The raw address accessor is an internal frame-body seam compiled
            // only with the feature the session crate enables.
            #[cfg(feature = "peer-frame-internals")]
            {
                let first = list.peer_id(0).expect("first identity");
                let second = list.peer_id(1).expect("second identity");
                assert_eq!(
                    list.peer_command_body(first)
                        .map(PeerCommandBody::into_frame_body),
                    Ok(PEER_ADDRESSES[0])
                );
                assert_eq!(
                    list.peer_command_body(second)
                        .map(PeerCommandBody::into_frame_body),
                    Ok(PEER_ADDRESSES[1])
                );
                // An identity the list does not remember is not addressable.
                let kept = without.peer_id(0).expect("the kept identity");
                assert_eq!(without.slot_of(kept), Some(0));
                assert_eq!(without.slot_of(second), None);
            }

            // The parser keeps addresses only inside the opaque values: neither
            // the published peers nor any Debug form carries an identifier.
            for rendered in [
                format!("{page_1:?}"),
                format!("{page_2:?}"),
                format!("{list:?}"),
                format!("{:?}", list.peers()),
                format!("{without:?}"),
            ] {
                assert_peer_identifiers_absent(&rendered);
            }
        }

        let after_forget = decode_dual_connections_page(frame_body(PEERS_AFTER_FORGET))
            .expect("reference page after the forgotten peer");
        assert_eq!((after_forget.total(), after_forget.index()), (1, 1));
        assert_eq!(flags(&after_forget), vec![true]);

        assert_eq!(
            ModelDriver::A3949.decode_dual_connections_page(frame_body(PEERS_PAGE_1)),
            Err(ModelError::InvalidDualConnectionsPage),
            "a model without the legacy dual-connections module reads no peer list"
        );
    }

    /// The published connection flags of one page.
    fn flags(page: &openscl4_models::DualConnectionsPage) -> Vec<bool> {
        page.peers().iter().map(|peer| peer.connected).collect()
    }

    /// The published connection flags of one reassembled list.
    fn flags_of_list(list: &DualConnectionsPeers) -> Vec<bool> {
        list.peers().iter().map(|peer| peer.connected).collect()
    }

    /// The six address bytes are released only as the outbound `0B 83` command
    /// body, and only with the `peer-frame-internals` feature the session crate
    /// enables. The hook is a build-wide integration seam, not a privacy
    /// barrier: feature unification also compiles it for a crate that depends
    /// on both models and session. No published peer value or `Debug` form
    /// formats the bytes, so a future field that carried an address would fail
    /// here.
    #[cfg(feature = "peer-frame-internals")]
    #[test]
    fn releases_a_peer_address_only_as_the_peer_command_body() {
        let page = ModelDriver::A3035
            .decode_dual_connections_page(frame_body(PEERS_PAGE_1))
            .expect("first reference peer page");
        let list = DualConnectionsPeers::from_pages(vec![
            page.clone(),
            ModelDriver::A3035
                .decode_dual_connections_page(frame_body(PEERS_PAGE_2))
                .expect("second reference peer page"),
        ]);

        // The documented frame-body accessor is the only release path.
        let first = list.peer_id(0).expect("first identity");
        let second = list.peer_id(1).expect("second identity");
        assert_eq!(
            list.peer_command_body(first)
                .map(PeerCommandBody::into_frame_body),
            Ok(PEER_ADDRESSES[0])
        );
        assert_eq!(
            list.peer_command_body(second)
                .map(PeerCommandBody::into_frame_body),
            Ok(PEER_ADDRESSES[1])
        );
        let forgotten = list.without(0).expect("a supported removal");
        assert_eq!(
            forgotten.peer_command_body(first).err(),
            Some(ModelError::InvalidDualConnectionsPeer)
        );

        // Every other public form is exact, so adding an address field to a
        // published value or a Debug implementation fails the comparison. The
        // identity itself prints no address bytes.
        assert_eq!(
            format!("{page:?}"),
            "DualConnectionsPage { total: 2, index: 1, peers: [DualConnectionsPeer { id: <redacted-peer-id>, connected: true }] }"
        );
        assert_eq!(
            format!("{list:?}"),
            "DualConnectionsPeers { peers: [DualConnectionsPeer { id: <redacted-peer-id>, connected: true }, DualConnectionsPeer { id: <redacted-peer-id>, connected: true }] }"
        );
        assert_eq!(
            format!("{:?}", list.peers()),
            "[DualConnectionsPeer { id: <redacted-peer-id>, connected: true }, DualConnectionsPeer { id: <redacted-peer-id>, connected: true }]"
        );
        let without = list.without(1).expect("a supported removal");
        assert_eq!(
            format!("{without:?}"),
            "DualConnectionsPeers { peers: [DualConnectionsPeer { id: <redacted-peer-id>, connected: true }] }"
        );
        for rendered in [
            format!("{page:?}"),
            format!("{list:?}"),
            format!("{:?}", list.peers()),
            format!("{without:?}"),
        ] {
            assert_peer_identifiers_absent(&rendered);
        }
    }

    /// Asserts no fixture peer address appears in hex or decimal and no name is
    /// formatted.
    fn assert_peer_identifiers_absent(text: &str) {
        let lower = text.to_ascii_lowercase();
        for address in PEER_ADDRESSES {
            let hex: String = address.iter().map(|byte| format!("{byte:02x}")).collect();
            assert!(!lower.contains(&hex), "peer address leaked: {text}");
            let decimal = address.map(|byte| byte.to_string()).join(",");
            assert!(!lower.contains(&decimal), "peer address leaked: {text}");
        }
        for name in PEER_NAMES {
            assert!(
                !lower.contains(&name.to_ascii_lowercase()),
                "peer name leaked: {text}"
            );
        }
    }

    #[test]
    fn decodes_a_disconnected_peer_and_an_empty_page() {
        let mut page = vec![1, 1, 0x28, 0x00, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55];
        page.extend_from_slice(b"Disconnected");
        let decoded = decode_dual_connections_page(&page).expect("disconnected peer page");
        assert_eq!(
            decoded
                .peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![false]
        );
        let empty = decode_dual_connections_page(&[1, 1]).expect("empty peer list page");
        assert!(empty.is_empty());
        assert!(empty.peers().is_empty());
    }

    #[test]
    fn rejects_pages_that_do_not_follow_the_container_layout() {
        let valid_record = [
            0x28, 0x01, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55, b'N', b'a', b'm', b'e', 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        assert_eq!(valid_record.len(), 40);
        for body in [
            vec![],
            vec![1],
            vec![0, 1],
            vec![1, 0],
            vec![1, 2],
            // A record length that cannot cover the header.
            vec![1, 1, 0x07, 0x01, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
            // A truncated record header.
            vec![1, 1, 0x28, 0x01, 0x02, 0x11],
            // An unknown connection flag.
            vec![1, 1, 0x28, 0x02, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55],
        ] {
            assert_eq!(
                decode_dual_connections_page(&body),
                Err(ModelError::InvalidDualConnectionsPage),
                "{body:?}"
            );
        }

        // A trailing record whose own length byte is honest decodes; a second
        // record after it that starts inside an unknown layout is rejected.
        let mut body = vec![1, 1];
        body.extend_from_slice(&valid_record);
        assert_eq!(
            decode_dual_connections_page(&body).map(|page| page.len()),
            Ok(1)
        );
        body.extend_from_slice(&[0x28, 0x01]);
        assert_eq!(
            decode_dual_connections_page(&body),
            Err(ModelError::InvalidDualConnectionsPage)
        );
    }

    #[test]
    fn clamps_a_final_record_whose_padding_is_shorter_than_its_length_byte() {
        // Real devices send a final record padded short of the 32-byte name
        // field; the legacy parser clamps it instead of losing the whole page.
        let mut body = vec![1, 1, 0x28, 0x01, 0x02, 0x11, 0x22, 0x33, 0x44, 0x55];
        body.extend_from_slice(b"Short");
        let page = decode_dual_connections_page(&body).expect("clamped final record");
        assert_eq!(flags(&page), vec![true]);
    }

    fn frame_body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x0b, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    fn confirmed(model: ModelDriver, fixture: &[u8]) -> openscl4_models::DeviceState {
        model
            .decode_confirmed_state(&state_body(fixture, model))
            .expect("confirmed reference state")
    }

    /// Copies the reference body and applies edits at the documented offsets.
    fn edited_state(fixture: &[u8], model: ModelDriver, edits: &[(usize, u8)]) -> Vec<u8> {
        let mut body = state_body(fixture, model);
        for (offset, value) in edits {
            body[*offset] = *value;
        }
        body
    }

    fn decode_confirmed(model: ModelDriver, body: &[u8]) -> openscl4_models::DeviceState {
        model
            .decode_confirmed_state(body)
            .expect("confirmed reference state")
    }

    /// One complete inbound frame is nine header bytes, the body, and a checksum.
    fn state_body(fixture: &[u8], model: ModelDriver) -> Vec<u8> {
        assert_eq!(fixture[5..7], model.state_command());
        fixture[9..fixture.len() - 1].to_vec()
    }
}
