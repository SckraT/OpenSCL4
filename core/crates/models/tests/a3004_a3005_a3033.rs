#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3004_EQUALIZER_BANDS, A3004_EQUALIZER_PRESET, A3005_AUTO_POWER_OFF,
        A3005_DUAL_CONNECTIONS, A3005_EQUALIZER_BANDS, A3005_EQUALIZER_PRESET,
        A3033_EQUALIZER_BANDS, A3033_EQUALIZER_PRESET, A3033_WEARING_DETECTION, AutoPowerOff,
        DUAL_CONNECTIONS_COMMAND, DUAL_CONNECTIONS_CONNECT_COMMAND,
        DUAL_CONNECTIONS_DISCONNECT_COMMAND, DUAL_CONNECTIONS_FORGET_COMMAND,
        DUAL_CONNECTIONS_PEERS_COMMAND, DualConnectionsPeers, EQUALIZER_WITH_DRC_COMMAND,
        EqualizerSetting, ModelDriver, ModelError, SoundMode, WEARING_DETECTION_COMMAND, registry,
    };

    /// Complete inbound `01 01` frames from `core/data`.
    const A3004_STATE: &[u8] = include_bytes!("../../../data/a3004-pilot-state.bin");
    const A3005_STATE: &[u8] = include_bytes!("../../../data/a3005-pilot-state.bin");
    const A3033_STATE: &[u8] = include_bytes!("../../../data/a3033-pilot-state.bin");
    /// The two fixed `0B 01` pages derived from the legacy page container.
    const A3005_PEERS_PAGE_1: &[u8] = include_bytes!("../../../data/a3005-peers-page-1.bin");
    const A3005_PEERS_PAGE_2: &[u8] = include_bytes!("../../../data/a3005-peers-page-2.bin");
    /// The fixed `0B 01` re-read after forgetting the second peer.
    const A3005_PEERS_AFTER_FORGET: &[u8] =
        include_bytes!("../../../data/a3005-peers-after-forget.bin");

    /// The legacy `set_equalizer` example curve and its eight-band write body.
    const LEGACY_EIGHT_BAND_CURVE: [i16; 10] = [-60, 60, 23, 40, 22, 60, -4, 16, 0, 0];
    const LEGACY_EIGHT_BAND_BODY: [u8; 10] =
        [0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88];

    /// The legacy `set_equalizer_with_drc` example curve (a ten-band curve with
    /// the family defaults in the last two bands) and its DRC block.
    const LEGACY_DRC_CURVE: [i16; 10] = [-60, 60, 23, 120, 22, -120, -4, 16, 0, -120];
    const LEGACY_DRC_BODY: [u8; 22] = [
        0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xf0, 0x8e, 0x00, 0x74, 0x88, 0x78, 0x00, 0x6d, 0x86, 0x70,
        0x88, 0x7b, 0x66, 0x7e, 0x79, 0x78, 0x00,
    ];

    /// One complete inbound frame is nine header bytes, the body, and a checksum.
    fn state_body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x01, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    /// One complete inbound peer-list page, without its framing bytes.
    fn peer_page_body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], DUAL_CONNECTIONS_PEERS_COMMAND);
        &fixture[9..fixture.len() - 1]
    }

    #[test]
    fn identifies_all_three_codes_from_a_serial_identity() {
        for (code, model) in [
            ("3004TEST00000000", ModelDriver::A3004),
            ("3005TEST00000000", ModelDriver::A3005),
            ("3033TEST00000000", ModelDriver::A3033),
        ] {
            let mut body = b"00.2600.26".to_vec();
            body.extend_from_slice(code.as_bytes());
            assert_eq!(body.len(), 26);
            assert_eq!(ModelDriver::identify(&body), Ok(model));
        }
    }

    #[test]
    fn identifies_all_three_codes_from_their_measured_state() {
        assert_eq!(
            registry::identify_state(state_body(A3004_STATE)),
            Ok(ModelDriver::A3004)
        );
        assert_eq!(
            registry::identify_state(state_body(A3005_STATE)),
            Ok(ModelDriver::A3005)
        );
        assert_eq!(
            registry::identify_state(state_body(A3033_STATE)),
            Ok(ModelDriver::A3033)
        );
        for code in ["A3004", "A3005", "A3033"] {
            assert!(registry::by_code(code).is_some(), "{code} is registered");
        }
        assert_eq!(registry::DRIVERS.len(), 40);
    }

    #[test]
    fn reads_the_captured_a3004_state() {
        let model = ModelDriver::A3004;
        let body = state_body(A3004_STATE);
        assert_eq!(body.len(), 61);
        let state = model.decode_confirmed_state(body).expect("captured state");
        assert_eq!(state.model, model);
        assert_eq!(state.battery.device, Some(80));
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("00.26".to_owned())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(state.auto_power_off, None);
        assert_eq!(state.wearing_detection, None);
        assert_eq!(state.dual_connections, None);
    }

    #[test]
    fn reads_the_captured_a3005_state() {
        let model = ModelDriver::A3005;
        let body = state_body(A3005_STATE);
        assert_eq!(body.len(), 55);
        let state = model.decode_confirmed_state(body).expect("captured state");
        assert_eq!(state.model, model);
        assert_eq!(state.battery.device, Some(80));
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("01.21".to_owned())
        );
        assert_eq!(state.sound_mode, None);
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
            })
        );
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1,
            })
        );
        assert_eq!(state.wearing_detection, None);
    }

    #[test]
    fn reads_the_a3005_dual_connections_peer_pages_without_publishing_identifiers() {
        assert_eq!(DUAL_CONNECTIONS_PEERS_COMMAND, [0x0b, 0x01]);
        assert_eq!(DUAL_CONNECTIONS_FORGET_COMMAND, [0x0b, 0x83]);
        assert_eq!(DUAL_CONNECTIONS_CONNECT_COMMAND, [0x0b, 0x82]);
        assert_eq!(DUAL_CONNECTIONS_DISCONNECT_COMMAND, [0x0b, 0x81]);
        assert!(ModelDriver::A3005.capabilities().dual_connections_peer_read);
        assert!(
            ModelDriver::A3005
                .capabilities()
                .dual_connections_peer_forget
        );

        let first = ModelDriver::A3005
            .decode_dual_connections_page(peer_page_body(A3005_PEERS_PAGE_1))
            .expect("first fixed peer page");
        assert_eq!((first.total(), first.index()), (2, 1));
        assert_eq!(
            first
                .peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true, false]
        );
        assert_eq!(first.len(), 2);
        assert!(!first.is_empty());
        let second = ModelDriver::A3005
            .decode_dual_connections_page(peer_page_body(A3005_PEERS_PAGE_2))
            .expect("second fixed peer page");
        assert_eq!((second.total(), second.index()), (2, 2));
        assert_eq!(
            second
                .peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![false]
        );

        // The published list keeps the connection state and an opaque identity
        // per peer. The address stays inside the opaque value because the
        // `0B 83` body needs it, and the name is dropped while parsing.
        let list = DualConnectionsPeers::from_pages(vec![first.clone(), second.clone()]);
        assert_eq!(list.len(), 3);
        assert!(!list.is_empty());
        assert_eq!(
            list.peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true, false, false]
        );
        // The command body is opaque: its `Debug` form prints no field, and the
        // public API exposes no bytes. The raw frame hook is compiled only with
        // the internal `peer-frame-internals` feature, so the gated test below,
        // which runs when the session enables the feature, is the only one that
        // unwraps the address. The `compile_fail` doctest on `PeerCommandBody`
        // covers a build whose feature set leaves the hook out; it is not a
        // barrier against a crate that also depends on the session, because
        // Cargo feature unification compiles the hook for the whole graph.
        let second_id = list.peer_id(1).expect("position one has an identity");
        let body = list
            .peer_command_body(second_id)
            .expect("position one has a command body");
        assert_eq!(format!("{body:?}"), "<redacted-peer-command-body>");
        // An identity the list does not remember is not addressable.
        let absent = ModelDriver::A3005
            .decode_dual_connections_page(&[1, 1, 0x28, 1, 2, 0x11, 0x22, 0x33, 0x44, 0x88])
            .expect("a one-peer page with an unlisted address");
        let absent_id = absent.peers()[0].id;
        assert_eq!(
            list.peer_command_body(absent_id).err(),
            Some(ModelError::InvalidDualConnectionsPeer)
        );
        assert_eq!(list.slot_of(absent_id), None);
        let remaining = list.without(1).expect("position one is in the list");
        assert_eq!(remaining.len(), 2);
        assert_eq!(
            remaining
                .peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true, false]
        );
        assert_eq!(list.without(3), None);

        // The after-forget page is the fixed re-read the session compares with
        // `without(1)`; it is a separate fixture, not built by the parser under
        // test.
        let after = ModelDriver::A3005
            .decode_dual_connections_page(peer_page_body(A3005_PEERS_AFTER_FORGET))
            .expect("after-forget page");
        assert_eq!((after.total(), after.index()), (1, 1));
        assert_eq!(DualConnectionsPeers::from_pages(vec![after]), remaining);

        // No published page, list or command body formats an address or a name.
        let rendered =
            format!("{first:?}{second:?}{list:?}{remaining:?}{body:?}").to_ascii_lowercase();
        for identifier in [
            "021122334455",
            "021122334466",
            "021122334477",
            "synthetic peer one",
            "synthetic peer two",
            "synthetic peer three",
        ] {
            assert!(
                !rendered.contains(identifier),
                "parsed peer value kept identifier {identifier}"
            );
        }
    }

    // The raw frame hook is compiled only with the internal feature that the
    // session enables. Running `cargo test -p openscl4-models
    // -p openscl4-session` unifies the dependency features, so this test runs
    // there and is skipped by a default `cargo test -p openscl4-models`.
    #[cfg(feature = "peer-frame-internals")]
    #[test]
    fn the_peer_frame_internals_feature_unwraps_the_a3005_peer_address() {
        let first = ModelDriver::A3005
            .decode_dual_connections_page(peer_page_body(A3005_PEERS_PAGE_1))
            .expect("first fixed peer page");
        let second = ModelDriver::A3005
            .decode_dual_connections_page(peer_page_body(A3005_PEERS_PAGE_2))
            .expect("second fixed peer page");
        let list = DualConnectionsPeers::from_pages(vec![first, second]);
        let second_id = list.peer_id(1).expect("position one has an identity");
        assert_eq!(
            list.peer_command_body(second_id)
                .expect("position one has a command body")
                .into_frame_body(),
            [0x02, 0x11, 0x22, 0x33, 0x44, 0x66],
            "only the internal frame hook yields the address"
        );
        let remaining = list.without(1).expect("position one is in the list");
        let first_id = remaining.peer_id(0).expect("position zero has an identity");
        assert_eq!(
            remaining
                .peer_command_body(first_id)
                .expect("position zero has a command body")
                .into_frame_body(),
            [0x02, 0x11, 0x22, 0x33, 0x44, 0x55]
        );
        let third_id = remaining.peer_id(1).expect("position one has an identity");
        assert_eq!(
            remaining
                .peer_command_body(third_id)
                .expect("the third peer has a command body")
                .into_frame_body(),
            [0x02, 0x11, 0x22, 0x33, 0x44, 0x77]
        );
    }

    #[test]
    fn rejects_malformed_peer_pages_and_other_models() {
        for malformed in [
            Vec::new(),
            vec![0, 1],
            vec![2, 0],
            vec![2, 3],
            vec![1u8],
            vec![2, 1, 0x28, 0x01, 1, 2, 3],
            vec![2, 1, 0x28, 0x02, 2, 0x11, 0x22, 0x33, 0x44, 0x55],
            // A record length below the fixed header would desynchronize the
            // page, so it is rejected instead of clamped.
            vec![1, 1, 0x07, 0x01, 2, 3, 4, 5, 6, 7, 8],
            vec![1, 1, 0x00, 0x01, 2, 3, 4, 5, 6, 7, 8],
        ] {
            assert_eq!(
                ModelDriver::A3005.decode_dual_connections_page(&malformed),
                Err(ModelError::InvalidDualConnectionsPage),
                "malformed body {malformed:?}"
            );
        }
        // An empty list is one valid page that carries no devices.
        let empty = ModelDriver::A3005
            .decode_dual_connections_page(&[1, 1])
            .expect("an empty page is valid");
        assert_eq!((empty.total(), empty.index()), (1, 1));
        assert!(empty.is_empty());
        assert_eq!(empty.peers(), Vec::new());

        for model in [
            ModelDriver::A3004,
            ModelDriver::A3028,
            ModelDriver::A3029,
            ModelDriver::A3033,
            ModelDriver::A3949,
        ] {
            assert!(
                !model.capabilities().dual_connections_peer_read,
                "{} does not read the peer list in this driver set",
                model.code()
            );
            assert!(
                !model.capabilities().dual_connections_peer_forget,
                "{} does not forget peers in this driver set",
                model.code()
            );
            assert_eq!(
                model.decode_dual_connections_page(peer_page_body(A3005_PEERS_PAGE_2)),
                Err(ModelError::InvalidDualConnectionsPage),
                "{} decoded an A3005 peer page",
                model.code()
            );
        }

        // The A3062 registers the same `0B 01` page container and the `0B 83`
        // forget action, so it decodes a page of the shared layout.
        assert!(ModelDriver::A3062.capabilities().dual_connections_peer_read);
        assert!(
            ModelDriver::A3062
                .capabilities()
                .dual_connections_peer_forget
        );
        ModelDriver::A3062
            .decode_dual_connections_page(peer_page_body(A3005_PEERS_PAGE_2))
            .expect("the A3062 decodes a shared peer page");

        // The list-based confirmation of the connect and disconnect actions is
        // admitted for every peer-list model: their legacy drivers register the
        // shared dual-connections module that performs them without a response.
        for model in [
            ModelDriver::A3005,
            ModelDriver::A3035,
            ModelDriver::A3040,
            ModelDriver::A3062,
            ModelDriver::A3953,
            ModelDriver::A3954,
            ModelDriver::A3957,
            ModelDriver::D1202,
            ModelDriver::D1202C,
        ] {
            assert!(
                model.capabilities().dual_connections_peer_connect,
                "{} confirms peer actions from a fresh list",
                model.code()
            );
        }
        // A model that publishes no peer-list read has no confirmation contract
        // at all, so it keeps the typed rejection.
        assert!(
            !ModelDriver::A3004
                .capabilities()
                .dual_connections_peer_connect,
            "the A3004 keeps rejecting the unconfirmed peer actions"
        );
    }

    #[test]
    fn reads_the_derived_a3033_state() {
        let model = ModelDriver::A3033;
        let body = state_body(A3033_STATE);
        assert_eq!(body.len(), 34);
        let state = model.decode_confirmed_state(body).expect("reference state");
        assert_eq!(state.model, model);
        assert_eq!(state.battery.device, Some(80));
        assert_eq!(
            state.firmware_device.map(|firmware| firmware.to_string()),
            Some("01.21".to_owned())
        );
        assert_eq!(state.sound_mode, None);
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            })
        );
        assert_eq!(state.wearing_detection, Some(true));
        assert_eq!(state.dual_connections, None);
    }

    #[test]
    fn confirmed_layouts_require_the_measured_body_lengths() {
        for (model, fixture, expected) in [
            (ModelDriver::A3004, A3004_STATE, 61),
            (ModelDriver::A3005, A3005_STATE, 55),
            (ModelDriver::A3033, A3033_STATE, 34),
        ] {
            let body = state_body(fixture);
            assert_eq!(body.len(), expected);
            assert!(model.decode_confirmed_state(body).is_some());
            let mut extra = body.to_vec();
            extra.push(0);
            assert!(
                model.decode_confirmed_state(&extra).is_none(),
                "{} accepted a trailing byte",
                model.code()
            );
        }
    }

    #[test]
    fn rejects_a_state_whose_serial_names_a_different_code() {
        let a3004 = ModelDriver::A3004.decode_confirmed_state(state_body(A3004_STATE));
        assert!(a3004.is_some());
        let other_serial = {
            let mut body = state_body(A3004_STATE).to_vec();
            body[7..23].copy_from_slice(b"3005TEST00000000");
            body
        };
        assert!(
            ModelDriver::A3004
                .decode_confirmed_state(&other_serial)
                .is_none()
        );
        let a3033 = {
            let mut body = state_body(A3033_STATE).to_vec();
            body[17..33].copy_from_slice(b"9999UNKNOWN00000");
            body
        };
        assert_eq!(
            registry::identify_state(&a3033),
            Err(ModelError::UnknownModel)
        );
    }

    #[test]
    fn a3004_writes_the_ambient_mode_and_keeps_the_captured_controls() {
        let state = ModelDriver::A3004
            .decode_confirmed_state(state_body(A3004_STATE))
            .expect("captured state");
        assert_eq!(
            state.a3004_sound_mode_write(SoundMode::Normal),
            Ok([0x02, 0x3f, 0x02, 0xff])
        );
        assert_eq!(
            state.a3004_sound_mode_write(SoundMode::NoiseCanceling),
            Ok([0x00, 0x3f, 0x02, 0xff])
        );
        assert_eq!(
            state.a3004_sound_mode_write(SoundMode::AirplaneMode),
            Err(ModelError::InvalidSoundModeWrite)
        );
        assert!(state.model.capabilities().ambient_sound_mode_write);
        assert!(!state.model.capabilities().auto_power_off_write);
    }

    #[test]
    fn a3004_writes_the_ten_band_curve_with_its_drc_block() {
        let state = ModelDriver::A3004
            .decode_confirmed_state(state_body(A3004_STATE))
            .expect("captured state");
        assert_eq!(
            state
                .model
                .equalizer_write_body(drc_curve(), state_body(A3004_STATE)),
            Ok(LEGACY_DRC_BODY.to_vec())
        );
        assert_eq!(state.model.equalizer_command(), EQUALIZER_WITH_DRC_COMMAND);
        assert_eq!(state.model.equalizer_bands(), 10);
        assert_eq!(
            state
                .model
                .equalizer_write_body(signature_curve(), state_body(A3004_STATE)),
            Ok(signature_body().to_vec())
        );
    }

    #[test]
    fn a3005_writes_the_curve_the_dual_connections_flag_and_auto_power_off() {
        let state = ModelDriver::A3005
            .decode_confirmed_state(state_body(A3005_STATE))
            .expect("captured state");
        assert_eq!(state.model.equalizer_command(), EQUALIZER_WITH_DRC_COMMAND);
        assert_eq!(
            state
                .model
                .equalizer_write_body(drc_curve(), state_body(A3005_STATE)),
            Ok(LEGACY_DRC_BODY.to_vec())
        );
        assert_eq!(state.dual_connections_write(false), Ok([0x00]));
        assert_eq!(state.dual_connections_write(true), Ok([0x01]));
        assert_eq!(DUAL_CONNECTIONS_COMMAND, [0x0b, 0x84]);
        let disabled = state
            .auto_power_off_write(openscl4_models::AutoPowerOffSetting::Disabled)
            .expect("supported disable");
        assert_eq!(disabled.body(), [0x00, 0x01]);
        assert_eq!(
            disabled.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 1,
            }
        );
        let enabled = state
            .auto_power_off_write(openscl4_models::AutoPowerOffSetting::Enabled(3))
            .expect("last supported duration");
        assert_eq!(enabled.body(), [0x01, 0x03]);
        assert_eq!(
            enabled.expected(),
            AutoPowerOff {
                enabled: true,
                duration: 3,
            }
        );
        for index in [4, 5, u8::MAX] {
            assert_eq!(
                state.auto_power_off_write(openscl4_models::AutoPowerOffSetting::Enabled(index)),
                Err(ModelError::InvalidAutoPowerOffWrite)
            );
        }
        assert!(state.model.capabilities().dual_connections_write);
        assert!(state.model.capabilities().auto_power_off_write);
        assert!(!state.model.capabilities().ambient_sound_mode_write);
    }

    #[test]
    fn a3005_reports_unrecognized_flags_as_unconfirmed() {
        for (offset, value) in [(A3005_DUAL_CONNECTIONS, 2), (A3005_AUTO_POWER_OFF.start, 2)] {
            let mut body = state_body(A3005_STATE).to_vec();
            body[offset] = value;
            let state = ModelDriver::A3005
                .decode_confirmed_state(&body)
                .expect("the rest of the state is still readable");
            if offset == A3005_DUAL_CONNECTIONS {
                assert_eq!(state.dual_connections, None);
                assert_eq!(
                    state.dual_connections_write(false),
                    Err(ModelError::InvalidDualConnectionsWrite)
                );
            } else {
                assert_eq!(state.auto_power_off, None);
                assert_eq!(
                    state.auto_power_off_write(openscl4_models::AutoPowerOffSetting::Disabled),
                    Err(ModelError::InvalidAutoPowerOffWrite)
                );
            }
        }
        let mut body = state_body(A3005_STATE).to_vec();
        body[A3005_AUTO_POWER_OFF.start + 1] = 4;
        let state = ModelDriver::A3005
            .decode_confirmed_state(&body)
            .expect("duration byte is outside the table only");
        assert_eq!(state.auto_power_off, None);
    }

    #[test]
    fn a3033_writes_the_eight_band_curve_and_the_wearing_detection_flag() {
        let state = ModelDriver::A3033
            .decode_confirmed_state(state_body(A3033_STATE))
            .expect("reference state");
        assert_eq!(state.model.equalizer_command(), [0x02, 0x81]);
        assert_eq!(state.model.equalizer_bands(), 8);
        assert_eq!(
            state.model.equalizer_write_body(
                EqualizerSetting {
                    preset_id: 0xfefe,
                    volume_adjustments: LEGACY_EIGHT_BAND_CURVE,
                },
                state_body(A3033_STATE),
            ),
            Ok(LEGACY_EIGHT_BAND_BODY.to_vec())
        );
        assert_eq!(state.wearing_detection_write(false), Ok([0x00]));
        assert_eq!(state.wearing_detection_write(true), Ok([0x01]));
        assert_eq!(WEARING_DETECTION_COMMAND, [0x01, 0x81]);
        assert!(state.model.capabilities().wearing_detection_write);
        assert!(!state.model.capabilities().dual_connections_write);
        assert!(!state.model.capabilities().ambient_sound_mode_write);

        let mut body = state_body(A3033_STATE).to_vec();
        body[A3033_WEARING_DETECTION] = 2;
        let state = ModelDriver::A3033
            .decode_confirmed_state(&body)
            .expect("the rest of the state is still readable");
        assert_eq!(state.wearing_detection, None);
        assert_eq!(
            state.wearing_detection_write(false),
            Err(ModelError::InvalidWearingDetectionWrite)
        );
    }

    #[test]
    fn equalizer_band_offsets_match_the_documented_layouts() {
        assert_eq!(A3004_EQUALIZER_PRESET, 23..25);
        assert_eq!(A3004_EQUALIZER_BANDS, 25..35);
        assert_eq!(A3005_EQUALIZER_PRESET, 23..25);
        assert_eq!(A3005_EQUALIZER_BANDS, 25..35);
        assert_eq!(A3033_EQUALIZER_PRESET, 2..4);
        assert_eq!(A3033_EQUALIZER_BANDS, 4..12);
    }

    #[test]
    fn keeps_the_ten_band_path_for_the_previous_models() {
        assert_eq!(ModelDriver::A3028.equalizer_bands(), 8);
        assert_eq!(ModelDriver::A3062.equalizer_bands(), 10);
        assert_eq!(ModelDriver::A3062.equalizer_command(), [0x03, 0x87]);
        assert_eq!(ModelDriver::A3028.equalizer_command(), [0x02, 0x81]);
    }

    fn drc_curve() -> EqualizerSetting {
        EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: LEGACY_DRC_CURVE,
        }
    }

    fn signature_curve() -> EqualizerSetting {
        EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
        }
    }

    fn signature_body() -> [u8; 22] {
        [
            0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x78, 0x78,
            0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00,
        ]
    }
}
