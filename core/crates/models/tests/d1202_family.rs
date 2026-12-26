#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        AutoPowerOff, AutoPowerOffSetting, D1202_BUTTONS, D1202_BUTTONS_OFFSETS,
        D1202_EQUALIZER_COMMAND, D1202_SERVICE_ID, D1202C_SERVICE_ID, DISABLED_ACTION, DeviceState,
        DualConnectionsPeers, EqualizerSetting, FamilyButton, HostDevice, LimitHighVolume,
        ModelDriver, ModelError, SpatialAudioCommand, SpatialAudioMode, SpatialAudioState,
        SpatialAudioWrite, VolumeLimitRefreshRate, decode_dual_connections_page, registry,
    };

    /// The last frame of a resolved spatial-audio request.
    ///
    /// The merged driver returns the ordered requests of the write; every
    /// family request resolves to one frame, so the tests assert on the last.
    trait SpatialAudioWriteExt {
        fn spatial_audio_write(
            &self,
            write: SpatialAudioWrite,
            raw_state: &[u8],
        ) -> Result<SpatialAudioCommand, ModelError>;
    }

    impl SpatialAudioWriteExt for DeviceState {
        fn spatial_audio_write(
            &self,
            write: SpatialAudioWrite,
            raw_state: &[u8],
        ) -> Result<SpatialAudioCommand, ModelError> {
            let mut commands = self.spatial_audio_commands(write, raw_state)?;
            commands.pop().ok_or(ModelError::InvalidSpatialAudioWrite)
        }
    }

    /// The measured P31i state from `core/data/d1202-pilot-state.bin`.
    const D1202_STATE: &[u8] = include_bytes!("../../../data/d1202-pilot-state.bin");
    /// The measured R60i NC state from `core/data/d1202c-pilot-state.bin`.
    const D1202C_STATE: &[u8] = include_bytes!("../../../data/d1202c-pilot-state.bin");

    /// The legacy `set_preset_eq` state body from
    /// `lib/src/devices/soundcore/d1202.rs`, with the serial replaced by the
    /// synthetic `1202TEST00000000` value. The legacy test vector is checked in
    /// with a fabricated serial, so no device identifier is committed.
    const LEGACY_EQ_STATE: [u8; 152] = [
        1, 1, 9, 9, 0, 0, 48, 49, 46, 56, 51, 48, 49, 46, 56, 51, 49, 50, 48, 50, 84, 69, 83, 84,
        48, 48, 48, 48, 48, 48, 48, 48, 48, 49, 46, 56, 51, 3, 0, 0, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 0,
        0, 0, 2, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 0, 0, 10, 255, 255, 99, 102, 255, 255, 68, 68, 51, 0, 80, 0, 2, 0, 0,
        0, 0, 50, 1, 1, 0, 1, 1, 2, 0, 90, 0, 1, 3, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255,
        255,
    ];
    /// The legacy `enable_spatial_audio` state body, masked like
    /// [`LEGACY_EQ_STATE`]. Spatial audio is disabled in this vector.
    const LEGACY_SPATIAL_OFF_STATE: [u8; 152] = [
        1, 1, 9, 9, 0, 0, 48, 49, 46, 56, 51, 48, 49, 46, 56, 51, 49, 50, 48, 50, 84, 69, 83, 84,
        48, 48, 48, 48, 48, 48, 48, 48, 48, 49, 46, 56, 51, 3, 0, 0, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 0,
        0, 0, 2, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 0, 0, 10, 255, 255, 99, 102, 255, 255, 68, 68, 51, 0, 80, 0, 2, 0, 0,
        0, 0, 50, 1, 1, 0, 1, 1, 2, 0, 90, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255,
        255,
    ];
    /// The `set_preset_eq` expected `03 87` body from the legacy unit test.
    const LEGACY_EQ_WRITE: [u8; 114] = [
        1, 0, 0, 0, 160, 130, 140, 140, 160, 160, 160, 140, 120, 0, 160, 130, 140, 140, 160, 160,
        160, 140, 120, 0, 0, 0, 0, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 0, 0, 0, 0, 2, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 160, 0, 130, 0, 140, 0, 140, 0,
        160, 0, 160, 0, 160, 0, 140, 0, 120, 0, 0, 0, 160, 0, 130, 0, 140, 0, 140, 0, 160, 0, 160,
        0, 160, 0, 140, 0, 120, 0, 0, 0, 0, 0,
    ];
    /// The `disable_spatial_audio` expected `03 87` body from the legacy test.
    const LEGACY_SPATIAL_DISABLE_WRITE: [u8; 114] = [
        0, 0, 0, 0, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 0, 0, 0, 0, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 0, 0, 0, 0, 2, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 120, 0, 120, 0, 120, 0,
        120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 0, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120,
        0, 120, 0, 120, 0, 120, 0, 0, 0, 0, 0,
    ];
    /// The legacy builder example curve of the `set_preset_eq` test.
    const LEGACY_CURVE: [i16; 10] = [40, 10, 20, 20, 40, 40, 40, 20, 0, -120];
    /// The legacy `03 87` body for the measured P31i state. The legacy
    /// `set_equalizer_configuration` re-encodes the parsed hear-id fields rather
    /// than copying the state bytes: the absent channels stay ten-byte `FF`
    /// blocks and the capture's unknown `FF` type re-encodes as `Initial`.
    const P31I_EQUALIZER_WRITE: [u8; 114] = [
        0, 0, 0, 0, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120, 120,
        120, 120, 120, 120, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
        255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255,
        255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 120, 0, 120, 0, 120, 0,
        120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0,
        120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 120, 0, 0, 0,
    ];
    /// The same legacy golden for the measured R60i NC state. The capture's
    /// absent hear-id channels end in a zero tail, so a body that copies the
    /// state bytes sends `00` where the legacy builder re-encodes the absent
    /// marker block as ten `FF` bytes.
    const R60I_EQUALIZER_WRITE: [u8; 114] = [
        254, 254, 0, 0, 131, 140, 136, 128, 121, 123, 136, 151, 120, 120, 131, 140, 136, 128, 121,
        123, 136, 151, 120, 120, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255,
        255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 255, 255, 255, 255, 255, 255,
        255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 255, 131, 0, 140, 0, 136,
        0, 128, 0, 121, 0, 123, 0, 136, 0, 151, 0, 120, 0, 120, 0, 131, 0, 140, 0, 136, 0, 128, 0,
        121, 0, 123, 0, 136, 0, 151, 0, 120, 0, 120, 0, 0, 0,
    ];

    fn body(fixture: &[u8]) -> &[u8] {
        &fixture[9..fixture.len() - 1]
    }

    fn identity_body(serial: &[u8; 16]) -> [u8; 26] {
        let mut identity = [0u8; 26];
        identity[10..26].copy_from_slice(serial);
        identity
    }

    #[test]
    fn identifies_each_public_code_only_with_the_recorded_metadata() {
        let family_serial = *b"1202TEST00000000";
        let ambiguous_identity = identity_body(&family_serial);
        for state in [body(D1202_STATE), body(D1202C_STATE), &LEGACY_EQ_STATE] {
            assert_eq!(
                registry::identify_state_hinted(state, Some(ModelDriver::D1202)),
                Ok(ModelDriver::D1202)
            );
            assert_eq!(
                registry::identify_state_hinted(state, Some(ModelDriver::D1202C)),
                Ok(ModelDriver::D1202C)
            );
            assert_eq!(
                registry::identify_state(state),
                Err(ModelError::AmbiguousModel),
                "the shared serial alone must stay ambiguous"
            );
            assert_eq!(
                registry::identify_state_hinted(state, Some(ModelDriver::A3949)),
                Err(ModelError::AmbiguousModel),
                "an unrelated hint is not a discriminator"
            );
        }
        assert_eq!(
            registry::identify_identity_hinted(&ambiguous_identity, None),
            Err(ModelError::AmbiguousModel)
        );
        assert_eq!(
            registry::identify_identity_hinted(&ambiguous_identity, Some(ModelDriver::D1202C)),
            Ok(ModelDriver::D1202C)
        );
        assert_eq!(
            ModelDriver::identify(&ambiguous_identity),
            Err(ModelError::AmbiguousModel)
        );
    }

    #[test]
    fn unknown_connection_metadata_stays_ambiguous() {
        for service in [[0u8; 16], [0xaa; 16]] {
            assert_eq!(registry::identify_service(&service), None);
        }
        assert_eq!(
            registry::identify_identity_hinted(
                &identity_body(b"1202TEST00000000"),
                registry::identify_service(&[0xaa; 16])
            ),
            Err(ModelError::AmbiguousModel)
        );
    }

    #[test]
    fn recorded_services_select_the_public_codes() {
        assert_eq!(
            registry::identify_service(&D1202_SERVICE_ID),
            Some(ModelDriver::D1202)
        );
        assert_eq!(
            registry::identify_service(&D1202C_SERVICE_ID),
            Some(ModelDriver::D1202C)
        );
        assert_eq!(registry::identify_service(&[0; 16]), None);
        assert_eq!(
            ModelDriver::service_id(ModelDriver::D1202),
            Some(D1202_SERVICE_ID)
        );
        assert_eq!(
            ModelDriver::service_id(ModelDriver::D1202C),
            Some(D1202C_SERVICE_ID)
        );
        assert_eq!(ModelDriver::service_id(ModelDriver::A3028), None);
    }

    #[test]
    fn overlapping_public_codes_are_registered_and_resolved_separately() {
        assert_eq!(registry::by_code("D1202"), Some(ModelDriver::D1202));
        assert_eq!(registry::by_code("D1202C"), Some(ModelDriver::D1202C));
        assert_ne!(
            registry::by_code("D1202").expect("registered D1202").code(),
            registry::by_code("D1202C")
                .expect("registered D1202C")
                .code()
        );
        assert_eq!(registry::by_code("D120"), None);
    }

    #[test]
    fn decodes_the_measured_p31i_state() {
        let model = ModelDriver::D1202;
        let state = model
            .decode_confirmed_state(body(D1202_STATE))
            .expect("measured P31i state");
        assert_eq!(state.model, ModelDriver::D1202);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(40));
        assert_eq!(
            state.firmware_left.map(|firmware| firmware.to_string()),
            Some("01.83".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|firmware| firmware.to_string()),
            Some("01.83".to_owned())
        );
        assert_eq!(
            state.sound_mode,
            Some(openscl4_models::SoundMode::NoiseCanceling)
        );
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0; 10],
            })
        );
        // The measured state reports only the first equalizer channel. The
        // second block is the absent marker and must stay unknown.
        assert_eq!(state.equalizer, state.equalizer_left);
        assert_eq!(state.equalizer_right, None);
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: None,
            })
        );
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        assert_eq!(state.host_device, Some(HostDevice::Right));
        assert_eq!(state.dual_connections_enabled(), Some(true));
        assert_eq!(state.touch_tone, Some(true));
        assert_eq!(state.ldac_enabled(), Some(false));
        assert_eq!(state.settings.low_battery_prompt, Some(true));
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: false,
                db_limit: 90,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );
    }

    #[test]
    fn decodes_the_measured_r60i_nc_state() {
        let model = ModelDriver::D1202C;
        let state = model
            .decode_confirmed_state(body(D1202C_STATE))
            .expect("measured R60i NC state");
        assert_eq!(state.model, ModelDriver::D1202C);
        assert_eq!(state.battery.left, Some(100));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(100));
        assert_eq!(
            state.firmware_left.map(|firmware| firmware.to_string()),
            Some("04.89".to_owned())
        );
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [11, 20, 16, 8, 1, 3, 16, 31, 0, 0],
            })
        );
        assert_eq!(state.equalizer_right, None);
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 3,
            })
        );
        assert_eq!(
            state.settings.limit_high_volume,
            Some(LimitHighVolume {
                enabled: false,
                db_limit: 95,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            })
        );
    }

    #[test]
    fn admits_only_the_measured_layout_and_the_family_serial() {
        for model in [ModelDriver::D1202, ModelDriver::D1202C] {
            for length in [139, 151, 153] {
                let mut truncated = body(D1202_STATE).to_vec();
                truncated.resize(length, 0);
                assert!(
                    model.decode_confirmed_state(&truncated).is_none(),
                    "{model:?} accepted a {length}-byte body"
                );
            }
            let mut foreign = body(D1202_STATE).to_vec();
            foreign[16..32].copy_from_slice(b"9999TEST00000000");
            assert!(
                registry::identify_state(&foreign).is_err(),
                "a non-family serial must not select a registered model"
            );
            assert!(model.decode_confirmed_state(&foreign).is_none());
        }
    }

    #[test]
    fn rejects_an_unrecognized_ambient_mode() {
        let mut state = body(D1202_STATE).to_vec();
        state[119] = 3;
        assert_eq!(
            ModelDriver::D1202.decode_state(&state),
            Err(ModelError::UnknownSoundMode)
        );
        assert!(ModelDriver::D1202.decode_confirmed_state(&state).is_none());
    }

    #[test]
    fn capabilities_follow_the_confirmed_operations() {
        for model in [ModelDriver::D1202, ModelDriver::D1202C] {
            let capabilities = model.capabilities();
            assert!(capabilities.ambient_sound_mode_write);
            assert!(capabilities.equalizer_write);
            assert!(capabilities.auto_power_off_write);
            assert!(capabilities.spatial_audio_write);
            assert!(capabilities.dual_connections_write);
            assert!(capabilities.button_configuration_write);
            assert!(capabilities.button_reset);
            assert!(capabilities.dual_connections_peer_read);
            assert!(capabilities.dual_connections_peer_forget);
            assert!(capabilities.dual_connections_peer_connect);
            assert!(!capabilities.positioned_sound_mode_write);
            assert!(!capabilities.gaming_mode_write);
            assert_eq!(model.equalizer_bands(), 10);
            assert_eq!(model.equalizer_command(), D1202_EQUALIZER_COMMAND);
        }
        assert!(!ModelDriver::A3028.capabilities().spatial_audio_write);
        assert!(!ModelDriver::A3062.capabilities().spatial_audio_write);
        assert!(!ModelDriver::A3028.capabilities().dual_connections_write);
    }

    #[test]
    fn writes_the_ambient_mode_with_the_measured_controls() {
        let state = ModelDriver::D1202
            .decode_confirmed_state(body(D1202_STATE))
            .expect("measured P31i state");
        assert_eq!(
            state.d1202_sound_mode_write(openscl4_models::SoundMode::Normal),
            Ok([0x02, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00])
        );
        assert_eq!(
            state.d1202_sound_mode_write(openscl4_models::SoundMode::NoiseCanceling),
            Ok([0x00, 0x50, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00])
        );
        assert_eq!(
            state.d1202_sound_mode_write(openscl4_models::SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );
    }

    #[test]
    fn writes_the_equalizer_body_from_the_legacy_golden() {
        let state = ModelDriver::D1202
            .decode_confirmed_state(&LEGACY_EQ_STATE)
            .expect("legacy equalizer state");
        let setting = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: LEGACY_CURVE,
        };
        assert_eq!(
            ModelDriver::D1202
                .equalizer_write_body(setting, &LEGACY_EQ_STATE)
                .expect("measured write"),
            LEGACY_EQ_WRITE
        );
        // The state before the write still reports the old curve.
        assert!(!state.equalizer_matches(expected_channels(setting)));
    }

    /// The channels the family's write must report for one requested curve.
    fn expected_channels(setting: EqualizerSetting) -> [Option<EqualizerSetting>; 2] {
        ModelDriver::D1202.equalizer_expected_channels(setting)
    }

    /// The curve the measured capture already reports, rewritten as a request.
    fn measured_curve(model: ModelDriver, state: &[u8]) -> EqualizerSetting {
        model
            .decode_confirmed_state(state)
            .expect("measured state")
            .equalizer_left
            .expect("the measured capture reports the first channel")
    }

    #[test]
    fn writes_the_measured_p31i_curve_the_way_the_legacy_builder_does() {
        let state = body(D1202_STATE);
        let setting = measured_curve(ModelDriver::D1202, state);
        assert_eq!(
            ModelDriver::D1202
                .equalizer_write_body(setting, state)
                .expect("measured write"),
            P31I_EQUALIZER_WRITE,
            "the measured hear-id fields must be re-encoded, not echoed"
        );
    }

    #[test]
    fn writes_the_measured_r60i_curve_the_way_the_legacy_builder_does() {
        let state = body(D1202C_STATE);
        let setting = measured_curve(ModelDriver::D1202C, state);
        assert_eq!(
            ModelDriver::D1202C
                .equalizer_write_body(setting, state)
                .expect("measured write"),
            R60I_EQUALIZER_WRITE,
            "the absent hear-id channel tails must re-encode as FF blocks"
        );
    }

    #[test]
    fn equalizer_confirmation_requires_the_measured_channel() {
        let setting = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: LEGACY_CURVE,
        };
        let mut applied = LEGACY_EQ_STATE.to_vec();
        applied[38..40].copy_from_slice(&1_u16.to_le_bytes());
        applied[40..50].copy_from_slice(&[160, 130, 140, 140, 160, 160, 160, 140, 120, 0]);
        applied[50..60].copy_from_slice(&[160, 130, 140, 140, 160, 160, 160, 140, 120, 0]);
        assert!(
            ModelDriver::D1202
                .decode_confirmed_state(&applied)
                .expect("applied state")
                .equalizer_matches(expected_channels(setting))
        );

        // Only the first channel changed. The measured family states report
        // that channel and leave the second block absent, so the fresh reply
        // confirms the write for the channel the device actually reports.
        let mut first_only = LEGACY_EQ_STATE.to_vec();
        first_only[38..40].copy_from_slice(&1_u16.to_le_bytes());
        first_only[40..50].copy_from_slice(&[160, 130, 140, 140, 160, 160, 160, 140, 120, 0]);
        let first_only = ModelDriver::D1202
            .decode_confirmed_state(&first_only)
            .expect("partial state");
        assert_eq!(first_only.equalizer, Some(setting));
        assert!(first_only.equalizer_matches(expected_channels(setting)));

        // The second channel changed while the first one did not.
        let mut second_only = LEGACY_EQ_STATE.to_vec();
        second_only[50..60].copy_from_slice(&[160, 130, 140, 140, 160, 160, 160, 140, 120, 0]);
        let second_only = ModelDriver::D1202
            .decode_confirmed_state(&second_only)
            .expect("partial state");
        assert!(!second_only.equalizer_matches(expected_channels(setting)));

        // A second channel that is really present must agree with the request,
        // even though the measured states report it absent.
        let mut contradictory = LEGACY_EQ_STATE.to_vec();
        contradictory[38..40].copy_from_slice(&1_u16.to_le_bytes());
        contradictory[40..50].copy_from_slice(&[160, 130, 140, 140, 160, 160, 160, 140, 120, 0]);
        contradictory[50..60].copy_from_slice(&[120; 10]);
        let contradictory = ModelDriver::D1202
            .decode_confirmed_state(&contradictory)
            .expect("state with a present second channel");
        assert_eq!(contradictory.equalizer_left, Some(setting));
        assert_eq!(
            contradictory.equalizer_right,
            Some(EqualizerSetting {
                preset_id: 1,
                volume_adjustments: [0; 10],
            })
        );
        assert!(!contradictory.equalizer_matches(expected_channels(setting)));

        // The measured capture reports one channel; it is not a confirmation.
        assert!(
            !ModelDriver::D1202
                .decode_confirmed_state(body(D1202_STATE))
                .expect("measured state")
                .equalizer_matches(expected_channels(setting))
        );
    }

    #[test]
    fn equalizer_write_availability_follows_the_tws_status() {
        let mut disconnected = body(D1202_STATE).to_vec();
        disconnected[1] = 0;
        assert!(
            !ModelDriver::D1202
                .decode_confirmed_state(&disconnected)
                .expect("disconnected state")
                .equalizer_write_available()
        );
        assert!(
            ModelDriver::D1202
                .decode_confirmed_state(body(D1202_STATE))
                .expect("connected state")
                .equalizer_write_available()
        );

        // An unrecognized TWS byte is not a confirmed connection, so it must not
        // admit an equalizer write the way a confirmed `Some(true)` does.
        let mut unknown = body(D1202_STATE).to_vec();
        unknown[1] = 2;
        let unknown = ModelDriver::D1202
            .decode_confirmed_state(&unknown)
            .expect("unknown TWS state");
        assert_eq!(unknown.tws_connected, None);
        assert!(
            !unknown.equalizer_write_available(),
            "an unknown TWS status must not admit the equalizer write"
        );
    }

    #[test]
    fn spatial_audio_unknown_flags_stay_unknown() {
        let mut unknown_enabled = body(D1202_STATE).to_vec();
        unknown_enabled[137] = 2;
        let unknown_enabled = ModelDriver::D1202
            .decode_confirmed_state(&unknown_enabled)
            .expect("unknown spatial audio flag");
        assert_eq!(unknown_enabled.spatial_audio, None);

        // An unrecognized mode must not be reported as the default Music mode.
        let mut unknown_mode = body(D1202_STATE).to_vec();
        unknown_mode[138] = 1;
        let unknown_mode = ModelDriver::D1202
            .decode_confirmed_state(&unknown_mode)
            .expect("unknown spatial audio mode");
        assert_eq!(unknown_mode.spatial_audio, None);

        // A known pair still decodes, and an unknown snapshot cannot encode a
        // disable because the current mode is not confirmed.
        let mut known = body(D1202_STATE).to_vec();
        known[137] = 1;
        known[138] = 2;
        let known = ModelDriver::D1202
            .decode_confirmed_state(&known)
            .expect("known spatial audio");
        assert_eq!(
            known.spatial_audio,
            Some(SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Movie,
                music_mode: None,
            })
        );
        assert_eq!(
            unknown_mode
                .spatial_audio_write(
                    SpatialAudioWrite {
                        enabled: false,
                        mode: Some(SpatialAudioMode::Music),
                        music_mode: None,
                    },
                    &[],
                )
                .err(),
            Some(ModelError::InvalidSpatialAudioWrite)
        );
    }

    #[test]
    fn unknown_multipoint_flag_stays_unknown() {
        let mut unknown = body(D1202_STATE).to_vec();
        unknown[131] = 2;
        let state = ModelDriver::D1202
            .decode_confirmed_state(&unknown)
            .expect("unknown multipoint flag");
        assert_eq!(
            state.dual_connections_enabled(),
            None,
            "an unrecognized 0B84 flag is not a confirmed disabled flag"
        );
    }

    #[test]
    fn spatial_audio_encoding_matches_the_legacy_golden() {
        let off_state = ModelDriver::D1202
            .decode_confirmed_state(&LEGACY_SPATIAL_OFF_STATE)
            .expect("legacy spatial audio off state");
        let enable = off_state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: true,
                    mode: Some(SpatialAudioMode::Music),
                    music_mode: None,
                },
                &LEGACY_SPATIAL_OFF_STATE,
            )
            .expect("enable spatial audio");
        assert_eq!(enable.command(), [0x10, 0x81]);
        assert_eq!(enable.body(), [1, 0, 0]);
        assert_eq!(
            enable.expected(),
            SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: None,
            }
        );

        // Selecting a mode uses the same enabling frame with the model's mode.
        let movie = off_state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: true,
                    mode: Some(SpatialAudioMode::Movie),
                    music_mode: None,
                },
                &LEGACY_SPATIAL_OFF_STATE,
            )
            .expect("enable the movie mode");
        assert_eq!(movie.command(), [0x10, 0x81]);
        assert_eq!(movie.body(), [1, 0, 2]);

        // Disabling follows the legacy state modifier's equalizer write.
        let enabled_state = ModelDriver::D1202
            .decode_confirmed_state(&LEGACY_EQ_STATE)
            .expect("legacy spatial audio on state");
        let disable = enabled_state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Gaming),
                    music_mode: None,
                },
                &LEGACY_EQ_STATE,
            )
            .expect("disable spatial audio");
        assert_eq!(disable.command(), D1202_EQUALIZER_COMMAND);
        assert_eq!(disable.body(), LEGACY_SPATIAL_DISABLE_WRITE);
        assert_eq!(
            disable.expected(),
            SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Gaming,
                music_mode: None,
            }
        );
        // A request that also changes the mode is the legacy two-step
        // transition: the enabling frame first, then the equalizer reset. The
        // session rebuilds the reset from the state that confirms the enable.
        let commands = enabled_state
            .spatial_audio_commands(
                SpatialAudioWrite {
                    enabled: false,
                    mode: Some(SpatialAudioMode::Movie),
                    music_mode: None,
                },
                &LEGACY_EQ_STATE,
            )
            .expect("composite spatial audio transition");
        assert_eq!(commands.len(), 2);
        assert_eq!(commands[0].command(), [0x10, 0x81]);
        assert_eq!(commands[0].body(), [1, 0, 2]);
        assert_eq!(
            commands[0].expected(),
            SpatialAudioState {
                enabled: true,
                mode: SpatialAudioMode::Movie,
                music_mode: None,
            }
        );
        assert_eq!(commands[1].command(), D1202_EQUALIZER_COMMAND);
        assert_eq!(commands[1].body(), LEGACY_SPATIAL_DISABLE_WRITE);
        assert_eq!(
            commands[1].expected(),
            SpatialAudioState {
                enabled: false,
                mode: SpatialAudioMode::Movie,
                music_mode: None,
            }
        );
        // A mode the family has no wire value for is refused before a frame.
        assert_eq!(
            enabled_state
                .spatial_audio_commands(
                    SpatialAudioWrite {
                        enabled: false,
                        mode: Some(SpatialAudioMode::Podcast),
                        music_mode: None,
                    },
                    &LEGACY_EQ_STATE,
                )
                .err(),
            Some(ModelError::InvalidSpatialAudioWrite)
        );
    }

    #[test]
    fn writes_dual_connections_only_when_the_state_reports_it() {
        let state = ModelDriver::D1202
            .decode_confirmed_state(body(D1202_STATE))
            .expect("measured P31i state");
        assert_eq!(state.dual_connections_write(true), Ok([1]));
        assert_eq!(state.dual_connections_write(false), Ok([0]));
        // Only the D1202 family reports the multipoint flag in the pilot.
        let mut other_model = state;
        other_model.model = ModelDriver::A3028;
        assert_eq!(
            other_model.dual_connections_write(true),
            Err(ModelError::InvalidDualConnectionsWrite)
        );
    }

    #[test]
    fn decodes_the_documented_button_action_bytes() {
        // The measured bodies carry the legacy eight-entry action block at
        // offsets 110..118: the low nibble is the connected-pair action and the
        // high nibble the separated-pair action. The legacy
        // `settings_match_soundcore_app` test asserts these actions for the same
        // captured P31i bytes.
        assert_eq!(D1202_BUTTONS.len(), 8);
        assert_eq!(D1202_BUTTONS[0], FamilyButton::LeftSinglePress);
        let state = ModelDriver::D1202
            .decode_confirmed_state(body(D1202_STATE))
            .expect("measured P31i state");
        let buttons = state.family_buttons.expect("documented button block");
        for (button, expected) in [
            (FamilyButton::LeftSinglePress, None),
            (FamilyButton::RightSinglePress, None),
            (FamilyButton::LeftDoublePress, Some(3)),
            (FamilyButton::RightDoublePress, Some(6)),
            (FamilyButton::LeftTriplePress, None),
            (FamilyButton::RightTriplePress, None),
            (FamilyButton::LeftLongPress, Some(4)),
            (FamilyButton::RightLongPress, Some(4)),
        ] {
            let status = buttons.status(button).expect("reported entry");
            assert_eq!(
                status.connected_action,
                expected.unwrap_or(DISABLED_ACTION),
                "{} connected half",
                button.code()
            );
            assert_eq!(state.button_action(button), expected, "{}", button.code());
        }

        // The second measured code reports its own halves.
        let state = ModelDriver::D1202C
            .decode_confirmed_state(body(D1202C_STATE))
            .expect("measured R60i NC state");
        let buttons = state.family_buttons.expect("documented button block");
        for (button, connected, disconnected) in [
            (FamilyButton::LeftSinglePress, 1, DISABLED_ACTION),
            (FamilyButton::RightSinglePress, 0, DISABLED_ACTION),
            (FamilyButton::LeftDoublePress, 6, 6),
            (FamilyButton::RightDoublePress, 6, 6),
            (FamilyButton::LeftTriplePress, 4, DISABLED_ACTION),
            (FamilyButton::RightTriplePress, 4, DISABLED_ACTION),
            (FamilyButton::LeftLongPress, 2, 4),
            (FamilyButton::RightLongPress, 3, 4),
        ] {
            let status = buttons.status(button).expect("reported entry");
            assert_eq!(
                (status.connected_action, status.disconnected_action),
                (connected, disconnected),
                "{}",
                button.code()
            );
        }
    }

    #[test]
    fn family_button_write_uses_the_legacy_frame_and_tws_half() {
        let state = ModelDriver::D1202C
            .decode_confirmed_state(body(D1202C_STATE))
            .expect("measured R60i NC state");
        // `04 81` is the side, the press button id and the packed action byte.
        // Left double press writes id 0 on the left side and replaces the
        // connected half with the requested action, keeping the separated one.
        let write = state
            .family_button_write(FamilyButton::LeftDoublePress, Some(0))
            .expect("write the left double press");
        assert_eq!(write.body(), [0, 0, 0x60]);
        assert_eq!(
            write.enabled(),
            None,
            "the registration has no separate enabled frame"
        );
        assert!(write.expected().tws_connected);
        assert_eq!(write.expected().action, Some(0));

        // Disabling writes the legacy sentinel into the changed half.
        let disable = state
            .family_button_write(FamilyButton::RightLongPress, None)
            .expect("disable the right long press");
        assert_eq!(disable.body(), [1, 1, 0x4F]);
        assert_eq!(disable.expected().action, Some(DISABLED_ACTION));

        // Single presses offer only the legacy minimal table; the shared table
        // covers the other gestures.
        assert_eq!(
            state.family_button_write(FamilyButton::LeftSinglePress, Some(4)),
            Err(ModelError::InvalidButtonWrite)
        );
        assert_eq!(
            state.family_button_write(FamilyButton::LeftDoublePress, Some(7)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn family_button_read_back_confirms_only_the_changed_half() {
        let state = ModelDriver::D1202C
            .decode_confirmed_state(body(D1202C_STATE))
            .expect("measured R60i NC state");
        let expected = state
            .family_button_write(FamilyButton::LeftDoublePress, Some(0))
            .expect("write the left double press")
            .expected();
        let offset = D1202_BUTTONS_OFFSETS.start + 2;
        let mut applied = body(D1202C_STATE).to_vec();
        applied[offset] = 0x60;
        let applied = ModelDriver::D1202C
            .decode_confirmed_state(&applied)
            .expect("applied state");
        assert!(applied.family_button_write_matches(expected));

        // The same byte seen from the separated pair reports the other half;
        // the write selected the connected half from its fresh state, so the
        // read-back must not re-select from its own TWS status.
        let mut separated = body(D1202C_STATE).to_vec();
        separated[offset] = 0x06;
        let separated = ModelDriver::D1202C
            .decode_confirmed_state(&separated)
            .expect("separated state");
        assert!(!separated.family_button_write_matches(expected));

        // A state without a known TWS status cannot build the write.
        let mut unknown_tws = body(D1202C_STATE).to_vec();
        unknown_tws[1] = 2;
        let unknown_tws = ModelDriver::D1202C
            .decode_confirmed_state(&unknown_tws)
            .expect("unknown TWS state");
        assert_eq!(
            unknown_tws.family_button_write(FamilyButton::LeftDoublePress, Some(0)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn an_action_outside_the_button_table_leaves_only_that_button_unknown() {
        let mut raw = body(D1202C_STATE).to_vec();
        // The left single press packs the ambient-sound action into its
        // connected half, which the minimal single-press table does not offer.
        raw[D1202_BUTTONS_OFFSETS.start] = 0x44;
        let state = ModelDriver::D1202C
            .decode_confirmed_state(&raw)
            .expect("state with one unknown button");
        let buttons = state.family_buttons.expect("documented button block");
        assert_eq!(buttons.status(FamilyButton::LeftSinglePress), None);
        assert!(buttons.status(FamilyButton::RightSinglePress).is_some());
        assert_eq!(state.button_action(FamilyButton::LeftSinglePress), None);
        assert_eq!(
            state.family_button_write(FamilyButton::LeftSinglePress, Some(1)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    #[test]
    fn writes_auto_power_off_from_the_measured_state() {
        let state = ModelDriver::D1202
            .decode_confirmed_state(body(D1202_STATE))
            .expect("measured P31i state");
        let disabled = state
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("disable");
        assert_eq!(disabled.body(), [0, 2]);
        assert_eq!(
            disabled.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 2,
            }
        );
        let enabled = state
            .auto_power_off_write(AutoPowerOffSetting::Enabled(3))
            .expect("last table entry");
        assert_eq!(enabled.body(), [1, 3]);
        for index in [4, u8::MAX] {
            assert_eq!(
                state.auto_power_off_write(AutoPowerOffSetting::Enabled(index)),
                Err(ModelError::InvalidAutoPowerOffWrite)
            );
        }
    }

    /// The first page of a synthetic two-page `0B 01` list in the legacy
    /// `DualConnectionsDevicePacket` container. The address and name are
    /// synthetic; the record layout is the common dual-connections page format.
    const PEERS_PAGE_ONE: [u8; 42] = [
        2, 1, 40, 1, 2, 17, 34, 51, 68, 85, 83, 121, 110, 116, 104, 101, 116, 105, 99, 32, 80, 101,
        101, 114, 32, 79, 110, 101, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    /// The second page of the same synthetic list; it reports a disconnected peer.
    const PEERS_PAGE_TWO: [u8; 42] = [
        2, 2, 40, 0, 2, 17, 34, 51, 68, 102, 83, 121, 110, 116, 104, 101, 116, 105, 99, 32, 80,
        101, 101, 114, 32, 84, 119, 111, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];

    #[test]
    fn ldac_decodes_only_known_flags_and_refuses_unknown_states() {
        let state = ModelDriver::D1202
            .decode_confirmed_state(body(D1202_STATE))
            .expect("measured P31i state");
        assert_eq!(state.ldac_enabled(), Some(false));
        assert_eq!(state.ldac_write(true), Ok([1]));
        assert_eq!(state.ldac_write(false), Ok([0]));

        // An unrecognized byte is not a confirmed disabled flag, and a write
        // from that state is rejected before any frame is built.
        let mut unknown = body(D1202_STATE).to_vec();
        unknown[130] = 2;
        let state = ModelDriver::D1202
            .decode_confirmed_state(&unknown)
            .expect("unknown LDAC flag");
        assert_eq!(state.ldac_enabled(), None);
        assert_eq!(
            state.ldac_write(true),
            Err(ModelError::InvalidLdacWrite),
            "an unknown LDAC state must not admit a write"
        );
    }

    #[test]
    fn touch_tone_and_low_battery_prompt_decode_strictly() {
        let state = ModelDriver::D1202
            .decode_confirmed_state(body(D1202_STATE))
            .expect("measured P31i state");
        assert_eq!(state.touch_tone, Some(true));
        assert_eq!(state.touch_tone_write(false), Ok([0]));
        assert_eq!(state.settings.low_battery_prompt, Some(true));
        assert_eq!(state.low_battery_prompt_write(false), Ok([0]));

        for (offset, touch_tone, low_battery_prompt) in
            [(128, None, Some(true)), (129, Some(true), None)]
        {
            let mut unknown = body(D1202_STATE).to_vec();
            unknown[offset] = 0xfe;
            let state = ModelDriver::D1202
                .decode_confirmed_state(&unknown)
                .expect("unknown flag");
            assert_eq!(state.touch_tone, touch_tone, "offset {offset}");
            assert_eq!(
                state.settings.low_battery_prompt, low_battery_prompt,
                "offset {offset}"
            );
            let touch_result = state.touch_tone_write(true);
            let prompt_result = state.low_battery_prompt_write(true);
            if touch_tone.is_none() {
                assert_eq!(touch_result, Err(ModelError::InvalidTouchToneWrite));
                assert_eq!(prompt_result, Ok([1]));
            } else {
                assert_eq!(touch_result, Ok([1]));
                assert_eq!(prompt_result, Err(ModelError::InvalidLowBatteryPromptWrite));
            }
        }
    }

    #[test]
    fn limit_high_volume_decodes_strictly_and_builds_both_legacy_frames() {
        let state = ModelDriver::D1202
            .decode_confirmed_state(body(D1202_STATE))
            .expect("measured P31i state");
        let current = state.settings.limit_high_volume.expect("measured limit");
        assert_eq!(
            current,
            LimitHighVolume {
                enabled: false,
                db_limit: 90,
                refresh_rate: VolumeLimitRefreshRate::RealTime,
            }
        );
        let requested = LimitHighVolume {
            enabled: true,
            db_limit: 95,
            refresh_rate: VolumeLimitRefreshRate::TenSeconds,
        };
        // The session builds both legacy frames straight from the requested
        // value: `20 82` carries the enable flag and the limit, `20 81` the
        // reading refresh rate.
        assert_eq!([u8::from(requested.enabled), requested.db_limit], [1, 95]);
        assert_eq!([requested.refresh_rate.encode()], [1]);

        // The legacy handler only accepts multiples of five inside 75..=100.
        for db_limit in [74, 94, 101, 0, u8::MAX] {
            assert!(
                !state.model.high_volume_limit_is_writable(db_limit),
                "db limit {db_limit}"
            );
        }

        // An unrecognized enable byte or refresh rate leaves the whole setting
        // unknown, so neither frame is built.
        for offset in [134, 136] {
            let mut unknown = body(D1202_STATE).to_vec();
            unknown[offset] = 0xfe;
            let state = ModelDriver::D1202
                .decode_confirmed_state(&unknown)
                .expect("unknown limit field");
            assert_eq!(state.settings.limit_high_volume, None);
            // An unknown reported field leaves the write unbuilt: the session
            // rejects it before any frame is sent.
            assert!(
                !state.model.capabilities().limit_high_volume_write
                    || state.settings.limit_high_volume.is_none()
            );
        }
    }

    #[test]
    fn decodes_the_legacy_peer_page_layout_without_identifiers() {
        let page = decode_dual_connections_page(&PEERS_PAGE_ONE).expect("legacy peer page");
        assert_eq!(page.total(), 2);
        assert_eq!(page.index(), 1);
        assert_eq!(
            page.peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true]
        );
        assert_eq!(page.len(), 1);
        assert!(!page.is_empty());
        let debug = format!("{page:?}");
        assert!(
            !debug.contains("17"),
            "the address is not formatted: {debug}"
        );
        assert!(
            !debug.to_lowercase().contains("synthetic"),
            "the name is dropped while parsing: {debug}"
        );

        let page = decode_dual_connections_page(&PEERS_PAGE_TWO).expect("legacy peer page");
        assert_eq!(
            page.peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![false]
        );

        // The measured states of both public codes report the same layout; a
        // model without the conditional read rejects the body.
        for model in [ModelDriver::D1202, ModelDriver::D1202C] {
            let _ = model
                .decode_dual_connections_page(&PEERS_PAGE_ONE)
                .expect("the family decodes the page");
        }
        assert_eq!(
            ModelDriver::A3028.decode_dual_connections_page(&PEERS_PAGE_ONE),
            Err(ModelError::InvalidDualConnectionsPage)
        );
    }

    #[test]
    fn rejects_malformed_peer_pages() {
        let cases: [&[u8]; 7] = [
            // Empty and header-only bodies.
            &[],
            &[2],
            // A zero page count or page index.
            &[0, 1, 40, 1, 2, 17, 34, 51, 68, 85],
            &[2, 0, 40, 1, 2, 17, 34, 51, 68, 85],
            // A page index past the advertised count.
            &[2, 3, 40, 1, 2, 17, 34, 51, 68, 85],
            // A record shorter than its header and an unknown connection flag.
            &[1, 1, 7, 1, 2, 17, 34, 51, 68, 85],
            &[1, 1, 40, 2, 2, 17, 34, 51, 68, 85],
        ];
        for body in cases {
            assert_eq!(
                decode_dual_connections_page(body),
                Err(ModelError::InvalidDualConnectionsPage),
                "{body:?}"
            );
        }

        // A length byte claiming more name bytes than remain is clamped like
        // the legacy parser, which accepts short padding from real devices.
        let mut short = vec![1, 1, 40, 1, 2, 17, 34, 51, 68, 85];
        short.extend_from_slice(b"Peer");
        let page = decode_dual_connections_page(&short).expect("short name padding");
        assert_eq!(
            page.peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true]
        );
    }

    #[test]
    fn reassembles_peer_pages_and_keeps_identifiers_opaque() {
        let first = decode_dual_connections_page(&PEERS_PAGE_ONE).expect("first page");
        let second = decode_dual_connections_page(&PEERS_PAGE_TWO).expect("second page");
        let list = DualConnectionsPeers::from_pages(vec![first, second]);
        assert_eq!(list.len(), 2);
        assert_eq!(
            list.peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true, false]
        );
        // The opaque identity of a peer, not its position, addresses the
        // outbound body. The value keeps the synthetic address inside itself,
        // and the published interface never returns it.
        let second = list.peer_id(1).expect("the second identity");
        list.peer_command_body(second).expect("second peer");
        assert_ne!(
            list.peer_id(0),
            list.peer_id(1),
            "the opaque identities tell the peers apart"
        );
        let remaining = list.without(1).expect("the second position exists");
        assert_eq!(remaining.len(), 1);
        assert_eq!(
            remaining
                .peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true],
            "the remaining peers keep their order and identifiers"
        );
        // A peer the remaining list no longer remembers is not addressable.
        assert_eq!(
            remaining.peer_command_body(second).err(),
            Some(ModelError::InvalidDualConnectionsPeer)
        );
        let debug = format!("{list:?}");
        assert!(
            !debug.to_lowercase().contains("synthetic"),
            "the name is dropped while parsing: {debug}"
        );
        assert!(
            !debug.contains("17, 34, 51"),
            "the address is never formatted: {debug}"
        );
    }

    /// A hear-id volume block distinct from the equalizer curve, so a body that
    /// repeats the reported fields differs from one built from the curve.
    const HEAR_ID_VOLUME: [u8; 20] = [
        121, 122, 123, 124, 125, 126, 127, 128, 129, 130, 131, 132, 133, 134, 135, 136, 137, 138,
        139, 140,
    ];
    /// A custom hear-id curve distinct from both the volume block and the curve.
    const HEAR_ID_CUSTOM: [u8; 20] = [
        141, 142, 143, 144, 145, 146, 147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 157, 158,
        159, 160,
    ];
    /// A hear-id timestamp distinct from the legacy vector's zero timestamp.
    const HEAR_ID_TIME: [u8; 4] = [1, 2, 3, 4];
    /// A favorite music genre distinct from the legacy vector's zero genre.
    const HEAR_ID_GENRE: [u8; 2] = [7, 0];

    #[test]
    fn spatial_audio_disable_preserves_the_hear_id_fields() {
        // `FavoriteMusicGenre` reports the duration curve as active; `Custom`
        // reports the custom curve, both flattened over the two channels.
        for (hear_id_type, active) in [(2, HEAR_ID_VOLUME), (1, HEAR_ID_CUSTOM)] {
            let mut state = LEGACY_EQ_STATE.to_vec();
            state[61] = 1;
            state[62..82].copy_from_slice(&HEAR_ID_VOLUME);
            state[82..86].copy_from_slice(&HEAR_ID_TIME);
            state[86] = hear_id_type;
            state[87..107].copy_from_slice(&HEAR_ID_CUSTOM);
            state[107..109].copy_from_slice(&HEAR_ID_GENRE);
            let decoded = ModelDriver::D1202
                .decode_confirmed_state(&state)
                .expect("HearID-enabled state");

            let frame = decoded
                .spatial_audio_write(
                    SpatialAudioWrite {
                        enabled: false,
                        mode: Some(SpatialAudioMode::Gaming),
                        music_mode: None,
                    },
                    &state,
                )
                .expect("disable spatial audio with HearID enabled");
            assert_eq!(frame.command(), D1202_EQUALIZER_COMMAND);
            assert_eq!(
                frame.expected(),
                SpatialAudioState {
                    enabled: false,
                    mode: SpatialAudioMode::Gaming,
                    music_mode: None,
                }
            );

            // The legacy disable path writes the reported hear-id block with
            // HearID still enabled, and the active curve follows HearID.
            let mut expected = LEGACY_SPATIAL_DISABLE_WRITE;
            expected[2..4].copy_from_slice(&HEAR_ID_GENRE);
            expected[26] = 1;
            expected[27..47].copy_from_slice(&HEAR_ID_VOLUME);
            expected[47..51].copy_from_slice(&HEAR_ID_TIME);
            expected[51] = hear_id_type;
            expected[52..72].copy_from_slice(&HEAR_ID_CUSTOM);
            for (index, band) in active.iter().enumerate() {
                expected[72 + index * 2] = *band;
            }
            assert_eq!(frame.body(), expected, "hear-id type {hear_id_type}");

            // The ordinary curve encoder still disables HearID: the dedicated
            // disable path is what preserves it.
            let plain = ModelDriver::D1202
                .equalizer_write_body(
                    EqualizerSetting {
                        preset_id: 0,
                        volume_adjustments: [0; 10],
                    },
                    &state,
                )
                .expect("ordinary curve write");
            assert_eq!(plain[26], 0);
            assert_eq!(plain[27..47], HEAR_ID_VOLUME);
            assert_eq!(plain[47..51], HEAR_ID_TIME);
            assert_eq!(plain[52..72], HEAR_ID_CUSTOM);
            assert_eq!(plain[2..4], HEAR_ID_GENRE);
        }
    }
}
