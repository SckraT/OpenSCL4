#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::{ModelDriver, ModelError, registry};
    use openscl4_protocol::{ChecksumKind, FrameDecoder};

    fn suffix_body(fixture: &[u8]) -> Vec<u8> {
        let mut decoder = FrameDecoder::new(ChecksumKind::Suffix);
        decoder.push(fixture);
        decoder
            .next_frame()
            .expect("valid fixture")
            .expect("one complete frame")
            .body
            .to_vec()
    }

    fn resized(body: &[u8], length: usize) -> Vec<u8> {
        let mut resized = body.to_vec();
        resized.resize(length, 0);
        resized
    }

    #[test]
    fn shared_61_byte_state_checks_a3027_then_a3030_before_a3004() {
        let a3004 = suffix_body(include_bytes!("../../../data/a3004-pilot-state.bin"));
        let a3027 = suffix_body(include_bytes!("../../../data/a3027-state.bin"));
        let a3030 = suffix_body(include_bytes!("../../../data/a3030-state.bin"));
        assert_eq!(a3004.len(), 61);
        assert_eq!(a3027.len(), 61);
        assert_eq!(a3030.len(), 61);
        assert_eq!(registry::identify_state(&a3004), Ok(ModelDriver::A3004));
        assert_eq!(registry::identify_state(&a3027), Ok(ModelDriver::A3027));
        assert_eq!(registry::identify_state(&a3030), Ok(ModelDriver::A3030));

        // A 61-byte body carrying both serial positions is decided by the
        // A3027/A3030 serial at 44-59 before the A3004 serial at 7-22.
        let mut both = a3004.clone();
        both[44..60].copy_from_slice(b"3027TEST00000000");
        assert_eq!(registry::identify_state(&both), Ok(ModelDriver::A3027));
        both[44..60].copy_from_slice(b"3030TEST00000000");
        assert_eq!(registry::identify_state(&both), Ok(ModelDriver::A3030));

        // An unknown tail does not rule out a valid A3004 serial at 7-22.
        let mut a3004_with_unknown_tail = a3004.clone();
        a3004_with_unknown_tail[44..60].copy_from_slice(b"9999UNKNOWN00000");
        assert_eq!(
            registry::identify_state(&a3004_with_unknown_tail),
            Ok(ModelDriver::A3004)
        );

        // The A3027 decoder is tried for every 61-byte body before A3004.
        // When its attempt fails, a body with the A3004 serial still selects
        // A3004; without that serial it stays unknown.
        let mut a3027_shape_with_a3004_serial = a3027.clone();
        a3027_shape_with_a3004_serial[44..60].copy_from_slice(b"9999UNKNOWN00000");
        a3027_shape_with_a3004_serial[7..23].copy_from_slice(b"3004TEST00000000");
        assert_eq!(
            registry::identify_state(&a3027_shape_with_a3004_serial),
            Ok(ModelDriver::A3004)
        );
        let mut a3027_with_unknown_tail = a3027.clone();
        a3027_with_unknown_tail[44..60].copy_from_slice(b"9999UNKNOWN00000");
        assert_eq!(
            registry::identify_state(&a3027_with_unknown_tail),
            Err(ModelError::UnknownModel)
        );

        // The shared family serial chooses the public code, not the source
        // model of the layout.
        let mut a3030_with_a3027_serial = a3030.clone();
        a3030_with_a3027_serial[44..60].copy_from_slice(b"3027TEST00000000");
        assert_eq!(
            registry::identify_state(&a3030_with_a3027_serial),
            Ok(ModelDriver::A3027)
        );
    }

    #[test]
    fn a3949_and_a3951_overlap_at_88_bytes_but_state_discovery_needs_the_a3949_serial() {
        let a3949 = suffix_body(include_bytes!("../../../data/a3949-pilot-state.bin"));
        let a3951 = suffix_body(include_bytes!("../../../data/a3951-state.bin"));
        let a3951_identity = suffix_body(include_bytes!("../../../data/a3951-identity.bin"));
        assert_eq!(a3949.len(), 88);
        assert_eq!(a3951.len(), 84);
        assert_eq!(a3951_identity.len(), 26);
        assert_eq!(
            ModelDriver::identify(&a3951_identity),
            Ok(ModelDriver::A3951)
        );

        assert_eq!(registry::identify_state(&a3949), Ok(ModelDriver::A3949));
        assert_eq!(
            registry::identify_state_hinted(&a3949, Some(ModelDriver::A3951)),
            Ok(ModelDriver::A3949),
            "a hint does not replace the measured A3949 state serial"
        );

        // All documented A3951 state lengths stay unknown from state alone:
        // A3951 is selected only by its separate 01 05 identity response.
        for length in [84, 86, 88] {
            let state = resized(&a3951, length);
            assert_eq!(
                registry::identify_state(&state),
                Err(ModelError::UnknownModel),
                "a {length}-byte A3951 state must not select a driver"
            );
            assert_eq!(
                registry::identify_state_hinted(&state, Some(ModelDriver::A3951)),
                Err(ModelError::UnknownModel),
                "a hint must not make a {length}-byte state discoverable"
            );
        }

        let mut a3949_with_a3951_serial = a3949.clone();
        a3949_with_a3951_serial[16..32].copy_from_slice(b"3951TEST00000000");
        assert_eq!(
            registry::identify_state(&a3949_with_a3951_serial),
            Err(ModelError::UnknownModel)
        );
        assert_eq!(
            registry::identify_state_hinted(&a3949_with_a3951_serial, Some(ModelDriver::A3949)),
            Err(ModelError::UnknownModel)
        );

        // The 88-byte overlap is resolved solely by the serial at 16-31: a
        // shifted A3951 body with that serial is reported as A3949 even when
        // A3951 is hinted, while the 84-byte body never reaches the A3949
        // length guard.
        let mut a3951_84_with_a3949_serial = a3951.clone();
        a3951_84_with_a3949_serial[16..32].copy_from_slice(b"3949TEST00000000");
        assert_eq!(
            registry::identify_state(&a3951_84_with_a3949_serial),
            Err(ModelError::UnknownModel)
        );
        let mut a3951_88_with_a3949_serial = resized(&a3951, 88);
        a3951_88_with_a3949_serial[16..32].copy_from_slice(b"3949TEST00000000");
        assert_eq!(
            registry::identify_state(&a3951_88_with_a3949_serial),
            Ok(ModelDriver::A3949)
        );
        assert_eq!(
            registry::identify_state_hinted(&a3951_88_with_a3949_serial, Some(ModelDriver::A3951)),
            Ok(ModelDriver::A3949),
            "the state serial, not the hint, selects the overlapping layout"
        );
    }

    #[test]
    fn state_length_edges_for_a3004_a3027_a3949_and_a3062_are_fixed() {
        let a3004 = suffix_body(include_bytes!("../../../data/a3004-pilot-state.bin"));
        // 60 bytes is an earlier A3028 layout. Its serial read at 44-59 reaches
        // the truncated A3004 tail before the A3004 length check can run.
        assert_eq!(
            registry::identify_state(&resized(&a3004, 60)),
            Err(ModelError::InvalidIdentity)
        );
        assert_eq!(
            registry::identify_state(&resized(&a3004, 61)),
            Ok(ModelDriver::A3004)
        );
        assert_eq!(
            registry::identify_state(&resized(&a3004, 62)),
            Err(ModelError::UnknownModel)
        );

        let a3027 = suffix_body(include_bytes!("../../../data/a3027-state.bin"));
        assert_eq!(
            registry::identify_state(&resized(&a3027, 60)),
            Err(ModelError::UnknownModel)
        );
        assert_eq!(
            registry::identify_state(&resized(&a3027, 61)),
            Ok(ModelDriver::A3027)
        );
        assert_eq!(
            registry::identify_state(&resized(&a3027, 62)),
            Ok(ModelDriver::A3027)
        );
        assert_eq!(
            registry::identify_state(&resized(&a3027, 63)),
            Err(ModelError::UnknownModel)
        );

        // A3949 discovery has a lower bound of 88 bytes but no upper bound.
        let a3949 = suffix_body(include_bytes!("../../../data/a3949-pilot-state.bin"));
        assert_eq!(
            registry::identify_state(&resized(&a3949, 87)),
            Err(ModelError::UnknownModel)
        );
        for length in [88, 89, 120] {
            assert_eq!(
                registry::identify_state(&resized(&a3949, length)),
                Ok(ModelDriver::A3949),
                "A3949 discovery accepts {length} bytes"
            );
        }

        // A3062 discovery also accepts trailing bytes after its measured state.
        let a3062 = suffix_body(include_bytes!("../../../data/a3062-pilot-state.bin"));
        assert_eq!(
            registry::identify_state(&resized(&a3062, 94)),
            Err(ModelError::UnknownModel)
        );
        for length in [95, 96, 120] {
            assert_eq!(
                registry::identify_state(&resized(&a3062, length)),
                Ok(ModelDriver::A3062),
                "A3062 discovery accepts {length} bytes"
            );
        }
        assert!(
            ModelDriver::A3062
                .decode_confirmed_state(&resized(&a3062, 96))
                .is_none(),
            "discovery must stay wider than the confirmed write layout"
        );
    }

    #[test]
    fn space_and_dual_battery_discovery_read_the_serial_outside_the_confirmed_layout() {
        let a3035 = suffix_body(include_bytes!("../../../data/a3035-state-reference.bin"));
        assert_eq!(a3035.len(), 95);
        assert_eq!(
            registry::identify_state(&resized(&a3035, 94)),
            Err(ModelError::UnknownModel)
        );
        assert_eq!(registry::identify_state(&a3035), Ok(ModelDriver::A3035));
        assert_eq!(
            registry::identify_state(&resized(&a3035, 142)),
            Ok(ModelDriver::A3035),
            "the serial prefix at 7-22 selects A3035 before A3040's length"
        );
        assert!(
            ModelDriver::A3035
                .decode_confirmed_state(&resized(&a3035, 142))
                .is_none()
        );

        let a3040 = suffix_body(include_bytes!("../../../data/a3040-state-reference.bin"));
        assert_eq!(a3040.len(), 142);
        assert_eq!(
            registry::identify_state(&resized(&a3040, 94)),
            Err(ModelError::UnknownModel)
        );
        assert_eq!(
            registry::identify_state(&resized(&a3040, 95)),
            Ok(ModelDriver::A3040),
            "A3040 is selected through the shared a3035::state_serial entry point"
        );
        assert_eq!(registry::identify_state(&a3040), Ok(ModelDriver::A3040));
        assert!(
            ModelDriver::A3040
                .decode_confirmed_state(&resized(&a3040, 95))
                .is_none()
        );

        let a3936 = suffix_body(include_bytes!("../../../data/a3936-pilot-state.bin"));
        assert_eq!(a3936.len(), 143);
        assert_eq!(
            registry::identify_state(&resized(&a3936, 31)),
            Err(ModelError::UnknownModel)
        );
        assert_eq!(
            registry::identify_state(&resized(&a3936, 32)),
            Ok(ModelDriver::A3936),
            "the dual-battery branch reads the serial at 16-31 without a length guard"
        );
        assert_eq!(
            registry::identify_state(&resized(&a3936, 144)),
            Ok(ModelDriver::A3936)
        );
        assert!(
            ModelDriver::A3936
                .decode_confirmed_state(&resized(&a3936, 32))
                .is_none()
        );
    }

    #[test]
    fn shared_70_byte_state_tries_a3028_before_the_paired_a3330_layout() {
        let a3330 = suffix_body(include_bytes!("../../../data/a3330-paired-state.bin"));
        assert_eq!(a3330.len(), 70);
        assert_eq!(&a3330[14..30], b"3330TEST00000000");
        assert_eq!(registry::identify_state(&a3330), Ok(ModelDriver::A3330));

        let mut a3330_with_a3028_tail = a3330.clone();
        a3330_with_a3028_tail[44..60].copy_from_slice(b"3028TEST00000000");
        assert_eq!(
            registry::identify_state(&a3330_with_a3028_tail),
            Ok(ModelDriver::A3028),
            "the 70-byte A3028 branch runs before the paired layout"
        );

        // A tail that does not name A3028/A3029 falls through to the paired
        // decoder, which reads the serial at 14-29.
        let mut a3330_with_a3330_tail = a3330.clone();
        a3330_with_a3330_tail[44..60].copy_from_slice(b"3330TEST00000000");
        assert_eq!(
            registry::identify_state(&a3330_with_a3330_tail),
            Ok(ModelDriver::A3330)
        );
        let mut a3330_with_unknown_tail = a3330.clone();
        a3330_with_unknown_tail[44..60].copy_from_slice(b"9999UNKNOWN00000");
        assert_eq!(
            registry::identify_state(&a3330_with_unknown_tail),
            Ok(ModelDriver::A3330)
        );

        let mut a3028_70 = vec![0; 70];
        a3028_70[44..60].copy_from_slice(b"3028TEST00000000");
        assert_eq!(registry::identify_state(&a3028_70), Ok(ModelDriver::A3028));
    }

    #[test]
    fn identity_discovery_accepts_26_bytes_and_only_a3954_may_use_31() {
        let a3951_identity = suffix_body(include_bytes!("../../../data/a3951-identity.bin"));
        let a3031_identity = suffix_body(include_bytes!("../../../data/a3031-identity.bin"));
        assert_eq!(a3951_identity.len(), 26);
        assert_eq!(a3031_identity.len(), 26);
        assert_eq!(
            ModelDriver::identify(&a3951_identity),
            Ok(ModelDriver::A3951)
        );
        assert_eq!(
            ModelDriver::identify(&a3031_identity),
            Ok(ModelDriver::A3031)
        );

        let a3954_26 = b"04.2904.29A3954DEMO0000000";
        let a3954_31 = b"04.3004.303954TEST0000000002.58";
        assert_eq!(a3954_26.len(), 26);
        assert_eq!(a3954_31.len(), 31);
        assert_eq!(ModelDriver::identify(a3954_26), Ok(ModelDriver::A3954));
        assert_eq!(ModelDriver::identify(a3954_31), Ok(ModelDriver::A3954));

        let a3951_31 = b"04.3004.303951TEST0000000002.58";
        assert_eq!(a3951_31.len(), 31);
        assert_eq!(
            ModelDriver::identify(a3951_31),
            Err(ModelError::InvalidIdentity),
            "only A3954 has a measured 31-byte identity"
        );

        for length in [25, 27, 30, 32] {
            assert_eq!(
                ModelDriver::identify(&vec![b'A'; length]),
                Err(ModelError::InvalidIdentity),
                "an identity body of {length} bytes is not reviewed"
            );
        }
        let mut too_long = a3954_31.to_vec();
        too_long.push(b'X');
        assert_eq!(too_long.len(), 32);
        assert_eq!(
            ModelDriver::identify(&too_long),
            Err(ModelError::InvalidIdentity)
        );
    }

    #[test]
    fn the_d1202_family_state_is_ambiguous_until_a_confirmed_code_hint_is_supplied() {
        let d1202 = suffix_body(include_bytes!("../../../data/d1202-pilot-state.bin"));
        assert_eq!(d1202.len(), 152);
        assert_eq!(
            registry::identify_state(&d1202),
            Err(ModelError::AmbiguousModel)
        );
        assert_eq!(
            registry::identify_state_hinted(&d1202, Some(ModelDriver::A3949)),
            Err(ModelError::AmbiguousModel),
            "an unrelated hint is not a family discriminator"
        );
        assert_eq!(
            registry::identify_state_hinted(&d1202, Some(ModelDriver::D1202)),
            Ok(ModelDriver::D1202)
        );
        assert_eq!(
            registry::identify_state_hinted(&d1202, Some(ModelDriver::D1202C)),
            Ok(ModelDriver::D1202C)
        );
        assert_eq!(
            registry::identify_state_hinted(&resized(&d1202, 151), Some(ModelDriver::D1202)),
            Err(ModelError::UnknownModel),
            "the family branch still requires the measured 152-byte layout"
        );
    }
}
