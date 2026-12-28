//! Measured layout and write formats of the Liberty 4 NC and P40i.

#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3947_EQUALIZER_BANDS, A3947_EQUALIZER_PRESET, A3947_GAMING_MODE,
        A3947_GAMING_MODE_COMMAND, A3947_SOUND_MODE_FIELDS, A3955_AMBIENT_SOUND_MODE_CYCLE,
        A3955_EQUALIZER_BANDS, A3955_EQUALIZER_PRESET, A3955_SOUND_MODE_FIELDS,
        AUTO_POWER_OFF_DURATION_COUNT, AmbientSoundModeCycle, AmbientSoundModeCycleState,
        AutoPowerOff, EqualizerRightChannel, EqualizerSetting, ExtendedSoundModeSetting,
        GAMING_MODE_COMMAND, IMMERSIVE_EXPERIENCE_COMMAND, ImmersiveExperience, ModelDriver,
        ModelError, SoundMode, TransparencyMode, registry,
    };

    /// The masked `01 01` state responses from `core/data`. Each fixture is a
    /// complete frame: a nine-byte header, the body and a checksum.
    const A3947_STATE: &[u8] = include_bytes!("../../../data/a3947-pilot-state.bin");
    const A3955_STATE: &[u8] = include_bytes!("../../../data/a3955-pilot-state.bin");
    /// The measured write bodies from the legacy equalizer golden tests.
    const A3947_EQ_WRITE: &[u8] = include_bytes!("../../../data/a3947-eq-write.bin");
    const A3955_EQ_WRITE: &[u8] = include_bytes!("../../../data/a3955-eq-write.bin");

    const A3947_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [0, 1, 2, 3, 4, 5, 6, 7, 0, 0],
    };
    const A3955_CURVE: EqualizerSetting = EqualizerSetting {
        preset_id: 0xfefe,
        volume_adjustments: [60, -60, 60, -60, 60, -60, 60, -60, 0, 0],
    };

    fn body(frame: &[u8]) -> &[u8] {
        assert_eq!(frame[5..7], [0x01, 0x01]);
        &frame[9..frame.len() - 1]
    }

    #[test]
    fn identifies_both_models_from_the_measured_state() {
        assert_eq!(body(A3947_STATE).len(), 159);
        assert_eq!(body(A3955_STATE).len(), 155);
        assert_eq!(
            registry::identify_state(body(A3947_STATE)),
            Ok(ModelDriver::A3947)
        );
        assert_eq!(
            registry::identify_state(body(A3955_STATE)),
            Ok(ModelDriver::A3955)
        );
        assert_eq!(registry::by_code("A3947"), Some(ModelDriver::A3947));
        assert_eq!(registry::by_code("A3955"), Some(ModelDriver::A3955));
        assert_eq!(registry::DRIVERS.len(), 40);
    }

    #[test]
    fn reads_the_measured_liberty_state() {
        let model = ModelDriver::A3947;
        let state = model
            .decode_confirmed_state(body(A3947_STATE))
            .expect("measured Liberty 4 NC state");
        assert_eq!(state.model, model);
        assert_eq!(state.battery.left, Some(40));
        assert_eq!(state.battery.right, Some(80));
        assert_eq!(state.battery.case, Some(40));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("05.88".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|version| version.to_string()),
            Some("05.88".to_owned())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        // The measured state reports only the first channel; the second channel
        // block is the absent marker, so it is unknown rather than a flat curve.
        assert_eq!(state.equalizer_left, state.equalizer);
        assert_eq!(state.equalizer_right, None);
        assert_eq!(state.tws_connected, Some(true));
        assert!(state.equalizer_write_available());
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );
    }

    #[test]
    fn reads_the_measured_p40i_state() {
        let model = ModelDriver::A3955;
        let state = model
            .decode_confirmed_state(body(A3955_STATE))
            .expect("measured P40i state");
        assert_eq!(state.model, model);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(60));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("01.61".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|version| version.to_string()),
            Some("01.61".to_owned())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.gaming_mode, None);
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 8,
                volume_adjustments: [30, 20, -20, 20, 10, 20, 30, 30, 0, -120],
            })
        );
        // The measured state reports only the first channel; the second channel
        // block is the absent marker, so it is unknown rather than a flat curve.
        assert_eq!(state.equalizer_left, state.equalizer);
        assert_eq!(state.equalizer_right, None);
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
    }

    #[test]
    fn rejects_a_state_whose_serial_names_another_registered_model() {
        let mut contradictory = body(A3947_STATE).to_vec();
        contradictory[16..32].copy_from_slice(b"3955TEST00000000");
        assert!(
            ModelDriver::A3947
                .decode_confirmed_state(&contradictory)
                .is_none()
        );
        assert_eq!(
            registry::identify_state(&contradictory),
            Err(ModelError::UnknownModel)
        );

        let mut unknown = body(A3955_STATE).to_vec();
        unknown[16..32].copy_from_slice(b"9999UNKNOWN00000");
        assert_eq!(
            registry::identify_state(&unknown),
            Err(ModelError::UnknownModel)
        );
    }

    #[test]
    fn admits_only_the_measured_state_lengths() {
        for (model, frame) in [
            (ModelDriver::A3947, A3947_STATE),
            (ModelDriver::A3955, A3955_STATE),
        ] {
            let state = body(frame);
            assert!(model.decode_confirmed_state(state).is_some());
            for length in [state.len() - 1, state.len() + 1] {
                let mut resized = state.to_vec();
                resized.resize(length, 0);
                assert!(
                    model.decode_confirmed_state(&resized).is_none(),
                    "{model:?} accepted a {length}-byte body"
                );
            }
        }
        assert_eq!(
            ModelDriver::A3955.decode_state(&[0; 142]),
            Err(ModelError::IncompleteState)
        );
    }

    /// Regression: the review found that the published fixtures dropped the tail
    /// the legacy parser tolerates, so the real measured responses (159 bytes for
    /// A3947, 155 for A3955) were rejected while a synthetic shortened body was
    /// admitted. The confirmed layout now follows the complete measured frames.
    #[test]
    fn admits_the_full_measured_layout_and_rejects_an_appended_tail() {
        for (model, frame) in [
            (ModelDriver::A3947, A3947_STATE),
            (ModelDriver::A3955, A3955_STATE),
        ] {
            let state = body(frame);
            assert!(
                model.decode_confirmed_state(state).is_some(),
                "{model:?} rejected its complete measured response"
            );
            // The parsed prefix alone is not a response the device was measured
            // to send, so it must not be admitted as the measured layout.
            assert!(
                model
                    .decode_confirmed_state(&state[..state.len() - 1])
                    .is_none(),
                "{model:?} admitted a response that drops the measured tail"
            );
            // An unverified extra tail must stay read-only.
            let mut extended = state.to_vec();
            extended.push(0xff);
            assert!(
                model.decode_confirmed_state(&extended).is_none(),
                "{model:?} admitted an unverified extra tail"
            );
        }
    }

    #[test]
    fn writes_the_measured_extended_sound_mode_bodies() {
        let liberty = ModelDriver::A3947
            .decode_confirmed_state(body(A3947_STATE))
            .expect("measured Liberty 4 NC state");
        // The legacy `set_sound_mode_normal` golden body changes only the mode byte.
        assert_eq!(
            liberty.extended_sound_mode_write(SoundMode::Normal),
            Ok([0x02, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03])
        );
        assert_eq!(
            liberty.extended_sound_mode_write(SoundMode::NoiseCanceling),
            Ok([0x00, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03])
        );
        assert_eq!(
            liberty.extended_sound_mode_write(SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );
        assert_eq!(
            liberty.ambient_sound_mode_write(SoundMode::Normal),
            Err(ModelError::InvalidSoundModeWrite)
        );

        let p40i = ModelDriver::A3955
            .decode_confirmed_state(body(A3955_STATE))
            .expect("measured P40i state");
        assert_eq!(
            p40i.extended_sound_mode_write(SoundMode::Transparency),
            Ok([0x01, 0x51, 0x01, 0x02, 0x01, 0xff, 0x01])
        );
        assert_eq!(
            p40i.extended_sound_mode_write(SoundMode::Normal),
            Ok([0x02, 0x51, 0x01, 0x02, 0x01, 0xff, 0x01])
        );
        assert_eq!(
            p40i.extended_sound_mode_write(SoundMode::NoiseCanceling),
            Ok([0x00, 0x51, 0x01, 0x02, 0x01, 0xff, 0x01])
        );
    }

    #[test]
    fn rejects_a_state_with_an_unrecognized_ambient_mode() {
        for (frame, fields) in [
            (A3947_STATE, A3947_SOUND_MODE_FIELDS),
            (A3955_STATE, A3955_SOUND_MODE_FIELDS),
        ] {
            let mut malformed = body(frame).to_vec();
            malformed[fields.start] = 0x03;
            assert_eq!(
                ModelDriver::decode_state(
                    registry::identify_state(&malformed).expect("model by length"),
                    &malformed
                ),
                Err(ModelError::UnknownSoundMode)
            );
        }
    }

    /// §7: an unrecognized sub-mode byte is unknown (`None`), never a coerced
    /// known default, and it cannot satisfy a migration requirement.
    #[test]
    fn unknown_extended_submode_bytes_are_none_and_refuse_writes() {
        let mut malformed = body(A3947_STATE).to_vec();
        malformed[A3947_SOUND_MODE_FIELDS.start + 2] = 0x02;
        let state = ModelDriver::A3947
            .decode_confirmed_state(&malformed)
            .expect("the other measured fields still decode");
        assert_eq!(
            state
                .extended_sound_modes
                .expect("extended fields")
                .transparency_mode,
            None
        );
        assert!(
            !state.extended_submode_matches(ExtendedSoundModeSetting::Transparency(
                TransparencyMode::FullyTransparent
            ))
        );

        let mut malformed = body(A3955_STATE).to_vec();
        malformed[A3955_SOUND_MODE_FIELDS.start + 3] = 0x03;
        let state = ModelDriver::A3955
            .decode_confirmed_state(&malformed)
            .expect("the other measured fields still decode");
        assert_eq!(
            state
                .extended_sound_modes
                .expect("extended fields")
                .noise_canceling_mode,
            None
        );
        assert_eq!(
            state.extended_submode_write(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Err(ModelError::UnknownSoundModeField("noise canceling mode"))
        );
    }

    #[test]
    fn writes_the_measured_equalizer_bodies() {
        let liberty = ModelDriver::A3947
            .decode_confirmed_state(body(A3947_STATE))
            .expect("measured Liberty 4 NC state");
        assert_eq!(
            liberty
                .model
                .equalizer_write_body(A3947_CURVE, body(A3947_STATE))
                .expect("measured Liberty 4 NC equalizer write"),
            A3947_EQ_WRITE
        );

        let p40i = ModelDriver::A3955
            .decode_confirmed_state(body(A3955_STATE))
            .expect("measured P40i state");
        assert_eq!(
            p40i.model
                .equalizer_write_body(A3955_CURVE, body(A3955_STATE))
                .expect("measured P40i equalizer write"),
            A3955_EQ_WRITE
        );
        assert_eq!(A3947_EQ_WRITE.len(), 93);
        assert_eq!(A3955_EQ_WRITE.len(), 93);
    }

    #[test]
    fn equalizer_write_requires_both_earbuds_connected() {
        for (frame, curve) in [(A3947_STATE, A3947_CURVE), (A3955_STATE, A3955_CURVE)] {
            let mut disconnected = body(frame).to_vec();
            // The measured TWS status is the second state byte.
            disconnected[1] = 0;
            let model = registry::identify_state(&disconnected).expect("model by length");
            let state = model
                .decode_confirmed_state(&disconnected)
                .expect("the layout is still confirmed");
            assert_eq!(state.tws_connected, Some(false));
            assert!(!state.equalizer_write_available());
            assert_eq!(
                model.equalizer_write_body(curve, &disconnected),
                Err(ModelError::InvalidEqualizerWrite)
            );
        }
    }

    /// The measured states report only the first equalizer channel: their
    /// second block starts with the absent marker (`FF`). A derived state that
    /// patches only the first channel still reports no second channel, and a
    /// second channel decodes only when its block carries the requested curve.
    #[test]
    fn the_second_equalizer_channel_decodes_only_from_its_block() {
        for (frame, model, write, preset, bands, curve) in [
            (
                A3947_STATE,
                ModelDriver::A3947,
                A3947_EQ_WRITE,
                A3947_EQUALIZER_PRESET,
                A3947_EQUALIZER_BANDS,
                A3947_CURVE,
            ),
            (
                A3955_STATE,
                ModelDriver::A3955,
                A3955_EQ_WRITE,
                A3955_EQUALIZER_PRESET,
                A3955_EQUALIZER_BANDS,
                A3955_CURVE,
            ),
        ] {
            let state = model
                .decode_confirmed_state(body(frame))
                .expect("measured state");
            assert!(
                !(state.equalizer_left == Some(curve) && state.equalizer_right == Some(curve)),
                "{model:?} decoded both channels from the measured state"
            );

            // Patching only the first channel keeps the second block absent.
            let mut first_channel = body(frame).to_vec();
            first_channel[preset].copy_from_slice(&write[0..2]);
            first_channel[bands.start..bands.start + 10].copy_from_slice(&write[4..14]);
            let state = model
                .decode_confirmed_state(&first_channel)
                .expect("derived state");
            assert_eq!(state.equalizer_left, Some(curve), "{model:?}");
            assert!(
                !(state.equalizer_left == Some(curve) && state.equalizer_right == Some(curve)),
                "{model:?} decoded a second channel after a first-channel patch"
            );

            // A present second block decodes the requested curve.
            let mut both_channels = first_channel;
            both_channels[bands.start + 10..bands.end].copy_from_slice(&write[14..24]);
            let state = model
                .decode_confirmed_state(&both_channels)
                .expect("derived state");
            assert_eq!(state.equalizer_right, Some(curve), "{model:?}");
            assert!(
                state.equalizer_left == Some(curve) && state.equalizer_right == Some(curve),
                "{model:?}"
            );
        }
    }

    /// Regression: A3947 and A3955 stay in `Optional` as a deliberate
    /// extension of the #506 exception list. Their measured states report the
    /// second block as the absent marker (`FF`), so a fresh read-back cannot
    /// confirm the right channel for them. The whole optional set is pinned so
    /// a future change to the category list fails here explicitly.
    #[test]
    fn a3947_and_a3955_keep_the_optional_right_channel_contract() {
        for model in [ModelDriver::A3947, ModelDriver::A3955] {
            assert_eq!(
                model.equalizer_right_channel(),
                EqualizerRightChannel::Optional,
                "{model:?}"
            );
        }
        let optional: Vec<ModelDriver> = registry::DRIVERS
            .into_iter()
            .filter(|model| model.equalizer_right_channel() == EqualizerRightChannel::Optional)
            .collect();
        assert_eq!(
            optional,
            vec![
                ModelDriver::A3936,
                ModelDriver::A3947,
                ModelDriver::A3952,
                ModelDriver::A3953,
                ModelDriver::A3954,
                ModelDriver::A3955,
                ModelDriver::A3957,
                ModelDriver::A3968,
                ModelDriver::D1202,
                ModelDriver::D1202C,
            ]
        );
    }

    /// §7: an unrecognized status byte is unknown, not a confirmed `false`.
    #[test]
    fn unrecognized_tws_and_gaming_bytes_are_unknown() {
        let mut unknown_tws = body(A3947_STATE).to_vec();
        unknown_tws[1] = 0x02;
        let state = ModelDriver::A3947
            .decode_confirmed_state(&unknown_tws)
            .expect("confirmed layout");
        assert_eq!(state.tws_connected, None);
        assert!(!state.equalizer_write_available());

        let mut unknown_gaming = body(A3947_STATE).to_vec();
        unknown_gaming[A3947_GAMING_MODE] = 0x02;
        let state = ModelDriver::A3947
            .decode_confirmed_state(&unknown_gaming)
            .expect("confirmed layout");
        assert_eq!(state.gaming_mode, None);
        assert_eq!(
            state.gaming_mode_write(true),
            Err(ModelError::InvalidGamingModeWrite)
        );

        let mut p40i_unknown_tws = body(A3955_STATE).to_vec();
        p40i_unknown_tws[1] = 0x02;
        let state = ModelDriver::A3955
            .decode_confirmed_state(&p40i_unknown_tws)
            .expect("confirmed layout");
        assert_eq!(state.tws_connected, None);
        assert!(!state.equalizer_write_available());
    }

    #[test]
    fn gaming_mode_uses_the_liberty_write_command() {
        assert_eq!(A3947_GAMING_MODE_COMMAND, [0x10, 0x85]);
        assert_eq!(
            ModelDriver::A3947.gaming_mode_command(),
            A3947_GAMING_MODE_COMMAND
        );
        assert_eq!(
            ModelDriver::A3949.gaming_mode_command(),
            GAMING_MODE_COMMAND
        );
        assert_eq!(
            ModelDriver::A3955.gaming_mode_command(),
            GAMING_MODE_COMMAND
        );
        assert_eq!(A3955_SOUND_MODE_FIELDS.len(), 7);
        assert_eq!(A3947_SOUND_MODE_FIELDS.len(), 7);
        assert_eq!(A3947_GAMING_MODE, 143);
        assert_eq!(A3947_EQUALIZER_PRESET, 37..39);
        assert_eq!(A3947_EQUALIZER_BANDS, 39..59);
        assert_eq!(A3955_EQUALIZER_PRESET, 38..40);
        assert_eq!(A3955_EQUALIZER_BANDS, 40..60);
        assert_eq!(AUTO_POWER_OFF_DURATION_COUNT, 4);

        let state = ModelDriver::A3947
            .decode_confirmed_state(body(A3947_STATE))
            .expect("measured Liberty 4 NC state");
        assert_eq!(state.gaming_mode_write(true), Ok([1]));
        assert_eq!(state.gaming_mode_write(false), Ok([0]));
        assert_eq!(
            ModelDriver::A3955
                .decode_confirmed_state(body(A3955_STATE))
                .expect("measured P40i state")
                .gaming_mode_write(true),
            Err(ModelError::InvalidGamingModeWrite)
        );
    }

    #[test]
    fn immersive_experience_is_write_only_on_the_p40i() {
        assert_eq!(IMMERSIVE_EXPERIENCE_COMMAND, [0x12, 0x81]);
        assert_eq!(ImmersiveExperience::Disabled.wire(), 0);
        assert_eq!(ImmersiveExperience::GamingMode.wire(), 1);
        assert_eq!(ImmersiveExperience::MovieMode.wire(), 2);
        let p40i = ModelDriver::A3955
            .decode_confirmed_state(body(A3955_STATE))
            .expect("measured P40i state");
        assert_eq!(
            p40i.immersive_experience_write(ImmersiveExperience::MovieMode),
            Ok([2])
        );
        let liberty = ModelDriver::A3947
            .decode_confirmed_state(body(A3947_STATE))
            .expect("measured Liberty 4 NC state");
        assert_eq!(
            liberty.immersive_experience_write(ImmersiveExperience::MovieMode),
            Err(ModelError::InvalidImmersiveExperienceWrite)
        );
    }

    #[test]
    fn equalizer_capability_is_limited_to_the_measured_models() {
        let curve = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        for model in [
            ModelDriver::A3028,
            ModelDriver::A3029,
            ModelDriver::A3062,
            ModelDriver::A3947,
            ModelDriver::A3955,
        ] {
            assert!(model.equalizer_is_writable(curve), "{model:?}");
        }
        let a3949 = ModelDriver::A3949;
        assert!(!a3949.equalizer_is_writable(curve), "{a3949:?}");
        assert_eq!(
            a3949.equalizer_write_body(curve, &[0; 158]),
            Err(ModelError::InvalidEqualizerWrite)
        );
        let out_of_range = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [135, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        assert!(!ModelDriver::A3947.equalizer_is_writable(out_of_range));
        // The A3954 gained a measured equalizer write in the integration branch.
        assert!(ModelDriver::A3954.equalizer_is_writable(curve));
    }

    #[test]
    fn reads_the_residual_flags_and_limiter_of_both_models() {
        let liberty = ModelDriver::A3947
            .decode_confirmed_state(body(A3947_STATE))
            .expect("measured Liberty 4 NC state");
        assert_eq!(liberty.touch_tone, Some(true));
        assert_eq!(liberty.sound_leak_compensation, Some(true));
        assert_eq!(liberty.touch_lock, Some(true));
        assert_eq!(liberty.surround_sound, Some(false));
        assert_eq!(liberty.settings.auto_play_pause, Some(false));
        assert_eq!(liberty.settings.wearing_tone, Some(false));
        assert_eq!(liberty.settings.low_battery_prompt, Some(true));
        assert_eq!(
            liberty.settings.limit_high_volume,
            Some(openscl4_models::LimitHighVolume {
                enabled: true,
                db_limit: 80,
                refresh_rate: openscl4_models::VolumeLimitRefreshRate::TenSeconds,
            })
        );

        let p40i = ModelDriver::A3955
            .decode_confirmed_state(body(A3955_STATE))
            .expect("measured P40i state");
        assert_eq!(p40i.touch_tone, Some(false));
        assert_eq!(p40i.dual_connections, Some(true));
        assert_eq!(p40i.settings.low_battery_prompt, Some(true));
        assert_eq!(
            p40i.settings.limit_high_volume,
            Some(openscl4_models::LimitHighVolume {
                enabled: true,
                db_limit: 95,
                refresh_rate: openscl4_models::VolumeLimitRefreshRate::RealTime,
            })
        );
        assert!(p40i.surround_sound.is_none());
        assert!(p40i.touch_lock.is_none());
    }

    #[test]
    fn reads_and_writes_the_p40i_ambient_sound_mode_cycle() {
        let model = ModelDriver::A3955;
        let measured = body(A3955_STATE);
        assert_eq!(A3955_AMBIENT_SOUND_MODE_CYCLE, 118);
        // The measured cycle byte keeps the three mode flags in bits 0-2. Its
        // reserved upper bits are outside the transferred setting: the legacy
        // `AmbientSoundModeCycle` structure reads only the three low bits.
        assert_eq!(measured[A3955_AMBIENT_SOUND_MODE_CYCLE], 0x35);
        let state = model
            .decode_confirmed_state(measured)
            .expect("measured P40i state");
        assert_eq!(
            state.ambient_sound_mode_cycle,
            Some(AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            }))
        );
        assert!(model.capabilities().ambient_sound_mode_cycle_write);

        let cycle = AmbientSoundModeCycle {
            noise_canceling: true,
            transparency: true,
            normal: true,
        };
        let write = state
            .ambient_sound_mode_cycle_write(cycle)
            .expect("the shared cycle is writable");
        // The legacy `SetAmbientSoundModeCycle` builder sends one encoded flag
        // byte; the reserved upper bits stay outside the transferred setting.
        assert_eq!(write.body, [0x07]);
        assert_eq!(write.expected, AmbientSoundModeCycleState::Shared(cycle));

        // A fresh read-back that keeps the reserved upper bits still confirms
        // the write, because only the three low bits are the setting.
        let mut candidate = measured.to_vec();
        candidate[A3955_AMBIENT_SOUND_MODE_CYCLE] = 0x37;
        let refreshed = model
            .decode_confirmed_state(&candidate)
            .expect("confirmed layout");
        assert!(refreshed.ambient_sound_mode_cycle_matches(write.expected));
    }

    #[test]
    fn every_documented_p40i_cycle_combination_is_writable() {
        // The legacy `AmbientSoundModeCycle` structure defines every combination
        // of the three flags and nothing else; the request type has no field
        // outside those flags, so there is no unsupported-mode request to
        // refuse before a frame.
        let state = ModelDriver::A3955
            .decode_confirmed_state(body(A3955_STATE))
            .expect("measured P40i state");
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
    fn a3947_does_not_register_the_ambient_sound_mode_cycle_write() {
        let model = ModelDriver::A3947;
        assert!(!model.capabilities().ambient_sound_mode_cycle_write);
        let state = model
            .decode_confirmed_state(body(A3947_STATE))
            .expect("measured Liberty 4 NC state");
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
    fn unknown_flag_and_limiter_bytes_are_not_confirmed_values() {
        let mut state = body(A3947_STATE).to_vec();
        state[157] = 2;
        state[151] = 9;
        let decoded = ModelDriver::A3947
            .decode_confirmed_state(&state)
            .expect("state with undocumented flags");
        assert_eq!(decoded.settings.low_battery_prompt, None);
        assert_eq!(decoded.settings.limit_high_volume, None);
        assert_eq!(
            decoded.low_battery_prompt_write(false),
            Err(ModelError::InvalidLowBatteryPromptWrite)
        );
        assert!(decoded.model.capabilities().limit_high_volume_write);
    }

    #[test]
    fn liberty_migration_steps_are_ordered_and_preserve_unchanged_bytes() {
        let liberty = ModelDriver::A3947
            .decode_confirmed_state(body(A3947_STATE))
            .expect("measured Liberty 4 NC state");
        assert_eq!(
            liberty.extended_submode_writes(ExtendedSoundModeSetting::Transparency(
                TransparencyMode::FullyTransparent
            )),
            Ok(vec![
                vec![0x01, 0x50, 0x01, 0x00, 0x01, 0x01, 0x03],
                vec![0x01, 0x50, 0x00, 0x00, 0x01, 0x01, 0x03],
                vec![0x00, 0x50, 0x00, 0x00, 0x01, 0x01, 0x03],
            ])
        );

        let p40i = ModelDriver::A3955
            .decode_confirmed_state(body(A3955_STATE))
            .expect("measured P40i state");
        assert_eq!(
            p40i.extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Ok(vec![
                vec![0x00, 0x51, 0x01, 0x00, 0x01, 0xff, 0x01],
                vec![0x00, 0x21, 0x01, 0x00, 0x01, 0xff, 0x01],
                vec![0x00, 0x21, 0x01, 0x02, 0x01, 0xff, 0x01],
            ])
        );
    }

    #[test]
    fn a_migration_that_would_rewrite_an_unknown_parent_is_refused() {
        let mut state = body(A3947_STATE).to_vec();
        // The sub-mode byte is outside the documented Manual/Adaptive/
        // Transportation set, so it cannot be a planner parent value.
        state[129] = 9;
        let decoded = ModelDriver::A3947
            .decode_confirmed_state(&state)
            .expect("state with an unknown sub-mode");
        assert_eq!(
            decoded
                .extended_sound_modes
                .expect("block")
                .noise_canceling_mode,
            None
        );
        assert_eq!(
            decoded.extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Err(ModelError::UnknownSoundModeField("noise canceling mode"))
        );
    }
}
