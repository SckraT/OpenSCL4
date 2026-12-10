#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::{num::NonZeroUsize, time::Duration};

    use openscl4_diagnostics::{
        DiagnosticSession, PROBES, ProbeId, ProbeResult, ProbeStatus, export_zip,
    };
    use openscl4_models::ModelDriver;
    use openscl4_protocol::{ChecksumKind, DecodeError, Direction, FrameDecoder};
    use serde_json::Value;
    use zip::ZipArchive;

    const A3062_SERIAL: &[u8; 16] = b"3062TEST00000000";
    const A3954_SERIAL: &[u8; 16] = b"3954SERIALABC123";
    const A3954_CASE_SERIAL: &[u8; 6] = b"CASE12";

    fn frame_body(fixture: &[u8]) -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(fixture);
        decoder
            .next_frame()
            .expect("valid fixture")
            .expect("one frame")
            .body
            .to_vec()
    }

    fn probe_manifest(session: &DiagnosticSession) -> Value {
        serde_json::from_str(&session.manifest_json().expect("manifest JSON"))
            .expect("manifest is JSON")
    }

    fn decode_response(hex: &str) -> Vec<u8> {
        hex.split_whitespace()
            .map(|byte| u8::from_str_radix(byte, 16).expect("hex byte"))
            .collect()
    }

    fn decoded_body(hex: &str) -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(&decode_response(hex));
        decoder
            .next_frame()
            .expect("valid response")
            .expect("one frame")
            .body
            .to_vec()
    }

    fn zip_text(bytes: &[u8], name: &str) -> String {
        use std::io::Read;
        let mut archive = ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut text = String::new();
        archive
            .by_name(name)
            .expect("entry")
            .read_to_string(&mut text)
            .expect("text entry");
        text
    }

    #[test]
    fn the_catalog_is_exactly_three_read_only_probes() {
        assert_eq!(
            PROBES.iter().map(|probe| probe.id).collect::<Vec<_>>(),
            vec![ProbeId::State, ProbeId::Battery, ProbeId::Charging]
        );
        assert_eq!(PROBES.len(), 3);
        for probe in PROBES {
            assert!(probe.read_only, "{:?} must be read-only", probe.id);
            assert_eq!(
                probe.command[1] & 0x80,
                0,
                "{:?} must not be a write command",
                probe.id
            );
            assert_eq!(
                probe.timeout,
                match probe.id {
                    ProbeId::State => Duration::from_millis(4000),
                    ProbeId::Battery | ProbeId::Charging => Duration::from_millis(3000),
                }
            );
        }
    }

    #[test]
    fn the_catalog_commands_are_the_three_reviewed_reads() {
        assert_eq!(PROBES[0].command, [0x01, 0x01]);
        assert_eq!(PROBES[1].command, [0x01, 0x03]);
        assert_eq!(PROBES[2].command, [0x01, 0x04]);
        assert_eq!(ProbeId::State.command(), [0x01, 0x01]);
        assert_eq!(ProbeId::Battery.command(), [0x01, 0x03]);
        assert_eq!(ProbeId::Charging.command(), [0x01, 0x04]);
    }

    #[test]
    fn an_empty_reply_is_reported_as_empty() {
        let result = ProbeResult::from_reply(
            ProbeId::Battery,
            ModelDriver::A3062,
            ChecksumKind::Suffix,
            &[],
            Duration::from_millis(4),
        );
        assert_eq!(result.status(), ProbeStatus::Empty);
        assert_eq!(result.response_hex(), None);
        assert_eq!(result.elapsed_ms(), 4);
    }

    #[test]
    fn a_silent_probe_keeps_its_timeout_and_elapsed_time() {
        let result = ProbeResult::timeout(ProbeId::Charging, Duration::from_millis(3001));
        assert_eq!(result.id(), ProbeId::Charging);
        assert_eq!(result.status(), ProbeStatus::Timeout);
        assert_eq!(result.elapsed_ms(), 3001);
        assert_eq!(result.response_hex(), None);
    }

    #[test]
    fn a_checksum_rejection_is_a_checksum_error_and_other_framing_errors_are_unexpected() {
        let checksum = ProbeResult::rejected(
            ProbeId::State,
            DecodeError::ChecksumMismatch,
            Duration::from_millis(7),
        );
        assert_eq!(checksum.status(), ProbeStatus::ChecksumError);
        assert_eq!(checksum.response_hex(), None);

        let framing = ProbeResult::rejected(
            ProbeId::State,
            DecodeError::InvalidLength(9),
            Duration::from_millis(7),
        );
        assert_eq!(framing.status(), ProbeStatus::Unexpected);
    }

    #[test]
    fn a_battery_reply_is_published_as_a_reviewed_short_layout() {
        let result = ProbeResult::from_reply(
            ProbeId::Battery,
            ModelDriver::A3062,
            ChecksumKind::Suffix,
            &[3, 4],
            Duration::from_millis(11),
        );
        assert_eq!(result.status(), ProbeStatus::Ok);
        let body = decoded_body(result.response_hex().expect("published battery reply"));
        assert_eq!(body, [3, 4]);
    }

    #[test]
    fn an_unreviewed_reply_payload_is_unexpected_and_never_published() {
        // A battery probe answer that carries a serial-shaped payload is not a
        // reviewed `01 03` layout, so it must never reach the manifest.
        let mut session = DiagnosticSession::new(ModelDriver::A3062);
        let stored = session.record_probe(ProbeResult::from_reply(
            ProbeId::Battery,
            ModelDriver::A3062,
            ChecksumKind::Suffix,
            A3062_SERIAL,
            Duration::from_millis(9),
        ));
        assert_eq!(stored.status(), ProbeStatus::Unexpected);
        assert_eq!(stored.response_hex(), None);
        assert!(
            !session
                .manifest_json()
                .expect("manifest")
                .contains("3062TEST00000000")
        );
    }

    #[test]
    fn the_a3062_serial_is_masked_before_the_manifest() {
        let body = frame_body(include_bytes!("../../../data/a3062-pilot-state.bin"));
        let mut body = body;
        body[7..23].copy_from_slice(A3062_SERIAL);
        let mut session = DiagnosticSession::new(ModelDriver::A3062);
        session.set_note("user note beside the masked reply");
        let stored = session.record_probe(ProbeResult::from_reply(
            ProbeId::State,
            ModelDriver::A3062,
            ChecksumKind::Suffix,
            &body,
            Duration::from_millis(12),
        ));
        assert_eq!(stored.status(), ProbeStatus::Ok);

        let manifest = session.manifest_json().expect("manifest");
        assert!(!manifest.contains("3062TEST00000000"));
        assert!(!manifest.contains(&hex_contiguous(A3062_SERIAL)));
        let value: Value = serde_json::from_str(&manifest).expect("manifest JSON");
        let response = value["probes"][0]["responseHex"]
            .as_str()
            .expect("published state reply");
        let stored_body = decoded_body(response);
        assert_eq!(&stored_body[7..23], &[0; 16]);
    }

    #[test]
    fn the_a3954_device_and_case_serials_are_masked_before_the_manifest() {
        let mut body = frame_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        body[16..32].copy_from_slice(A3954_SERIAL);
        body[38..44].copy_from_slice(A3954_CASE_SERIAL);
        let mut session = DiagnosticSession::new(ModelDriver::A3954);
        session.record_probe(ProbeResult::from_reply(
            ProbeId::State,
            ModelDriver::A3954,
            ChecksumKind::Suffix,
            &body,
            Duration::from_millis(12),
        ));

        let manifest = session.manifest_json().expect("manifest");
        for marker in [A3954_SERIAL.as_slice(), A3954_CASE_SERIAL] {
            let text = std::str::from_utf8(marker).expect("ASCII marker");
            assert!(!manifest.contains(text));
            assert!(!manifest.contains(&hex_contiguous(marker)));
        }
        let value: Value = serde_json::from_str(&manifest).expect("manifest JSON");
        let stored_body = decoded_body(
            value["probes"][0]["responseHex"]
                .as_str()
                .expect("published state reply"),
        );
        assert_eq!(&stored_body[16..32], &[0; 16]);
        assert_eq!(&stored_body[38..44], &[0; 6]);
    }

    #[test]
    fn the_manifest_carries_the_schema_model_probes_frame_count_and_redaction_flags() {
        let mut session = DiagnosticSession::new(ModelDriver::A3062);
        session.record_probe(ProbeResult::timeout(
            ProbeId::State,
            Duration::from_millis(4001),
        ));
        session.record_probe(ProbeResult::rejected(
            ProbeId::Battery,
            DecodeError::ChecksumMismatch,
            Duration::from_millis(6),
        ));

        let value = probe_manifest(&session);
        assert_eq!(value["schema"], 2);
        assert_eq!(value["model"], "A3062");
        assert_eq!(value["note"], "");
        assert_eq!(value["probeCount"], 2);
        assert_eq!(value["frameCount"], 0);
        assert_eq!(value["probes"][0]["id"], "state");
        assert_eq!(value["probes"][0]["status"], "timeout");
        assert_eq!(value["probes"][0]["elapsedMs"], 4001);
        assert_eq!(value["probes"][1]["id"], "battery");
        assert_eq!(value["probes"][1]["status"], "checksumError");
        assert_eq!(value["redaction"]["serials"], true);
        assert_eq!(value["redaction"]["addresses"], true);
        assert_eq!(value["redaction"]["unreviewedResponses"], true);
    }

    #[test]
    fn the_optional_note_is_escaped_in_the_manifest_and_kept_out_of_the_issue_url() {
        let note = "left earbud \"pops\"\nnext line\ttab \\ slash — ünïcode";
        let mut session = DiagnosticSession::new(ModelDriver::A3062);
        assert_eq!(session.note(), "", "a new report has no note");
        session.set_note(note);
        assert_eq!(session.note(), note);

        let value = probe_manifest(&session);
        assert_eq!(
            value["note"], note,
            "the manifest round-trips quotes, newlines, tabs and non-ASCII text"
        );
        let issue_url = session.issue_url();
        assert!(
            !issue_url.contains("pops"),
            "the prefilled issue URL never carries user text: {issue_url}"
        );

        let builder_form = DiagnosticSession::without_model().with_note("builder note");
        assert_eq!(builder_form.note(), "builder note");
        assert_eq!(probe_manifest(&builder_form)["note"], "builder note");
        assert_eq!(
            probe_manifest(&builder_form)["model"],
            serde_json::Value::Null
        );
    }

    #[test]
    fn the_frame_count_matches_the_captured_records() {
        let mut tap = openscl4_diagnostics::WireTap::new(NonZeroUsize::new(4).unwrap());
        tap.set_enabled(true);
        let mut decoder = FrameDecoder::default();
        decoder.push(include_bytes!("../../../data/a3062-pilot-state.bin"));
        let state = decoder.next_frame().unwrap().unwrap();
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3062),
            ChecksumKind::Suffix,
            &state,
        );
        tap.record_undecoded(
            Duration::from_millis(1),
            Direction::Inbound,
            3,
            openscl4_diagnostics::UndecodedFrame::Incomplete,
        );

        let mut session = DiagnosticSession::new(ModelDriver::A3062);
        session.set_frames(tap.records().cloned());
        assert_eq!(session.frames().len(), 2);
        assert_eq!(probe_manifest(&session)["frameCount"], 2);
    }

    #[test]
    fn the_issue_url_names_only_the_model_and_probe_statuses() {
        let mut body = frame_body(include_bytes!("../../../data/a3062-pilot-state.bin"));
        body[7..23].copy_from_slice(A3062_SERIAL);
        let mut session = DiagnosticSession::new(ModelDriver::A3062);
        session.record_probe(ProbeResult::from_reply(
            ProbeId::State,
            ModelDriver::A3062,
            ChecksumKind::Suffix,
            &body,
            Duration::from_millis(12),
        ));
        session.record_probe(ProbeResult::timeout(
            ProbeId::Battery,
            Duration::from_millis(3001),
        ));

        let url = session.issue_url();
        assert!(url.starts_with("https://github.com/SckraT/OpenSCL4/issues/new?"));
        assert!(url.contains("A3062"));
        assert!(url.contains("state"));
        assert!(url.contains("timeout"));
        let lowered = url.to_ascii_lowercase();
        assert!(!lowered.contains("3062test"));
        assert!(!lowered.contains(&hex_contiguous(A3062_SERIAL)));
    }

    #[test]
    fn the_export_contains_the_three_entries_and_the_sanitized_capture() {
        let mut body = frame_body(include_bytes!("../../../data/a3062-pilot-state.bin"));
        body[7..23].copy_from_slice(A3062_SERIAL);
        let frame = openscl4_protocol::Frame {
            direction: Direction::Inbound,
            command: [0x01, 0x01],
            body: body.clone().into(),
        };
        let mut tap = openscl4_diagnostics::WireTap::new(NonZeroUsize::new(4).unwrap());
        tap.set_enabled(true);
        tap.record_frame(
            Duration::ZERO,
            Some(ModelDriver::A3062),
            ChecksumKind::Suffix,
            &frame,
        );

        let mut session = DiagnosticSession::new(ModelDriver::A3062);
        session.set_frames(tap.records().cloned());
        session.set_note("user observed an artefact");
        session.record_probe(ProbeResult::from_reply(
            ProbeId::State,
            ModelDriver::A3062,
            ChecksumKind::Suffix,
            &body,
            Duration::from_millis(12),
        ));
        let before = session.clone();

        let bytes = session.export_zip().expect("in-memory ZIP");
        assert_eq!(session, before, "export must not change the session");
        let mut archive = ZipArchive::new(std::io::Cursor::new(&bytes)).expect("zip");
        assert_eq!(archive.len(), 3);
        assert_eq!(
            archive.by_index(0).unwrap().name().unwrap(),
            "manifest.json"
        );
        assert_eq!(archive.by_index(1).unwrap().name().unwrap(), "frames.jsonl");
        assert_eq!(archive.by_index(2).unwrap().name().unwrap(), "README.txt");

        let manifest = zip_text(&bytes, "manifest.json");
        let parsed: Value = serde_json::from_str(&manifest).expect("manifest JSON");
        assert_eq!(parsed["model"], "A3062");
        assert_eq!(parsed["note"], "user observed an artefact");
        assert!(
            !manifest.contains("3062TEST00000000"),
            "the note must not expose the serial the reply masked"
        );
        let frames = zip_text(&bytes, "frames.jsonl");
        assert!(frames.contains("\"outcome\":\"sanitized\""));
        assert!(!frames.contains("3062TEST00000000"));
        assert!(!frames.contains(&hex_contiguous(A3062_SERIAL)));
        let readme = zip_text(&bytes, "README.txt");
        assert!(readme.contains("manifest.json"));
        assert!(readme.contains("frames.jsonl"));
        assert!(readme.contains("never uploads"));
        assert!(readme.contains("optional note"));
    }

    #[test]
    fn the_file_export_replaces_the_destination_and_keeps_the_manifest() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("diagnostics.zip");
        std::fs::write(&path, b"previous archive").unwrap();
        let mut session = DiagnosticSession::new(ModelDriver::A3062);
        session.record_probe(ProbeResult::timeout(
            ProbeId::State,
            Duration::from_millis(3001),
        ));

        export_zip(&path, &session).expect("file ZIP");
        let bytes = std::fs::read(&path).expect("written archive");
        let manifest = zip_text(&bytes, "manifest.json");
        assert!(manifest.contains("\"probeCount\": 1"));
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 1);
    }

    fn hex_contiguous(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}
