#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{num::NonZeroUsize, time::Duration};

    use openscl4_diagnostics::{CaptureOutcome, UndecodedFrame, WireTap};
    use openscl4_models::ModelDriver;
    use openscl4_protocol::{
        ChecksumKind, DecodeError, Direction, Frame, FrameDecoder, encode_frame, encode_frame_with,
    };

    fn decode(bytes: &[u8]) -> Frame {
        decode_with(ChecksumKind::Suffix, bytes)
    }

    fn decode_with(checksum: ChecksumKind, bytes: &[u8]) -> Frame {
        let mut decoder = FrameDecoder::new(checksum);
        decoder.push(bytes);
        decoder.next_frame().unwrap().unwrap()
    }

    fn make_frame(direction: Direction, command: [u8; 2], body: &[u8]) -> Frame {
        decode(&encode_frame(direction, command, body).unwrap())
    }

    #[test]
    fn captures_only_while_enabled() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        let state = decode(include_bytes!("../../../data/a3954-pilot-state.bin"));
        let model = Some(ModelDriver::A3954);

        tap.record_frame(Duration::ZERO, model, ChecksumKind::Suffix, &state);
        assert_eq!(tap.records().len(), 0);

        tap.set_enabled(true);
        tap.record_frame(
            Duration::from_millis(1),
            model,
            ChecksumKind::Suffix,
            &state,
        );
        tap.set_enabled(false);
        tap.record_frame(
            Duration::from_millis(2),
            model,
            ChecksumKind::Suffix,
            &state,
        );

        assert_eq!(tap.records().len(), 1);
        assert_eq!(
            tap.records().next().unwrap().metadata.elapsed,
            Duration::from_millis(1)
        );
    }

    #[test]
    fn clears_device_and_case_serials_before_preserving_a_valid_frame() {
        let mut tap = WireTap::new(NonZeroUsize::new(1).unwrap());
        let fixture = decode(include_bytes!("../../../data/a3954-pilot-state.bin"));
        let mut body = fixture.body.to_vec();
        body[16..32].copy_from_slice(b"3954SERIALABC123");
        body[38..44].copy_from_slice(b"CASE12");
        let frame = make_frame(Direction::Inbound, [0x01, 0x01], &body);

        tap.set_enabled(true);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &frame,
        );

        let record = tap.records().next().unwrap();
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        assert_eq!(record.metadata.length, 175);
        let sanitized = decode(record.frame_bytes().unwrap());
        body[16..32].fill(0);
        body[38..44].fill(0);
        assert_eq!(sanitized.body.as_ref(), body);
        let debug = format!("{tap:?}");
        assert!(!debug.contains("3954SERIALABC123"));
        assert!(!debug.contains("CASE12"));
    }

    #[test]
    fn clears_state_serials_for_the_other_reviewed_models() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        for (model, fixture, start) in [
            (
                ModelDriver::A3062,
                include_bytes!("../../../data/a3062-pilot-state.bin").as_slice(),
                7,
            ),
            (
                ModelDriver::A3949,
                include_bytes!("../../../data/a3949-pilot-state.bin").as_slice(),
                16,
            ),
        ] {
            let frame = decode(fixture);
            tap.record_frame(Duration::ZERO, Some(model), ChecksumKind::Suffix, &frame);
            let record = tap.records().last().unwrap();
            let sanitized = decode(record.frame_bytes().unwrap());
            let mut expected = frame.body.to_vec();
            expected[start..start + 16].fill(0);
            assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
            assert_eq!(sanitized.body.as_ref(), expected);
        }
    }

    #[test]
    fn clears_state_serials_for_the_liberty_models() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        for (model, fixture) in [
            (
                ModelDriver::A3953,
                include_bytes!("../../../data/a3953-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3957,
                include_bytes!("../../../data/a3957-pilot-state.bin").as_slice(),
            ),
        ] {
            let frame = decode(fixture);
            tap.record_frame(Duration::ZERO, Some(model), ChecksumKind::Suffix, &frame);
            let record = tap.records().last().unwrap();
            assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
            let sanitized = decode(record.frame_bytes().unwrap());
            let mut expected = frame.body.to_vec();
            expected[16..32].fill(0);
            assert_eq!(sanitized.body.as_ref(), expected);
        }
        let debug = format!("{tap:?}");
        assert!(!debug.contains("3953TEST00000000"));
        assert!(!debug.contains("3957TEST00000000"));
    }

    #[test]
    fn retains_metadata_for_unconfirmed_liberty_states() {
        let mut tap = WireTap::new(NonZeroUsize::new(3).unwrap());
        tap.set_enabled(true);
        // A state body of the other model's measured length.
        let a3957 = decode(include_bytes!("../../../data/a3957-pilot-state.bin"));
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3953),
            ChecksumKind::Suffix,
            &a3957,
        );
        let a3953 = decode(include_bytes!("../../../data/a3953-pilot-state.bin"));
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3957),
            ChecksumKind::Suffix,
            &a3953,
        );
        // A confirmed length carrying the other model's serial prefix.
        let mut contradictory = a3953.body.to_vec();
        contradictory[16..32].copy_from_slice(b"3957TEST00000000");
        let frame = make_frame(Direction::Inbound, [0x01, 0x01], &contradictory);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3953),
            ChecksumKind::Suffix,
            &frame,
        );

        for record in tap.records() {
            assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
            assert!(record.frame_bytes().is_none());
        }
    }
    #[test]
    fn clears_the_q20i_q11i_and_life2neo_state_serials() {
        let fixtures = [
            (
                ModelDriver::A3004,
                include_bytes!("../../../data/a3004-pilot-state.bin").as_slice(),
                7,
            ),
            (
                ModelDriver::A3005,
                include_bytes!("../../../data/a3005-pilot-state.bin").as_slice(),
                7,
            ),
            (
                ModelDriver::A3033,
                include_bytes!("../../../data/a3033-pilot-state.bin").as_slice(),
                17,
            ),
        ];
        let mut tap = WireTap::new(NonZeroUsize::new(fixtures.len()).unwrap());
        tap.set_enabled(true);
        for (model, fixture, start) in fixtures {
            let frame = decode(fixture);
            tap.record_frame(Duration::ZERO, Some(model), ChecksumKind::Suffix, &frame);
            let record = tap.records().last().unwrap();
            assert_eq!(
                record.metadata.outcome,
                CaptureOutcome::Sanitized,
                "{} state is sanitized",
                model.code()
            );
            assert_eq!(record.metadata.length, frame.body.len() + 10);
            let sanitized = decode(record.frame_bytes().unwrap());
            let mut expected = frame.body.to_vec();
            expected[start..start + 16].fill(0);
            assert_eq!(
                sanitized.body.as_ref(),
                expected,
                "{} serial is cleared",
                model.code()
            );
        }
        let debug = format!("{tap:?}");
        for serial in ["3004TEST00000000", "3005TEST00000000", "3033TEST00000000"] {
            assert!(!debug.contains(serial), "the export keeps no serial");
        }
    }

    #[test]
    fn clears_state_serials_for_the_dual_state_family() {
        let mut tap = WireTap::new(NonZeroUsize::new(4).unwrap());
        tap.set_enabled(true);
        for (model, fixture, serial) in [
            (
                ModelDriver::A3944,
                include_bytes!("../../../data/a3944-pilot-state.bin").as_slice(),
                "3944TEST00000000",
            ),
            (
                ModelDriver::A3945,
                include_bytes!("../../../data/a3945-pilot-state.bin").as_slice(),
                "3945TEST00000000",
            ),
            (
                ModelDriver::A3948,
                include_bytes!("../../../data/a3948-pilot-state.bin").as_slice(),
                "3948TEST00000000",
            ),
            (
                ModelDriver::A3959,
                include_bytes!("../../../data/a3959-pilot-state.bin").as_slice(),
                "3959TEST00000000",
            ),
        ] {
            let frame = decode(fixture);
            tap.record_frame(Duration::ZERO, Some(model), ChecksumKind::Suffix, &frame);
            let record = tap.records().last().unwrap();
            assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
            assert_eq!(record.metadata.length, fixture.len());
            let sanitized = decode(record.frame_bytes().unwrap());
            let mut expected = frame.body.to_vec();
            expected[16..32].fill(0);
            assert_eq!(sanitized.body.as_ref(), expected);
            let debug = format!("{tap:?}");
            assert!(!debug.contains(serial), "{} serial leaked", model.code());
        }
    }

    /// Regression: the review reproduced A3944 keeping a synthetic tail as
    /// `Sanitized`. Only the complete measured layout is sanitized; every
    /// unverified format is archived as metadata only.
    #[test]
    fn sanitizes_only_the_complete_dual_state_layouts() {
        let mut tap = WireTap::new(NonZeroUsize::new(6).unwrap());
        tap.set_enabled(true);
        let fixture = decode(include_bytes!("../../../data/a3944-pilot-state.bin"));

        // The complete measured response is sanitized with its serial masked.
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3944),
            ChecksumKind::Suffix,
            &fixture,
        );
        let record = tap.records().last().unwrap();
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        let sanitized = decode(record.frame_bytes().unwrap());
        let mut expected = fixture.body.to_vec();
        expected[16..32].fill(0);
        assert_eq!(sanitized.body.as_ref(), expected);
        assert!(!format!("{tap:?}").contains("3944TEST00000000"));

        // The parser prefix alone is not a measured layout.
        let prefix = make_frame(Direction::Inbound, [0x01, 0x01], &fixture.body[..73]);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3944),
            ChecksumKind::Suffix,
            &prefix,
        );
        let record = tap.records().last().unwrap();
        assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
        assert!(record.frame_bytes().is_none());

        // A synthetic tail on top of the measured body must not be kept.
        let mut extended_body = fixture.body.to_vec();
        extended_body.extend_from_slice(b"SYNTHETIC-TAIL");
        let extended = make_frame(Direction::Inbound, [0x01, 0x01], &extended_body);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3944),
            ChecksumKind::Suffix,
            &extended,
        );
        let record = tap.records().last().unwrap();
        assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
        assert!(record.frame_bytes().is_none());

        // A body whose serial names another model stays metadata-only.
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3945),
            ChecksumKind::Suffix,
            &fixture,
        );
        assert_eq!(
            tap.records().last().unwrap().metadata.outcome,
            CaptureOutcome::MetadataOnly
        );

        // A confirmed state recorded under an unrelated model stays metadata-only.
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &fixture,
        );
        assert_eq!(
            tap.records().last().unwrap().metadata.outcome,
            CaptureOutcome::MetadataOnly
        );
    }

    #[test]
    fn clears_the_sleep_a30_serial_and_unidentified_identifier_block() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        let fixture = decode(include_bytes!("../../../data/d1301-post-sleep-pause.bin"));
        assert_eq!(fixture.body.len(), 150);

        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::D1301),
            ChecksumKind::Suffix,
            &fixture,
        );
        let record = tap.records().last().unwrap();
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        assert_eq!(record.metadata.length, 160);
        let sanitized = decode(record.frame_bytes().unwrap());
        let mut expected = fixture.body.to_vec();
        expected[14..36].fill(0);
        assert_eq!(sanitized.body.as_ref(), expected);
        let debug = format!("{tap:?}");
        assert!(!debug.contains("1301TEST00000000"));

        // A confirmed model with another state length keeps metadata only.
        let mut unexpected = fixture.body.to_vec();
        unexpected.push(0);
        let unexpected = make_frame(Direction::Inbound, [0x01, 0x01], &unexpected);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::D1301),
            ChecksumKind::Suffix,
            &unexpected,
        );
        let record = tap.records().last().unwrap();
        assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
        assert!(record.frame_bytes().is_none());
    }

    #[test]
    fn clears_the_d1202_family_state_serial_for_both_public_codes() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        for (model, fixture) in [
            (
                ModelDriver::D1202,
                include_bytes!("../../../data/d1202-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::D1202C,
                include_bytes!("../../../data/d1202c-pilot-state.bin").as_slice(),
            ),
        ] {
            let frame = decode(fixture);
            assert_eq!(frame.body.len(), 152);
            tap.record_frame(Duration::ZERO, Some(model), ChecksumKind::Suffix, &frame);
            let record = tap.records().last().unwrap();
            let sanitized = decode(record.frame_bytes().unwrap());
            let mut expected = frame.body.to_vec();
            expected[16..32].fill(0);
            assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
            assert_eq!(record.metadata.length, 162);
            assert_eq!(sanitized.body.as_ref(), expected);
        }
        let debug = format!("{tap:?}");
        assert!(!debug.contains("1202TEST00000000"));

        // The shared state serial is only cleared for the measured layout.
        let frame = decode(include_bytes!("../../../data/d1202-pilot-state.bin"));
        let truncated = make_frame(
            Direction::Inbound,
            [0x01, 0x01],
            &frame.body[..frame.body.len() - 1],
        );
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::D1202),
            ChecksumKind::Suffix,
            &truncated,
        );
        let record = tap.records().last().unwrap();
        assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
        assert!(record.frame_bytes().is_none());
    }

    #[test]
    fn keeps_d1202_peer_pages_metadata_only_and_masks_the_forget_address() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        let page = decode(include_bytes!("../../../data/d1202-peers-page-1.bin"));
        assert_eq!(page.command, [0x0b, 0x01]);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::D1202),
            ChecksumKind::Suffix,
            &page,
        );
        let forget = make_frame(Direction::Outbound, [0x0b, 0x83], &[2, 17, 34, 51, 68, 102]);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::D1202),
            ChecksumKind::Suffix,
            &forget,
        );

        let mut records = tap.records();
        // The peer page carries synthetic addresses and names, so only its
        // metadata is retained.
        let page = records.next().unwrap();
        assert_eq!(page.metadata.outcome, CaptureOutcome::MetadataOnly);
        assert!(page.frame_bytes().is_none());
        // The forget body carries the peer address; it is cleared before the
        // sanitized frame is retained.
        let forget = records.next().unwrap();
        assert_eq!(forget.metadata.outcome, CaptureOutcome::Sanitized);
        assert_eq!(decode(forget.frame_bytes().unwrap()).body.as_ref(), [0; 6]);
    }

    #[test]
    fn clears_identity_serial_and_outbound_mac_addresses() {
        let mut tap = WireTap::new(NonZeroUsize::new(4).unwrap());
        tap.set_enabled(true);

        let identity = make_frame(
            Direction::Inbound,
            [0x01, 0x05],
            b"04.2904.293954SERIALABC12302.58",
        );
        tap.record_frame(Duration::ZERO, None, ChecksumKind::Suffix, &identity);
        for command in [0x81, 0x82, 0x83] {
            let mac = make_frame(Direction::Outbound, [0x0b, command], b"MAC123");
            tap.record_frame(Duration::ZERO, None, ChecksumKind::Suffix, &mac);
        }

        let mut records = tap.records();
        let identity = decode(records.next().unwrap().frame_bytes().unwrap());
        assert_eq!(&identity.body[..10], b"04.2904.29");
        assert_eq!(&identity.body[10..26], [0; 16]);
        assert_eq!(&identity.body[26..], b"02.58");
        for record in records {
            assert_eq!(decode(record.frame_bytes().unwrap()).body.as_ref(), [0; 6]);
        }
        let debug = format!("{tap:?}");
        assert!(!debug.contains("3954SERIALABC123"));
        assert!(!debug.contains("MAC123"));
    }

    #[test]
    fn retains_metadata_for_unconfirmed_unknown_and_incomplete_layouts() {
        let mut tap = WireTap::new(NonZeroUsize::new(8).unwrap());
        tap.set_enabled(true);
        let state = decode(include_bytes!("../../../data/a3954-pilot-state.bin"));
        tap.record_frame(Duration::ZERO, None, ChecksumKind::Suffix, &state);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3949),
            ChecksumKind::Suffix,
            &state,
        );

        let mut body = state.body.to_vec();
        body[16..32].copy_from_slice(b"UNKNOWNMODEL1234");
        let unverified = make_frame(Direction::Inbound, [0x01, 0x01], &body);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &unverified,
        );

        let truncated = make_frame(Direction::Inbound, [0x01, 0x01], &state.body[..37]);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &truncated,
        );
        let unexpected = make_frame(Direction::Outbound, [0x0b, 0x81], b"MAC123EXTRA");
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &unexpected,
        );
        let unknown = make_frame(Direction::Inbound, [0x0b, 0x01], b"MAC123ALSO");
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &unknown,
        );

        tap.record_undecoded(
            Duration::ZERO,
            Direction::Inbound,
            42,
            UndecodedFrame::Incomplete,
        );
        tap.record_undecoded(
            Duration::ZERO,
            Direction::Inbound,
            43,
            UndecodedFrame::Rejected(DecodeError::ChecksumMismatch),
        );

        let mut records = tap.records();
        for record in records.by_ref().take(6) {
            assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
            assert!(record.metadata.command.is_some());
            assert!(record.frame_bytes().is_none());
        }
        let incomplete = records.next().unwrap();
        assert_eq!(incomplete.metadata.outcome, CaptureOutcome::Incomplete);
        assert_eq!(incomplete.metadata.length, 42);
        assert!(incomplete.metadata.command.is_none());
        assert!(incomplete.frame_bytes().is_none());
        let rejected = records.next().unwrap();
        assert_eq!(
            rejected.metadata.outcome,
            CaptureOutcome::Rejected(DecodeError::ChecksumMismatch)
        );
        assert_eq!(rejected.metadata.length, 43);
        assert!(rejected.metadata.command.is_none());
        assert!(rejected.frame_bytes().is_none());
    }

    #[test]
    fn a3116_frames_keep_their_checksum_less_framing() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        // The measured A3116 `01 01` request: nine header bytes and no checksum.
        let request = decode_with(ChecksumKind::None, b"\x08\xee\0\0\0\x01\x01\x09\0");
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3116),
            ChecksumKind::None,
            &request,
        );
        // The targeted voice prompt read has no reviewed payload layout, so only
        // its metadata is retained; the declared length still counts the
        // checksum-less nine-byte header and the one-byte body.
        let voice_prompt = decode_with(
            ChecksumKind::None,
            include_bytes!("../../../data/a3116-voice-prompt-on.bin"),
        );
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3116),
            ChecksumKind::None,
            &voice_prompt,
        );

        let mut records = tap.records();
        let request = records.next().unwrap();
        assert_eq!(request.metadata.outcome, CaptureOutcome::Sanitized);
        assert_eq!(
            request.metadata.length, 9,
            "the wire length must stay the declared nine-byte A3116 frame"
        );
        assert_eq!(
            request.frame_bytes(),
            Some(b"\x08\xee\0\0\0\x01\x01\x09\0".as_slice()),
            "the sanitized request must keep the checksum-less framing"
        );
        let voice_prompt = records.next().unwrap();
        assert_eq!(voice_prompt.metadata.outcome, CaptureOutcome::MetadataOnly);
        assert_eq!(voice_prompt.metadata.length, 10);
        assert!(voice_prompt.frame_bytes().is_none());
    }

    #[test]
    fn a3116_state_is_published_checksum_less_with_the_serial_cleared() {
        let mut tap = WireTap::new(NonZeroUsize::new(1).unwrap());
        tap.set_enabled(true);
        let frame = decode_with(
            ChecksumKind::None,
            include_bytes!("../../../data/a3116-pilot-state.bin"),
        );
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3116),
            ChecksumKind::None,
            &frame,
        );

        let record = tap.records().next().unwrap();
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        assert_eq!(
            record.metadata.length, 45,
            "a nine-byte header and a 36-byte body, without a checksum"
        );
        let published = record.frame_bytes().unwrap();
        assert_eq!(published.len(), 45);
        assert_eq!(
            &published[7..9],
            &[45, 0],
            "the declared length stays the published frame's length"
        );
        let mut body = frame.body.to_vec();
        body[10..26].fill(0);
        let expected =
            encode_frame_with(ChecksumKind::None, Direction::Inbound, [0x01, 0x01], &body)
                .expect("checksum-less state frame");
        assert_eq!(published, expected.as_ref());
        assert!(!published.windows(16).any(|window| {
            window == b"3116TEST00000000".as_slice() || window == b"3116SERIALABCDEF".as_slice()
        }));
    }

    #[test]
    fn evicts_the_oldest_record_when_full() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        let request = make_frame(Direction::Outbound, [0x01, 0x01], &[]);
        for millis in 1..=3 {
            tap.record_frame(
                Duration::from_millis(millis),
                None,
                ChecksumKind::Suffix,
                &request,
            );
        }
        let elapsed: Vec<_> = tap
            .records()
            .map(|record| record.metadata.elapsed)
            .collect();
        assert_eq!(
            elapsed,
            [Duration::from_millis(2), Duration::from_millis(3)]
        );
    }

    #[test]
    fn omits_the_a3062_peer_capture_with_its_addresses() {
        // The masked capture carries two peer addresses and names. The peer
        // list layout is not in the review's sanitized set, so only its
        // metadata is retained and the payload is never exported.
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        let peers = decode(include_bytes!("../../../data/a3062-dual-connections.bin"));
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3062),
            ChecksumKind::Suffix,
            &peers,
        );

        let record = tap.records().next().unwrap();
        assert_eq!(record.metadata.command, Some([0x0b, 0x01]));
        assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
        assert!(
            record.frame_bytes().is_none(),
            "peer addresses are never exported"
        );
        let debug = format!("{tap:?}");
        assert!(!debug.contains("Desktop"));
        assert!(!debug.contains("Phone model"));
    }

    #[test]
    fn clears_state_serials_for_the_liberty_and_p40i() {
        let mut tap = WireTap::new(NonZeroUsize::new(2).unwrap());
        tap.set_enabled(true);
        for (model, fixture, serial) in [
            (
                ModelDriver::A3947,
                include_bytes!("../../../data/a3947-pilot-state.bin").as_slice(),
                b"3947TEST00000000".as_slice(),
            ),
            (
                ModelDriver::A3955,
                include_bytes!("../../../data/a3955-pilot-state.bin").as_slice(),
                b"3955TEST00000000".as_slice(),
            ),
        ] {
            let frame = decode(fixture);
            assert_eq!(&frame.body[16..32], serial);
            tap.record_frame(Duration::ZERO, Some(model), ChecksumKind::Suffix, &frame);
            let record = tap.records().last().unwrap();
            assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
            assert_eq!(
                record.metadata.length,
                10 + frame.body.len(),
                "{model:?} frame length"
            );
            let sanitized = decode(record.frame_bytes().unwrap());
            let mut expected = frame.body.to_vec();
            expected[16..32].fill(0);
            assert_eq!(sanitized.body.as_ref(), expected, "{model:?}");
        }
        let debug = format!("{tap:?}");
        assert!(!debug.contains("3947TEST00000000"));
        assert!(!debug.contains("3955TEST00000000"));
    }

    #[test]
    fn keeps_state_metadata_when_the_body_or_model_does_not_match() {
        let mut tap = WireTap::new(NonZeroUsize::new(3).unwrap());
        tap.set_enabled(true);
        let liberty = decode(include_bytes!("../../../data/a3947-pilot-state.bin"));
        let p40i = decode(include_bytes!("../../../data/a3955-pilot-state.bin"));

        // The two measured body lengths are fixed, so a mismatched pair is
        // fail-closed instead of clearing an unknown layout.
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3955),
            ChecksumKind::Suffix,
            &liberty,
        );
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3947),
            ChecksumKind::Suffix,
            &p40i,
        );

        // A recognized length with a contradictory serial also stays metadata-only.
        let mut contradictory = liberty.body.to_vec();
        contradictory[16..32].copy_from_slice(b"3955TEST00000000");
        let contradictory = make_frame(Direction::Inbound, [0x01, 0x01], &contradictory);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3947),
            ChecksumKind::Suffix,
            &contradictory,
        );

        for record in tap.records() {
            assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
            assert!(record.frame_bytes().is_none());
        }
        let debug = format!("{tap:?}");
        assert!(!debug.contains("3947TEST00000000"));
        assert!(!debug.contains("3955TEST00000000"));
    }
}
