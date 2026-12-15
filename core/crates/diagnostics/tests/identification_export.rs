#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{io::Read, num::NonZeroUsize, time::Duration};

    use openscl4_diagnostics::{
        CaptureOutcome, DiagnosticSession, PROBES, ProbeId, ProbeResult, ProbeStatus,
        UndecodedFrame, WireTap,
    };
    use openscl4_models::{ModelDriver, ModelError, registry};
    use openscl4_protocol::{ChecksumKind, DecodeError, Direction, Frame, FrameDecoder};
    use serde_json::{Value, json};
    use zip::ZipArchive;

    fn decode_suffix(bytes: &[u8]) -> Frame {
        let mut decoder = FrameDecoder::new(ChecksumKind::Suffix);
        decoder.push(bytes);
        decoder
            .next_frame()
            .expect("valid frame")
            .expect("one complete frame")
    }

    fn suffix_body(fixture: &[u8]) -> Vec<u8> {
        decode_suffix(fixture).body.to_vec()
    }

    fn make_frame(direction: Direction, command: [u8; 2], body: &[u8]) -> Frame {
        Frame {
            direction,
            command,
            body: body.to_vec().into(),
        }
    }

    fn decode_response_hex(text: &str) -> Frame {
        let bytes: Vec<u8> = text
            .split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).expect("hex byte"))
            .collect();
        decode_suffix(&bytes)
    }

    fn zip_text(bytes: &[u8], name: &str) -> String {
        let mut archive = ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut text = String::new();
        archive
            .by_name(name)
            .expect("archive entry")
            .read_to_string(&mut text)
            .expect("text entry");
        text
    }

    fn hex_compact(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn hex_spaced(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn assert_identifier_absent(
        archive: &[u8],
        manifest: &str,
        frames: &str,
        marker: &[u8],
        label: &str,
    ) {
        assert!(
            !archive.windows(marker.len()).any(|window| window == marker),
            "{label}: raw marker bytes survived in the ZIP"
        );
        let raw = std::str::from_utf8(marker)
            .ok()
            .map(str::to_ascii_lowercase);
        let compact = hex_compact(marker);
        let spaced = hex_spaced(marker);
        for (entry, text) in [("manifest.json", manifest), ("frames.jsonl", frames)] {
            let lower = text.to_ascii_lowercase();
            if let Some(raw) = &raw {
                assert!(
                    !lower.contains(raw),
                    "{label}: raw marker leaked into {entry}"
                );
            }
            assert!(
                !lower.contains(&compact),
                "{label}: contiguous hex leaked into {entry}"
            );
            assert!(
                !lower.contains(&spaced),
                "{label}: spaced hex leaked into {entry}"
            );
        }

        let archive_text = String::from_utf8_lossy(archive).to_ascii_lowercase();
        if let Some(raw) = &raw {
            assert!(
                !archive_text.contains(raw),
                "{label}: raw marker leaked into the archive bytes"
            );
        }
        assert!(
            !archive_text.contains(&compact),
            "{label}: contiguous hex leaked into the archive bytes"
        );
        assert!(
            !archive_text.contains(&spaced),
            "{label}: spaced hex leaked into the archive bytes"
        );
    }

    #[test]
    fn probe_order_and_short_reply_length_ranges_are_fixed() {
        let catalog: Vec<_> = PROBES
            .iter()
            .map(|probe| (probe.id, probe.command, probe.read_only, probe.timeout))
            .collect();
        assert_eq!(
            catalog,
            vec![
                (
                    ProbeId::State,
                    [0x01, 0x01],
                    true,
                    Duration::from_millis(4000),
                ),
                (
                    ProbeId::Battery,
                    [0x01, 0x03],
                    true,
                    Duration::from_millis(3000),
                ),
                (
                    ProbeId::Charging,
                    [0x01, 0x04],
                    true,
                    Duration::from_millis(3000),
                ),
            ]
        );

        for body in [&[7u8][..], &[7, 1][..], &[7, 1, 2, 3][..]] {
            let result = ProbeResult::from_reply(
                ProbeId::Battery,
                ModelDriver::A3062,
                ChecksumKind::Suffix,
                body,
                Duration::from_millis(5),
            );
            assert_eq!(result.id(), ProbeId::Battery);
            assert_eq!(result.status(), ProbeStatus::Ok);
            assert_eq!(result.elapsed_ms(), 5);
            let frame = decode_response_hex(result.response_hex().expect("reviewed battery reply"));
            assert_eq!(frame.direction, Direction::Inbound);
            assert_eq!(frame.command, [0x01, 0x03]);
            assert_eq!(frame.body.as_ref(), body);
        }
        for body in [
            &[1u8, 2, 3][..],
            &[1, 2, 3, 4, 5][..],
            &[0; 6][..],
            &b"3062TEST00000000"[..],
        ] {
            let result = ProbeResult::from_reply(
                ProbeId::Battery,
                ModelDriver::A3062,
                ChecksumKind::Suffix,
                body,
                Duration::from_millis(5),
            );
            assert_eq!(result.status(), ProbeStatus::Unexpected);
            assert_eq!(result.response_hex(), None);
        }

        for body in [&[1u8][..], &[1, 0][..]] {
            let result = ProbeResult::from_reply(
                ProbeId::Charging,
                ModelDriver::A3062,
                ChecksumKind::Suffix,
                body,
                Duration::from_millis(6),
            );
            assert_eq!(result.id(), ProbeId::Charging);
            assert_eq!(result.status(), ProbeStatus::Ok);
            let frame =
                decode_response_hex(result.response_hex().expect("reviewed charging reply"));
            assert_eq!(frame.direction, Direction::Inbound);
            assert_eq!(frame.command, [0x01, 0x04]);
            assert_eq!(frame.body.as_ref(), body);
        }
        for body in [&[1u8, 2, 3][..], &[1, 2, 3, 4][..], &[0; 16][..]] {
            let result = ProbeResult::from_reply(
                ProbeId::Charging,
                ModelDriver::A3062,
                ChecksumKind::Suffix,
                body,
                Duration::from_millis(6),
            );
            assert_eq!(result.status(), ProbeStatus::Unexpected);
            assert_eq!(result.response_hex(), None);
        }

        for id in [ProbeId::State, ProbeId::Battery, ProbeId::Charging] {
            let result = ProbeResult::from_reply(
                id,
                ModelDriver::A3062,
                ChecksumKind::Suffix,
                &[],
                Duration::from_millis(2),
            );
            assert_eq!(result.id(), id);
            assert_eq!(result.status(), ProbeStatus::Empty);
            assert_eq!(result.response_hex(), None);
        }
    }

    #[test]
    fn state_export_masks_the_reviewed_serial_offsets_of_the_ambiguous_and_paired_families() {
        struct StateFixture {
            model: ModelDriver,
            fixture: &'static [u8],
            mask: Option<(usize, usize)>,
            serial: Option<&'static [u8]>,
        }

        let fixtures = [
            StateFixture {
                model: ModelDriver::A3004,
                fixture: include_bytes!("../../../data/a3004-pilot-state.bin"),
                mask: Some((7, 23)),
                serial: Some(b"3004TEST00000000"),
            },
            StateFixture {
                model: ModelDriver::A3027,
                fixture: include_bytes!("../../../data/a3027-state.bin"),
                mask: Some((44, 60)),
                serial: Some(b"3027TEST00000000"),
            },
            StateFixture {
                model: ModelDriver::A3030,
                fixture: include_bytes!("../../../data/a3030-state.bin"),
                mask: Some((44, 60)),
                serial: Some(b"3030TEST00000000"),
            },
            StateFixture {
                model: ModelDriver::A3031,
                fixture: include_bytes!("../../../data/a3031-state.bin"),
                mask: None,
                serial: None,
            },
            StateFixture {
                model: ModelDriver::A3330,
                fixture: include_bytes!("../../../data/a3330-paired-state.bin"),
                mask: Some((14, 30)),
                serial: Some(b"3330TEST00000000"),
            },
            StateFixture {
                model: ModelDriver::A3388,
                fixture: include_bytes!("../../../data/a3388-paired-state.bin"),
                mask: Some((14, 30)),
                serial: Some(b"3388TEST00000000"),
            },
            StateFixture {
                model: ModelDriver::A3876,
                fixture: include_bytes!("../../../data/a3876-paired-state.bin"),
                mask: Some((14, 30)),
                serial: Some(b"3876TEST00000000"),
            },
            StateFixture {
                model: ModelDriver::D1101,
                fixture: include_bytes!("../../../data/d1101-paired-state.bin"),
                mask: Some((14, 30)),
                serial: Some(b"1101TEST00000000"),
            },
        ];

        let mut tap = WireTap::new(NonZeroUsize::new(fixtures.len()).unwrap());
        tap.set_enabled(true);
        for (index, fixture) in fixtures.iter().enumerate() {
            let frame = decode_suffix(fixture.fixture);
            let original = frame.body.to_vec();
            tap.record_frame(
                Duration::from_millis(index as u64),
                Some(fixture.model),
                ChecksumKind::Suffix,
                &frame,
            );

            let record = tap.records().last().expect("recorded state");
            assert_eq!(
                record.metadata.outcome,
                CaptureOutcome::Sanitized,
                "{:?}",
                fixture.model
            );
            assert_eq!(record.metadata.direction, Direction::Inbound);
            assert_eq!(record.metadata.command, Some([0x01, 0x01]));
            assert_eq!(record.metadata.length, original.len() + 10);
            let mut expected = original.clone();
            if let Some((start, end)) = fixture.mask {
                let serial = fixture.serial.expect("golden serial");
                assert_eq!(&original[start..end], serial, "{:?}", fixture.model);
                expected[start..end].fill(0);
            } else {
                assert!(fixture.serial.is_none());
            }
            let sanitized = decode_suffix(record.frame_bytes().expect("sanitized state bytes"));
            assert_eq!(
                sanitized.body.as_ref(),
                expected.as_slice(),
                "{:?}",
                fixture.model
            );
        }
    }

    #[test]
    fn a3949_export_is_exact_while_state_discovery_accepts_trailing_bytes() {
        let a3949 = suffix_body(include_bytes!("../../../data/a3949-pilot-state.bin"));
        let a3951 = suffix_body(include_bytes!("../../../data/a3951-state.bin"));
        let a3951_identity = suffix_body(include_bytes!("../../../data/a3951-identity.bin"));
        assert_eq!(a3949.len(), 88);
        assert_eq!(a3951.len(), 84);
        assert_eq!(a3951_identity.len(), 26);

        let mut tap = WireTap::new(NonZeroUsize::new(8).unwrap());
        tap.set_enabled(true);

        let frame = make_frame(Direction::Inbound, [0x01, 0x01], &a3949);
        tap.record_frame(
            Duration::from_millis(1),
            Some(ModelDriver::A3949),
            ChecksumKind::Suffix,
            &frame,
        );
        let record = tap.records().last().expect("A3949 state record");
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        assert_eq!(record.metadata.length, 98);
        let sanitized = decode_suffix(record.frame_bytes().expect("sanitized A3949 state"));
        let mut expected = a3949.clone();
        expected[16..32].fill(0);
        assert_eq!(sanitized.body.as_ref(), expected.as_slice());

        let probe = ProbeResult::from_reply(
            ProbeId::State,
            ModelDriver::A3949,
            ChecksumKind::Suffix,
            &a3949,
            Duration::from_millis(1),
        );
        assert_eq!(probe.status(), ProbeStatus::Ok);
        let response = decode_response_hex(probe.response_hex().expect("reviewed A3949 reply"));
        assert_eq!(response.body.as_ref(), expected.as_slice());

        for length in [89, 120] {
            let mut extended = a3949.clone();
            extended.resize(length, 0);
            assert_eq!(
                registry::identify_state(&extended),
                Ok(ModelDriver::A3949),
                "discovery accepts the {length}-byte A3949 state"
            );
            let frame = make_frame(Direction::Inbound, [0x01, 0x01], &extended);
            tap.record_frame(
                Duration::from_millis(2),
                Some(ModelDriver::A3949),
                ChecksumKind::Suffix,
                &frame,
            );
            let record = tap.records().last().expect("extended state record");
            assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
            assert_eq!(record.metadata.command, Some([0x01, 0x01]));
            assert_eq!(record.metadata.length, length + 10);
            assert!(record.frame_bytes().is_none());

            let probe = ProbeResult::from_reply(
                ProbeId::State,
                ModelDriver::A3949,
                ChecksumKind::Suffix,
                &extended,
                Duration::from_millis(2),
            );
            assert_eq!(probe.status(), ProbeStatus::Unexpected);
            assert_eq!(probe.response_hex(), None);
        }

        for length in [84, 86, 88] {
            let mut body = a3951.clone();
            body.resize(length, 0);
            assert_eq!(
                registry::identify_state(&body),
                Err(ModelError::UnknownModel),
                "the {length}-byte A3951 state has no state serial"
            );
            let frame = make_frame(Direction::Inbound, [0x01, 0x01], &body);
            tap.record_frame(
                Duration::from_millis(3),
                Some(ModelDriver::A3951),
                ChecksumKind::Suffix,
                &frame,
            );
            let record = tap.records().last().expect("A3951 state record");
            assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
            assert!(record.frame_bytes().is_none());

            let probe = ProbeResult::from_reply(
                ProbeId::State,
                ModelDriver::A3951,
                ChecksumKind::Suffix,
                &body,
                Duration::from_millis(3),
            );
            assert_eq!(probe.status(), ProbeStatus::Unexpected);
            assert_eq!(probe.response_hex(), None);
        }

        assert_eq!(
            ModelDriver::identify(&a3951_identity),
            Ok(ModelDriver::A3951)
        );
        let identity = make_frame(Direction::Inbound, [0x01, 0x05], &a3951_identity);
        tap.record_frame(
            Duration::from_millis(4),
            Some(ModelDriver::A3951),
            ChecksumKind::Suffix,
            &identity,
        );
        let record = tap.records().last().expect("A3951 identity record");
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        let sanitized = decode_suffix(record.frame_bytes().expect("sanitized A3951 identity"));
        let mut expected_identity = a3951_identity.clone();
        expected_identity[10..26].fill(0);
        assert_eq!(sanitized.body.as_ref(), expected_identity.as_slice());

        let mut a3951_88_with_a3949_serial = a3951.clone();
        a3951_88_with_a3949_serial.resize(88, 0);
        a3951_88_with_a3949_serial[16..32].copy_from_slice(b"3949TEST00000000");
        assert_eq!(
            registry::identify_state(&a3951_88_with_a3949_serial),
            Ok(ModelDriver::A3949)
        );
        let frame = make_frame(
            Direction::Inbound,
            [0x01, 0x01],
            &a3951_88_with_a3949_serial,
        );
        tap.record_frame(
            Duration::from_millis(5),
            Some(ModelDriver::A3949),
            ChecksumKind::Suffix,
            &frame,
        );
        let record = tap.records().last().expect("overlap record");
        assert_eq!(
            record.metadata.outcome,
            CaptureOutcome::MetadataOnly,
            "state discovery accepts the A3951-shaped body, but the complete A3949 decoder rejects its fields"
        );
        assert!(record.frame_bytes().is_none());
        let probe = ProbeResult::from_reply(
            ProbeId::State,
            ModelDriver::A3949,
            ChecksumKind::Suffix,
            &a3951_88_with_a3949_serial,
            Duration::from_millis(5),
        );
        assert_eq!(probe.status(), ProbeStatus::Unexpected);
        assert_eq!(probe.response_hex(), None);

        let debug = format!("{tap:?}");
        assert!(!debug.contains("3949TEST00000000"));
        assert!(!debug.contains("3951TEST00000000"));
    }

    #[test]
    fn recognized_states_without_a_reviewed_export_layout_remain_metadata_only() {
        let mut a3028 = vec![0u8; 70];
        a3028[44..60].copy_from_slice(b"3028TEST00000000");
        let a3035 = suffix_body(include_bytes!("../../../data/a3035-state-reference.bin"));
        let a3040 = suffix_body(include_bytes!("../../../data/a3040-state-reference.bin"));
        let a3936 = suffix_body(include_bytes!("../../../data/a3936-pilot-state.bin"));
        let mut a3062 = suffix_body(include_bytes!("../../../data/a3062-pilot-state.bin"));
        a3062.resize(96, 0);

        let cases: [(&str, ModelDriver, Vec<u8>, &[u8]); 5] = [
            (
                "A3028 70-byte state",
                ModelDriver::A3028,
                a3028,
                b"3028TEST00000000",
            ),
            (
                "A3035 95-byte state",
                ModelDriver::A3035,
                a3035,
                b"3035TEST00000000",
            ),
            (
                "A3040 142-byte state",
                ModelDriver::A3040,
                a3040,
                b"3040TEST00000000",
            ),
            (
                "A3936 143-byte state",
                ModelDriver::A3936,
                a3936,
                b"3936TEST00000000",
            ),
            (
                "A3062 96-byte state",
                ModelDriver::A3062,
                a3062,
                b"3062TEST00000000",
            ),
        ];

        for (label, model, body, serial) in cases {
            assert_eq!(registry::identify_state(&body), Ok(model), "{label}");
            let mut tap = WireTap::new(NonZeroUsize::new(1).unwrap());
            tap.set_enabled(true);
            let frame = make_frame(Direction::Inbound, [0x01, 0x01], &body);
            tap.record_frame(
                Duration::from_millis(7),
                Some(model),
                ChecksumKind::Suffix,
                &frame,
            );
            let record = tap.records().next().expect("recorded recognized state");
            assert_eq!(
                record.metadata.outcome,
                CaptureOutcome::MetadataOnly,
                "{label}"
            );
            assert_eq!(record.metadata.direction, Direction::Inbound, "{label}");
            assert_eq!(record.metadata.command, Some([0x01, 0x01]), "{label}");
            assert_eq!(record.metadata.length, 10 + body.len(), "{label}");
            assert_eq!(record.metadata.elapsed, Duration::from_millis(7), "{label}");
            assert!(record.frame_bytes().is_none(), "{label}");

            let probe = ProbeResult::from_reply(
                ProbeId::State,
                model,
                ChecksumKind::Suffix,
                &body,
                Duration::from_millis(7),
            );
            assert_eq!(probe.status(), ProbeStatus::Unexpected, "{label}");
            assert_eq!(probe.response_hex(), None, "{label}");
            let serial = std::str::from_utf8(serial).expect("fixture serial is ASCII");
            assert!(
                !format!("{tap:?} {probe:?}").contains(serial),
                "{label}: serial leaked into Debug output"
            );
        }
    }

    #[test]
    fn unknown_formats_keep_only_metadata_and_never_leak_markers_in_the_export() {
        const DEVICE_SERIAL: &[u8] = b"3954LEAKSERIAL12";
        const CASE_SERIAL: &[u8] = b"CASE99";
        const MAC: &[u8] = &[0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6];
        const UNKNOWN_SERIAL: &[u8] = b"9999UNKNOWN00000";
        const A3949_SERIAL: &[u8] = b"3949TEST00000000";

        let mut marked_state = suffix_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        marked_state[16..32].copy_from_slice(DEVICE_SERIAL);
        marked_state[38..44].copy_from_slice(CASE_SERIAL);
        let mut truncated_state = marked_state.clone();
        truncated_state.truncate(164);

        let mut peer_page = MAC.to_vec();
        peer_page.extend_from_slice(b"PhoneName");

        let mut a3949_identity = b"04.2904.29".to_vec();
        a3949_identity.extend_from_slice(A3949_SERIAL);
        assert_eq!(
            ModelDriver::identify(&a3949_identity),
            Ok(ModelDriver::A3949)
        );
        let mut unknown_identity = b"04.2904.29".to_vec();
        unknown_identity.extend_from_slice(UNKNOWN_SERIAL);
        assert_eq!(
            ModelDriver::identify(&unknown_identity),
            Err(ModelError::UnknownModel)
        );

        let mut tap = WireTap::new(NonZeroUsize::new(11).unwrap());
        tap.set_enabled(true);
        tap.record_frame(
            Duration::from_millis(1),
            None,
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x7f, 0x75], b"UNKNOWN-DEV-SER"),
        );
        tap.record_frame(
            Duration::from_millis(2),
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x0b, 0x01], &peer_page),
        );
        tap.record_frame(
            Duration::from_millis(3),
            None,
            ChecksumKind::Suffix,
            &make_frame(Direction::Outbound, [0x0b, 0x83], &[0xaa; 7]),
        );
        tap.record_frame(
            Duration::from_millis(4),
            None,
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x01, 0x03], &[1, 2, 3]),
        );
        tap.record_frame(
            Duration::from_millis(5),
            None,
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x01, 0x04], &[1, 2, 3]),
        );
        tap.record_frame(
            Duration::from_millis(6),
            None,
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x01, 0x01], &marked_state),
        );
        tap.record_frame(
            Duration::from_millis(7),
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x01, 0x01], &truncated_state),
        );
        tap.record_frame(
            Duration::from_millis(8),
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x01, 0x05], &a3949_identity),
        );
        tap.record_frame(
            Duration::from_millis(9),
            None,
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x01, 0x05], &unknown_identity),
        );
        tap.record_undecoded(
            Duration::from_millis(10),
            Direction::Inbound,
            42,
            UndecodedFrame::Incomplete,
        );
        tap.record_undecoded(
            Duration::from_millis(11),
            Direction::Outbound,
            43,
            UndecodedFrame::Rejected(DecodeError::ChecksumMismatch),
        );

        let records: Vec<_> = tap.records().cloned().collect();
        assert_eq!(records.len(), 11);
        let expected_metadata = [
            (Direction::Inbound, Some([0x7f, 0x75]), 25usize),
            (Direction::Inbound, Some([0x0b, 0x01]), 25),
            (Direction::Outbound, Some([0x0b, 0x83]), 17),
            (Direction::Inbound, Some([0x01, 0x03]), 13),
            (Direction::Inbound, Some([0x01, 0x04]), 13),
            (Direction::Inbound, Some([0x01, 0x01]), 175),
            (Direction::Inbound, Some([0x01, 0x01]), 174),
            (Direction::Inbound, Some([0x01, 0x05]), 36),
            (Direction::Inbound, Some([0x01, 0x05]), 36),
        ];
        for (index, &(direction, command, length)) in expected_metadata.iter().enumerate() {
            let record = &records[index];
            assert_eq!(
                record.metadata.outcome,
                CaptureOutcome::MetadataOnly,
                "record {index}"
            );
            assert_eq!(record.metadata.direction, direction, "record {index}");
            assert_eq!(record.metadata.command, command, "record {index}");
            assert_eq!(record.metadata.length, length, "record {index}");
            assert!(record.frame_bytes().is_none(), "record {index}");
        }
        assert_eq!(records[9].metadata.outcome, CaptureOutcome::Incomplete);
        assert_eq!(records[9].metadata.command, None);
        assert_eq!(records[9].metadata.length, 42);
        assert!(records[9].frame_bytes().is_none());
        assert_eq!(
            records[10].metadata.outcome,
            CaptureOutcome::Rejected(DecodeError::ChecksumMismatch)
        );
        assert_eq!(records[10].metadata.command, None);
        assert_eq!(records[10].metadata.length, 43);
        assert!(records[10].frame_bytes().is_none());

        let mut session = DiagnosticSession::without_model();
        session.set_frames(records);
        let archive = session.export_zip().expect("in-memory diagnostic archive");
        let manifest = zip_text(&archive, "manifest.json");
        let frames = zip_text(&archive, "frames.jsonl");
        let manifest_value: Value = serde_json::from_str(&manifest).expect("manifest JSON");
        assert_eq!(manifest_value["frameCount"], 11);
        let frame_records: Vec<Value> = frames
            .lines()
            .map(|line| serde_json::from_str(line).expect("frame JSON"))
            .collect();
        assert_eq!(frame_records.len(), 11);
        for record in &frame_records {
            assert!(record.get("frame_hex").is_none());
        }
        assert_eq!(
            frame_records[0],
            json!({
                "elapsed_millis": 1,
                "direction": "inbound",
                "length": 25,
                "command": [127, 117],
                "outcome": "metadata_only",
            })
        );
        assert_eq!(frame_records[5]["outcome"], "metadata_only");
        assert_eq!(frame_records[6]["outcome"], "metadata_only");
        assert_eq!(frame_records[9]["outcome"], "incomplete");
        assert_eq!(frame_records[10]["outcome"], "rejected");
        assert_eq!(frame_records[10]["error"], "checksum_mismatch");

        for (label, marker) in [
            ("unknown command serial", b"UNKNOWN-DEV-SER".as_slice()),
            ("peer page MAC", MAC),
            ("peer page name", b"PhoneName".as_slice()),
            ("unconfirmed state device serial", DEVICE_SERIAL),
            ("unconfirmed state case serial", CASE_SERIAL),
            ("truncated state device serial", DEVICE_SERIAL),
            ("wrong-model identity serial", A3949_SERIAL),
            ("unknown identity serial", UNKNOWN_SERIAL),
        ] {
            assert_identifier_absent(&archive, &manifest, &frames, marker, label);
        }
    }

    #[test]
    fn export_masks_device_case_and_mac_values_in_raw_and_hex_forms() {
        const DEVICE_SERIAL: &[u8] = b"3954DEVICESER123";
        const CASE_SERIAL: &[u8] = b"CASE99";
        const MAC: &[u8] = &[0xa1, 0xb2, 0xc3, 0xd4, 0xe5, 0xf6];
        assert_eq!(DEVICE_SERIAL.len(), 16);
        assert_eq!(CASE_SERIAL.len(), 6);
        assert_eq!(MAC.len(), 6);

        let mut state_body = suffix_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        assert_eq!(state_body.len(), 165);
        state_body[16..32].copy_from_slice(DEVICE_SERIAL);
        state_body[38..44].copy_from_slice(CASE_SERIAL);

        let mut identity_body = b"04.3004.30".to_vec();
        identity_body.extend_from_slice(DEVICE_SERIAL);
        identity_body.extend_from_slice(b"02.58");
        assert_eq!(identity_body.len(), 31);
        assert_eq!(
            ModelDriver::identify(&identity_body),
            Ok(ModelDriver::A3954)
        );

        let mut tap = WireTap::new(NonZeroUsize::new(5).unwrap());
        tap.set_enabled(true);
        tap.record_frame(
            Duration::from_millis(1),
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x01, 0x01], &state_body),
        );
        tap.record_frame(
            Duration::from_millis(2),
            Some(ModelDriver::A3954),
            ChecksumKind::Suffix,
            &make_frame(Direction::Inbound, [0x01, 0x05], &identity_body),
        );
        for (index, command) in [0x81u8, 0x82, 0x83].into_iter().enumerate() {
            tap.record_frame(
                Duration::from_millis(3 + index as u64),
                Some(ModelDriver::A3954),
                ChecksumKind::Suffix,
                &make_frame(Direction::Outbound, [0x0b, command], MAC),
            );
        }

        let mut session = DiagnosticSession::new(ModelDriver::A3954);
        session.set_frames(tap.records().cloned());
        let probe = ProbeResult::from_reply(
            ProbeId::State,
            ModelDriver::A3954,
            ChecksumKind::Suffix,
            &state_body,
            Duration::from_millis(9),
        );
        assert_eq!(probe.status(), ProbeStatus::Ok);
        session.record_probe(probe);

        let archive = session.export_zip().expect("in-memory diagnostic archive");
        let manifest = zip_text(&archive, "manifest.json");
        let frames = zip_text(&archive, "frames.jsonl");
        let manifest_value: Value = serde_json::from_str(&manifest).expect("manifest JSON");
        assert_eq!(manifest_value["probes"][0]["status"], "ok");
        let response_hex = manifest_value["probes"][0]["responseHex"]
            .as_str()
            .expect("published state reply");
        let response = decode_response_hex(response_hex);
        let mut expected_state = state_body.clone();
        expected_state[16..32].fill(0);
        expected_state[38..44].fill(0);
        assert_eq!(response.body.as_ref(), expected_state.as_slice());

        let frame_records: Vec<Value> = frames
            .lines()
            .map(|line| serde_json::from_str(line).expect("frame JSON"))
            .collect();
        assert_eq!(frame_records.len(), 5);
        assert_eq!(frame_records[0]["outcome"], "sanitized");
        let saved_state = hex::decode(frame_records[0]["frame_hex"].as_str().expect("state hex"))
            .expect("valid state hex");
        assert_eq!(
            decode_suffix(&saved_state).body.as_ref(),
            expected_state.as_slice()
        );

        assert_eq!(frame_records[1]["outcome"], "sanitized");
        let saved_identity = hex::decode(
            frame_records[1]["frame_hex"]
                .as_str()
                .expect("identity hex"),
        )
        .expect("valid identity hex");
        let saved_identity = decode_suffix(&saved_identity);
        let mut expected_identity = identity_body.clone();
        expected_identity[10..26].fill(0);
        assert_eq!(saved_identity.body.as_ref(), expected_identity.as_slice());

        for (index, command) in [0x81u8, 0x82, 0x83].into_iter().enumerate() {
            let record = &frame_records[2 + index];
            assert_eq!(record["outcome"], "sanitized");
            assert_eq!(record["direction"], "outbound");
            assert_eq!(record["command"], json!([11, command]));
            let saved = hex::decode(record["frame_hex"].as_str().expect("MAC hex"))
                .expect("valid MAC-free frame hex");
            let saved = decode_suffix(&saved);
            assert_eq!(saved.command, [0x0b, command]);
            assert_eq!(saved.body.as_ref(), [0; 6]);
        }

        for (label, marker) in [
            ("device serial", DEVICE_SERIAL),
            ("case serial", CASE_SERIAL),
            ("MAC address", MAC),
        ] {
            assert_identifier_absent(&archive, &manifest, &frames, marker, label);
        }
        let debug = format!("{tap:?} {session:?}").to_ascii_lowercase();
        assert!(
            !debug.contains(
                &std::str::from_utf8(DEVICE_SERIAL)
                    .unwrap()
                    .to_ascii_lowercase()
            )
        );
        assert!(
            !debug.contains(
                &std::str::from_utf8(CASE_SERIAL)
                    .unwrap()
                    .to_ascii_lowercase()
            )
        );
        assert!(!debug.contains(&hex_compact(MAC)));
    }
}
