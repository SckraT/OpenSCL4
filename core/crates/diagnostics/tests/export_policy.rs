#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{io::Read, num::NonZeroUsize, time::Duration};

    use openscl4_diagnostics::{
        CaptureOutcome, DiagnosticSession, ProbeId, ProbeResult, ProbeStatus, WireTap,
    };
    use openscl4_models::{ModelDriver, registry};
    use openscl4_protocol::{ChecksumKind, Direction, Frame, FrameDecoder};
    use serde_json::Value;
    use zip::ZipArchive;

    struct ReviewedFixture {
        model: ModelDriver,
        fixture: &'static [u8],
        framing: ChecksumKind,
        length: usize,
        masks: &'static [(usize, usize)],
    }

    fn reviewed_fixtures() -> Vec<ReviewedFixture> {
        vec![
            ReviewedFixture {
                model: ModelDriver::A3004,
                fixture: include_bytes!("../../../data/a3004-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 61,
                masks: &[(7, 23)],
            },
            ReviewedFixture {
                model: ModelDriver::A3005,
                fixture: include_bytes!("../../../data/a3005-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 55,
                masks: &[(7, 23)],
            },
            ReviewedFixture {
                model: ModelDriver::A3027,
                fixture: include_bytes!("../../../data/a3027-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 61,
                masks: &[(44, 60)],
            },
            ReviewedFixture {
                model: ModelDriver::A3030,
                fixture: include_bytes!("../../../data/a3030-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 61,
                masks: &[(44, 60)],
            },
            ReviewedFixture {
                model: ModelDriver::A3031,
                fixture: include_bytes!("../../../data/a3031-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 44,
                masks: &[],
            },
            ReviewedFixture {
                model: ModelDriver::A3033,
                fixture: include_bytes!("../../../data/a3033-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 34,
                masks: &[(17, 33)],
            },
            ReviewedFixture {
                model: ModelDriver::A3062,
                fixture: include_bytes!("../../../data/a3062-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 95,
                masks: &[(7, 23)],
            },
            ReviewedFixture {
                model: ModelDriver::A3116,
                fixture: include_bytes!("../../../data/a3116-pilot-state.bin"),
                framing: ChecksumKind::None,
                length: 36,
                masks: &[(10, 26)],
            },
            ReviewedFixture {
                model: ModelDriver::A3330,
                fixture: include_bytes!("../../../data/a3330-paired-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 70,
                masks: &[(14, 30)],
            },
            ReviewedFixture {
                model: ModelDriver::A3388,
                fixture: include_bytes!("../../../data/a3388-paired-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 66,
                masks: &[(14, 30)],
            },
            ReviewedFixture {
                model: ModelDriver::A3876,
                fixture: include_bytes!("../../../data/a3876-paired-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 94,
                masks: &[(14, 30)],
            },
            ReviewedFixture {
                model: ModelDriver::D1101,
                fixture: include_bytes!("../../../data/d1101-paired-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 69,
                masks: &[(14, 30)],
            },
            ReviewedFixture {
                model: ModelDriver::A3944,
                fixture: include_bytes!("../../../data/a3944-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 88,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::A3945,
                fixture: include_bytes!("../../../data/a3945-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 72,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::A3947,
                fixture: include_bytes!("../../../data/a3947-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 159,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::A3948,
                fixture: include_bytes!("../../../data/a3948-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 88,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::A3949,
                fixture: include_bytes!("../../../data/a3949-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 88,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::A3953,
                fixture: include_bytes!("../../../data/a3953-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 158,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::A3954,
                fixture: include_bytes!("../../../data/a3954-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 165,
                masks: &[(16, 32), (38, 44)],
            },
            ReviewedFixture {
                model: ModelDriver::A3955,
                fixture: include_bytes!("../../../data/a3955-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 155,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::A3957,
                fixture: include_bytes!("../../../data/a3957-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 154,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::A3959,
                fixture: include_bytes!("../../../data/a3959-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 91,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::D1202,
                fixture: include_bytes!("../../../data/d1202-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 152,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::D1202C,
                fixture: include_bytes!("../../../data/d1202c-pilot-state.bin"),
                framing: ChecksumKind::Suffix,
                length: 152,
                masks: &[(16, 32)],
            },
            ReviewedFixture {
                model: ModelDriver::D1301,
                fixture: include_bytes!("../../../data/d1301-post-sleep-pause.bin"),
                framing: ChecksumKind::Suffix,
                length: 150,
                masks: &[(14, 36)],
            },
        ]
    }

    fn fixture_body(fixture: &ReviewedFixture) -> Vec<u8> {
        decode_with(fixture.framing, fixture.fixture).body.to_vec()
    }

    fn decode_with(checksum: ChecksumKind, bytes: &[u8]) -> Frame {
        let mut decoder = FrameDecoder::new(checksum);
        decoder.push(bytes);
        decoder
            .next_frame()
            .expect("valid frame")
            .expect("one complete frame")
    }

    fn suffix_body(fixture: &[u8]) -> Vec<u8> {
        decode_with(ChecksumKind::Suffix, fixture).body.to_vec()
    }

    fn json_body(json: &str, pointer: &str) -> Vec<u8> {
        let value: Value = serde_json::from_str(json).expect("JSON fixture");
        let hex = value
            .pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("missing JSON fixture field {pointer}"));
        let bytes: Vec<u8> = hex
            .split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).expect("hex byte"))
            .collect();
        suffix_body(&bytes)
    }

    fn make_frame(direction: Direction, command: [u8; 2], body: &[u8]) -> Frame {
        Frame {
            direction,
            command,
            body: body.to_vec().into(),
        }
    }

    fn record_state(
        model: ModelDriver,
        framing: ChecksumKind,
        body: &[u8],
    ) -> openscl4_diagnostics::CaptureRecord {
        let mut tap = WireTap::new(NonZeroUsize::new(1).unwrap());
        tap.set_enabled(true);
        let frame = make_frame(Direction::Inbound, [0x01, 0x01], body);
        tap.record_frame(Duration::from_millis(1), Some(model), framing, &frame);
        tap.records().next().expect("recorded state").clone()
    }

    fn probe_state(model: ModelDriver, framing: ChecksumKind, body: &[u8]) -> ProbeResult {
        ProbeResult::from_reply(
            ProbeId::State,
            model,
            framing,
            body,
            Duration::from_millis(1),
        )
    }

    fn probe_body(probe: &ProbeResult, framing: ChecksumKind) -> Vec<u8> {
        let bytes: Vec<u8> = probe
            .response_hex()
            .expect("reviewed probe response")
            .split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).expect("hex byte"))
            .collect();
        decode_with(framing, &bytes).body.to_vec()
    }

    fn masked(body: &[u8], masks: &[(usize, usize)]) -> Vec<u8> {
        let mut expected = body.to_vec();
        for &(start, end) in masks {
            expected[start..end].fill(0);
        }
        expected
    }

    fn assert_metadata_only(model: ModelDriver, framing: ChecksumKind, body: &[u8], context: &str) {
        let record = record_state(model, framing, body);
        assert_eq!(
            record.metadata.outcome,
            CaptureOutcome::MetadataOnly,
            "{context}"
        );
        assert_eq!(record.metadata.direction, Direction::Inbound, "{context}");
        assert_eq!(record.metadata.command, Some([0x01, 0x01]), "{context}");
        assert_eq!(
            record.metadata.length,
            body.len() + 9 + framing.checksum_len(),
            "{context}"
        );
        assert!(record.frame_bytes().is_none(), "{context}");
        let probe = probe_state(model, framing, body);
        assert_eq!(probe.status(), ProbeStatus::Unexpected, "{context}");
        assert_eq!(probe.response_hex(), None, "{context}");
    }

    #[test]
    fn a_decoder_accepted_length_outside_the_reviewed_policy_stays_metadata_only() {
        let mut extended = suffix_body(include_bytes!("../../../data/a3944-pilot-state.bin"));
        assert_eq!(extended.len(), 88);
        extended.resize(89, 0);

        let mut tap = WireTap::new(NonZeroUsize::new(1).unwrap());
        tap.set_enabled(true);
        let frame = make_frame(Direction::Inbound, [0x01, 0x01], &extended);
        tap.record_frame(
            Duration::from_millis(1),
            Some(ModelDriver::A3944),
            ChecksumKind::Suffix,
            &frame,
        );
        let record = tap.records().next().expect("recorded state");
        assert_eq!(record.metadata.outcome, CaptureOutcome::MetadataOnly);
        assert!(record.frame_bytes().is_none());

        let probe = ProbeResult::from_reply(
            ProbeId::State,
            ModelDriver::A3944,
            ChecksumKind::Suffix,
            &extended,
            Duration::from_millis(1),
        );
        assert_eq!(probe.status(), ProbeStatus::Unexpected);
        assert_eq!(probe.response_hex(), None);
    }

    #[test]
    fn all_twenty_five_reviewed_models_keep_reviewed_bytes_and_masks() {
        let fixtures = reviewed_fixtures();
        assert_eq!(fixtures.len(), 25);
        for (index, fixture) in fixtures.iter().enumerate() {
            for earlier in &fixtures[..index] {
                assert_ne!(
                    fixture.model, earlier.model,
                    "the reviewed table lists a model twice"
                );
            }
            let body = fixture_body(fixture);
            assert_eq!(body.len(), fixture.length, "{:?}", fixture.model);
            assert!(
                fixture.model.decode_confirmed_state(&body).is_some(),
                "{:?} fixture is a confirmed state",
                fixture.model
            );

            let record = record_state(fixture.model, fixture.framing, &body);
            assert_eq!(
                record.metadata.outcome,
                CaptureOutcome::Sanitized,
                "{:?}",
                fixture.model
            );
            let saved = decode_with(fixture.framing, record.frame_bytes().expect("state bytes"))
                .body
                .to_vec();
            let expected = masked(&body, fixture.masks);
            assert_eq!(saved, expected, "{:?}", fixture.model);

            let probe = probe_state(fixture.model, fixture.framing, &body);
            assert_eq!(probe.status(), ProbeStatus::Ok, "{:?}", fixture.model);
            assert_eq!(
                probe_body(&probe, fixture.framing),
                expected,
                "{:?}",
                fixture.model
            );
        }
    }

    #[test]
    fn the_optional_sixty_two_byte_variant_is_reviewed_for_a3027_and_a3030() {
        for (model, fixture) in [
            (
                ModelDriver::A3027,
                include_bytes!("../../../data/a3027-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3030,
                include_bytes!("../../../data/a3030-state.bin").as_slice(),
            ),
        ] {
            let mut body = suffix_body(fixture);
            body.push(1);
            assert_eq!(body.len(), 62);
            assert!(model.decode_confirmed_state(&body).is_some());

            let record = record_state(model, ChecksumKind::Suffix, &body);
            assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
            let saved = decode_with(
                ChecksumKind::Suffix,
                record.frame_bytes().expect("62-byte state bytes"),
            )
            .body
            .to_vec();
            assert_eq!(saved, masked(&body, &[(44, 60)]));

            let probe = probe_state(model, ChecksumKind::Suffix, &body);
            assert_eq!(probe.status(), ProbeStatus::Ok);
            assert_eq!(probe_body(&probe, ChecksumKind::Suffix), saved);
        }
    }

    #[test]
    fn decoded_states_without_a_reviewed_export_layout_stay_metadata_only() {
        let a3028_reference = include_str!("../../../data/a3028-a3029-mode-reference.json");
        let a3931_reference = include_str!("../../../data/a3931-a3935-state-reference.json");
        let a3933_reference = include_str!("../../../data/a3933-a3939-state-reference.json");
        let cases = vec![
            (
                ModelDriver::A3028,
                json_body(a3028_reference, "/inbound/A3028/initial"),
            ),
            (
                ModelDriver::A3029,
                json_body(a3028_reference, "/inbound/A3029/initial"),
            ),
            (
                ModelDriver::A3035,
                suffix_body(include_bytes!("../../../data/a3035-state-reference.bin")),
            ),
            (
                ModelDriver::A3040,
                suffix_body(include_bytes!("../../../data/a3040-state-reference.bin")),
            ),
            (
                ModelDriver::A3909,
                suffix_body(include_bytes!("../../../data/a3909-state.bin")),
            ),
            (
                ModelDriver::A3926,
                suffix_body(include_bytes!("../../../data/a3926-state.bin")),
            ),
            (
                ModelDriver::A3930,
                suffix_body(include_bytes!("../../../data/a3930-state.bin")),
            ),
            (
                ModelDriver::A3931,
                json_body(a3931_reference, "/inbound/state"),
            ),
            (
                ModelDriver::A3933,
                json_body(a3933_reference, "/inbound/A3933"),
            ),
            (
                ModelDriver::A3935,
                json_body(a3931_reference, "/inbound/state"),
            ),
            (
                ModelDriver::A3936,
                suffix_body(include_bytes!("../../../data/a3936-pilot-state.bin")),
            ),
            (
                ModelDriver::A3939,
                json_body(a3933_reference, "/inbound/A3939"),
            ),
            (
                ModelDriver::A3951,
                suffix_body(include_bytes!("../../../data/a3951-state.bin")),
            ),
            (
                ModelDriver::A3952,
                suffix_body(include_bytes!("../../../data/a3952-pilot-state.bin")),
            ),
            (
                ModelDriver::A3968,
                suffix_body(include_bytes!("../../../data/a3968-pilot-state.bin")),
            ),
        ];
        assert_eq!(cases.len(), 15);
        for (index, (model, body)) in cases.iter().enumerate() {
            for (other_model, _) in &cases[..index] {
                assert_ne!(model, other_model, "a metadata-only model is listed twice");
            }
            assert!(
                model.decode_confirmed_state(body).is_some(),
                "{model:?} decodes its confirmed state but is outside the reviewed export policy"
            );
            assert_metadata_only(
                *model,
                ChecksumKind::Suffix,
                body,
                &format!("{model:?} decoded but not reviewed for export"),
            );

            let record = record_state(*model, ChecksumKind::Suffix, body);
            let probe = probe_state(*model, ChecksumKind::Suffix, body);
            let debug = format!("{record:?} {probe:?}");
            if let Some(range) = registry::state_serial_range(*model) {
                let serial = &body[range];
                if let Ok(text) = std::str::from_utf8(serial) {
                    assert!(
                        !debug.contains(text),
                        "{model:?} serial leaked into Debug output"
                    );
                }
            }
        }
    }

    #[test]
    fn changed_lengths_tails_and_serial_conflicts_stay_metadata_only() {
        for fixture in reviewed_fixtures() {
            let body = fixture_body(&fixture);
            assert!(body.len() > 1);
            let truncated = body[..body.len() - 1].to_vec();
            assert_metadata_only(
                fixture.model,
                fixture.framing,
                &truncated,
                &format!("{:?} shortened by one byte", fixture.model),
            );

            let mut extended = body.clone();
            extended.extend_from_slice(b"UNREVIEWED-TAIL");
            assert_metadata_only(
                fixture.model,
                fixture.framing,
                &extended,
                &format!("{:?} with an unreviewed tail", fixture.model),
            );

            if let Some(range) = registry::state_serial_range(fixture.model) {
                let mut wrong_serial = body.clone();
                wrong_serial[range].copy_from_slice(b"9999TEST00000000");
                assert_metadata_only(
                    fixture.model,
                    fixture.framing,
                    &wrong_serial,
                    &format!("{:?} with another model's serial", fixture.model),
                );
            }
        }
    }

    #[test]
    fn discovery_and_alternative_formats_do_not_grant_export_permission() {
        let a3949 = suffix_body(include_bytes!("../../../data/a3949-pilot-state.bin"));
        for length in [89, 120] {
            let mut extended = a3949.clone();
            extended.resize(length, 0);
            assert_eq!(
                registry::identify_state(&extended),
                Ok(ModelDriver::A3949),
                "discovery accepts the {length}-byte A3949 state"
            );
            assert_metadata_only(
                ModelDriver::A3949,
                ChecksumKind::Suffix,
                &extended,
                &format!("discovered {length}-byte A3949 state"),
            );
        }

        let mut a3062 = suffix_body(include_bytes!("../../../data/a3062-pilot-state.bin"));
        a3062.resize(96, 0);
        assert_eq!(registry::identify_state(&a3062), Ok(ModelDriver::A3062));
        assert_metadata_only(
            ModelDriver::A3062,
            ChecksumKind::Suffix,
            &a3062,
            "discovered 96-byte A3062 state",
        );

        let mut alternative = suffix_body(include_bytes!("../../../data/a3951-state.bin"));
        assert_eq!(alternative.len(), 84);
        alternative.resize(88, 0);
        alternative[16..32].copy_from_slice(b"3949TEST00000000");
        assert_eq!(
            registry::identify_state(&alternative),
            Ok(ModelDriver::A3949),
            "the A3951-shaped 88-byte body has the A3949 serial"
        );
        assert_metadata_only(
            ModelDriver::A3949,
            ChecksumKind::Suffix,
            &alternative,
            "unconfirmed A3951-shaped fields under the A3949 model",
        );
    }

    #[test]
    fn ambiguous_lengths_do_not_select_another_models_reviewed_layout() {
        let fixtures = reviewed_fixtures();
        let shared_length_groups: [&[ModelDriver]; 2] = [
            &[ModelDriver::A3004, ModelDriver::A3027, ModelDriver::A3030],
            &[ModelDriver::A3944, ModelDriver::A3948, ModelDriver::A3949],
        ];
        for group in shared_length_groups {
            for &body_model in group {
                let fixture = fixtures
                    .iter()
                    .find(|fixture| fixture.model == body_model)
                    .expect("reviewed fixture");
                let body = fixture_body(fixture);
                for &other_model in group {
                    if other_model == body_model {
                        continue;
                    }
                    assert_metadata_only(
                        other_model,
                        fixture.framing,
                        &body,
                        &format!(
                            "{} body with the confirmed model {other_model:?}",
                            body_model.code()
                        ),
                    );
                }
            }
        }

        let d1202_fixture = fixtures
            .iter()
            .find(|fixture| fixture.model == ModelDriver::D1202)
            .expect("D1202 fixture");
        let d1202c_fixture = fixtures
            .iter()
            .find(|fixture| fixture.model == ModelDriver::D1202C)
            .expect("D1202C fixture");
        for body_fixture in [d1202_fixture, d1202c_fixture] {
            let body = fixture_body(body_fixture);
            for confirmed in [ModelDriver::D1202, ModelDriver::D1202C] {
                let record = record_state(confirmed, ChecksumKind::Suffix, &body);
                assert_eq!(
                    record.metadata.outcome,
                    CaptureOutcome::Sanitized,
                    "the shared D1202 family layout is selected by the confirmed public code"
                );
                let saved = decode_with(
                    ChecksumKind::Suffix,
                    record.frame_bytes().expect("sanitized family state"),
                )
                .body
                .to_vec();
                assert_eq!(saved, masked(&body, &[(16, 32)]));
            }
        }
    }

    #[test]
    fn a3954_and_d1301_extra_identifier_ranges_are_masked_before_any_encoding() {
        let mut a3954 = suffix_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        assert_eq!(a3954.len(), 165);
        a3954[16..32].copy_from_slice(b"3954LEAKSERIAL12");
        a3954[38..44].copy_from_slice(b"CASE99");
        let record = record_state(ModelDriver::A3954, ChecksumKind::Suffix, &a3954);
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        let saved = decode_with(
            ChecksumKind::Suffix,
            record.frame_bytes().expect("sanitized A3954 state"),
        )
        .body
        .to_vec();
        assert_eq!(&saved[16..32], &[0; 16]);
        assert_eq!(&saved[38..44], &[0; 6]);
        let probe = probe_state(ModelDriver::A3954, ChecksumKind::Suffix, &a3954);
        assert_eq!(probe.status(), ProbeStatus::Ok);
        let response = probe_body(&probe, ChecksumKind::Suffix);
        assert_eq!(&response[16..32], &[0; 16]);
        assert_eq!(&response[38..44], &[0; 6]);

        let mut d1301 = suffix_body(include_bytes!("../../../data/d1301-post-sleep-pause.bin"));
        assert_eq!(d1301.len(), 150);
        d1301[14..30].copy_from_slice(b"1301TEST00000000");
        d1301[30..36].copy_from_slice(b"LEAK06");
        let record = record_state(ModelDriver::D1301, ChecksumKind::Suffix, &d1301);
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        let saved = decode_with(
            ChecksumKind::Suffix,
            record.frame_bytes().expect("sanitized D1301 state"),
        )
        .body
        .to_vec();
        assert_eq!(saved, masked(&d1301, &[(14, 36)]));
    }

    fn serial_marker(model: ModelDriver) -> [u8; 16] {
        let mut marker = [b'Z'; 16];
        match model {
            ModelDriver::D1202 | ModelDriver::D1202C => {
                marker[..4].copy_from_slice(b"1202");
                marker[4] = if model == ModelDriver::D1202 {
                    b'D'
                } else {
                    b'C'
                };
                marker[5..7].copy_from_slice(b"LK");
            }
            _ => {
                let code = model.code().as_bytes();
                marker[..code.len()].copy_from_slice(code);
                marker[code.len()] = b'L';
                marker[code.len() + 1] = b'K';
            }
        }
        marker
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
    fn reviewed_exports_contain_no_identifiers_in_archive_manifest_frames_debug_or_hex() {
        for fixture in reviewed_fixtures() {
            let mut body = fixture_body(&fixture);
            let mut markers: Vec<Vec<u8>> = Vec::new();
            if let Some(range) = registry::state_serial_range(fixture.model) {
                let marker = serial_marker(fixture.model);
                body[range].copy_from_slice(&marker);
                markers.push(marker.to_vec());
            }
            match fixture.model {
                ModelDriver::A3954 => {
                    body[38..44].copy_from_slice(b"CS3954");
                    markers.push(b"CS3954".to_vec());
                }
                ModelDriver::D1301 => {
                    body[30..36].copy_from_slice(b"LEAK06");
                    markers.push(b"LEAK06".to_vec());
                }
                _ => {}
            }
            assert!(
                fixture.model.decode_confirmed_state(&body).is_some(),
                "{:?} marked state is still confirmed",
                fixture.model
            );

            let mut tap = WireTap::new(NonZeroUsize::new(1).unwrap());
            tap.set_enabled(true);
            let frame = make_frame(Direction::Inbound, [0x01, 0x01], &body);
            tap.record_frame(
                Duration::from_millis(5),
                Some(fixture.model),
                fixture.framing,
                &frame,
            );
            let record = tap.records().next().expect("recorded state").clone();
            assert_eq!(
                record.metadata.outcome,
                CaptureOutcome::Sanitized,
                "{:?}",
                fixture.model
            );
            let saved = decode_with(
                fixture.framing,
                record.frame_bytes().expect("sanitized state"),
            )
            .body
            .to_vec();
            let expected = masked(&body, fixture.masks);
            assert_eq!(saved, expected, "{:?}", fixture.model);

            let probe = probe_state(fixture.model, fixture.framing, &body);
            assert_eq!(probe.status(), ProbeStatus::Ok, "{:?}", fixture.model);
            assert_eq!(
                probe_body(&probe, fixture.framing),
                expected,
                "{:?}",
                fixture.model
            );

            let mut session = DiagnosticSession::new(fixture.model);
            session.set_frames(std::iter::once(record));
            session.record_probe(probe.clone());
            let archive = session.export_zip().expect("in-memory diagnostic archive");
            let manifest = zip_text(&archive, "manifest.json");
            let frames = zip_text(&archive, "frames.jsonl");
            for marker in &markers {
                assert_identifier_absent(
                    &archive,
                    &manifest,
                    &frames,
                    marker,
                    &format!("{:?}", fixture.model),
                );
            }

            let debug = format!("{tap:?} {session:?} {probe:?}").to_ascii_lowercase();
            for marker in &markers {
                if let Ok(raw) = std::str::from_utf8(marker) {
                    assert!(
                        !debug.contains(&raw.to_ascii_lowercase()),
                        "{:?}: marker leaked into Debug output",
                        fixture.model
                    );
                }
                assert!(
                    !debug.contains(&hex_compact(marker)),
                    "{:?}: contiguous hex leaked into Debug output",
                    fixture.model
                );
                assert!(
                    !debug.contains(&hex_spaced(marker)),
                    "{:?}: spaced hex leaked into Debug output",
                    fixture.model
                );
            }
        }
    }

    #[test]
    fn serial_variants_and_model_conflicts_are_reviewed() {
        let mut zero_serial = suffix_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        zero_serial[16..32].copy_from_slice(b"0000000000000000");
        zero_serial[38..44].copy_from_slice(b"CASE99");
        assert!(
            ModelDriver::A3954
                .decode_confirmed_state(&zero_serial)
                .is_some(),
            "the published all-zero A3954 placeholder is a confirmed state"
        );
        let record = record_state(ModelDriver::A3954, ChecksumKind::Suffix, &zero_serial);
        assert_eq!(record.metadata.outcome, CaptureOutcome::Sanitized);
        let expected = masked(&zero_serial, &[(16, 32), (38, 44)]);
        let saved = decode_with(
            ChecksumKind::Suffix,
            record
                .frame_bytes()
                .expect("sanitized zero-serial A3954 state"),
        )
        .body
        .to_vec();
        assert_eq!(saved, expected);
        let probe = probe_state(ModelDriver::A3954, ChecksumKind::Suffix, &zero_serial);
        assert_eq!(probe.status(), ProbeStatus::Ok);
        assert_eq!(probe_body(&probe, ChecksumKind::Suffix), expected);

        let a3944 = suffix_body(include_bytes!("../../../data/a3944-pilot-state.bin"));
        let mut foreign_serial = a3944.clone();
        foreign_serial[16..32].copy_from_slice(b"3948TEST00000000");
        assert_metadata_only(
            ModelDriver::A3944,
            ChecksumKind::Suffix,
            &foreign_serial,
            "A3944 layout with another model's serial",
        );
        assert_metadata_only(
            ModelDriver::A3948,
            ChecksumKind::Suffix,
            &a3944,
            "A3944 body with the confirmed A3948 model",
        );
        let mut non_alphanumeric = a3944.clone();
        non_alphanumeric[16..32].copy_from_slice(b"3944-TEST-000000");
        assert_metadata_only(
            ModelDriver::A3944,
            ChecksumKind::Suffix,
            &non_alphanumeric,
            "A3944 layout with a non-alphanumeric serial",
        );
        assert_metadata_only(
            ModelDriver::A3944,
            ChecksumKind::Suffix,
            &a3944[..20],
            "A3944 body shorter than its serial range",
        );
    }
}
