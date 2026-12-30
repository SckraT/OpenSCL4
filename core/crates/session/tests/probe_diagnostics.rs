#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use bytes::Bytes;
    use openscl4_diagnostics::{ProbeId, ProbeStatus};
    use openscl4_models::{IDENTITY_COMMAND, ModelDriver, STATE_COMMAND};
    use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
    use openscl4_session::{
        CommandError, ConnectionState, DiagnosticCaptureError, DiagnosticRunError, DispatchError,
        ReconnectPolicy, SessionCommand, SessionRunner,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use tokio::sync::{mpsc, oneshot};

    const MAC: [u8; 6] = *b"MAC001";
    const A3027_SERIAL: &[u8; 16] = b"3027TEST00000000";

    /// Every outbound frame the virtual device received, in order.
    type SentFrames = Arc<Mutex<Vec<([u8; 2], Vec<u8>)>>>;

    fn target() -> ConnectTarget {
        ConnectTarget {
            mac: RedactedMac::from_octets(MAC),
            service: None,
        }
    }

    fn a3027_state() -> Vec<u8> {
        let mut decoder = FrameDecoder::default();
        decoder.push(include_bytes!("../../../data/a3027-state.bin"));
        decoder
            .next_frame()
            .expect("valid fixture")
            .expect("one state frame")
            .body
            .to_vec()
    }

    #[tokio::test(start_paused = true)]
    async fn the_session_runs_the_three_read_only_probes_and_returns_a_typed_report() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let sent = device.sent();
        let handle = SessionRunner::start(device, target());
        let mut events = handle.events();
        let view = handle.confirmed_view().await.expect("confirmed A3027");

        let report = handle
            .run_diagnostics_in_generation(view.generation)
            .await
            .expect("diagnostic run");

        assert_eq!(report.model(), Some(ModelDriver::A3027));
        assert_eq!(
            report
                .probes()
                .iter()
                .map(|result| (result.id(), result.status()))
                .collect::<Vec<_>>(),
            vec![
                (ProbeId::State, ProbeStatus::Ok),
                (ProbeId::Battery, ProbeStatus::Ok),
                (ProbeId::Charging, ProbeStatus::Ok),
            ]
        );
        assert!(
            report
                .probes()
                .iter()
                .all(|result| result.response_hex().is_some()),
            "every reviewed reply is published"
        );
        assert_eq!(report.frame_count(), 0, "capture starts disabled");

        let manifest = report.manifest_json().expect("manifest");
        assert!(manifest.contains("\"model\": \"A3027\""));
        assert!(!manifest.contains(std::str::from_utf8(A3027_SERIAL).expect("ASCII serial")));
        assert!(!manifest.contains(&hex_of(A3027_SERIAL)));
        assert!(
            !report
                .issue_url()
                .contains(std::str::from_utf8(A3027_SERIAL).expect("ASCII serial"))
        );

        // Neither the report nor a published session event carries the serial.
        use std::fmt::Write;
        let mut log = format!("{report:?}");
        while let Ok(event) = events.try_recv() {
            writeln!(log, "{event:?}").expect("format structured event");
        }
        assert!(!log.contains(std::str::from_utf8(A3027_SERIAL).expect("ASCII serial")));
        assert!(!log.contains(&hex_of(A3027_SERIAL)));
        assert!(!log.contains("3027TEST"));

        let sent = sent.lock().expect("sent frames").clone();
        for (command, _) in &sent {
            assert_eq!(
                command[1] & 0x80,
                0,
                "the diagnostic run transmitted a write-looking command {command:02X?}"
            );
        }
        assert!(sent.iter().any(|(command, _)| *command == [0x01, 0x03]));
        assert!(sent.iter().any(|(command, _)| *command == [0x01, 0x04]));
        assert_eq!(
            sent.iter()
                .filter(|(command, body)| *command == STATE_COMMAND && body.is_empty())
                .count(),
            2,
            "the startup read and the state probe"
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_probe_times_out_without_failing_the_other_probes() {
        let device = ProbeDevice::new(ProbeReply::Silent, ProbeReply::body(&[0]));
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");

        let report = handle
            .run_diagnostics_in_generation(view.generation)
            .await
            .expect("diagnostic run");

        let results = report.probes();
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].status(), ProbeStatus::Ok);
        assert_eq!(results[1].status(), ProbeStatus::Timeout);
        assert!(results[1].elapsed_ms() >= 3000);
        assert_eq!(results[1].response_hex(), None);
        assert_eq!(results[2].status(), ProbeStatus::Ok);
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn an_empty_reply_is_reported_as_empty() {
        let device = ProbeDevice::new(ProbeReply::body(&[]), ProbeReply::body(&[1]));
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");

        let report = handle
            .run_diagnostics_in_generation(view.generation)
            .await
            .expect("diagnostic run");

        assert_eq!(report.probes()[1].status(), ProbeStatus::Empty);
        assert_eq!(report.probes()[1].response_hex(), None);
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unreviewed_reply_payload_is_unexpected_and_not_published() {
        // A `01 03` answer carrying sixteen serial bytes is not a reviewed
        // battery layout.
        let device = ProbeDevice::new(ProbeReply::body(A3027_SERIAL), ProbeReply::body(&[1]));
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");

        let report = handle
            .run_diagnostics_in_generation(view.generation)
            .await
            .expect("diagnostic run");

        assert_eq!(report.probes()[1].status(), ProbeStatus::Unexpected);
        assert_eq!(report.probes()[1].response_hex(), None);
        assert!(
            !report
                .manifest_json()
                .expect("manifest")
                .contains(std::str::from_utf8(A3027_SERIAL).expect("ASCII serial"))
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn a_bad_checksum_reply_is_reported_as_checksum_error() {
        let mut reply = encode_frame(Inbound, [0x01, 0x03], &[3, 4])
            .expect("battery reply")
            .to_vec();
        *reply.last_mut().expect("checksum byte") ^= 1;
        let device = ProbeDevice::new(ProbeReply::raw(reply), ProbeReply::body(&[1]));
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");

        let report = handle
            .run_diagnostics_in_generation(view.generation)
            .await
            .expect("diagnostic run");

        assert_eq!(report.probes()[1].status(), ProbeStatus::ChecksumError);
        assert_eq!(report.probes()[1].response_hex(), None);
        assert_eq!(report.probes()[2].status(), ProbeStatus::Ok);
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn a_replaced_generation_never_starts_a_probe_run() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let sent = device.sent();
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");

        let error = handle
            .run_diagnostics_in_generation(view.generation + 1)
            .await
            .expect_err("a stale generation is refused");
        assert!(
            matches!(error, DiagnosticRunError::GenerationChanged),
            "the stale run is refused before any frame: {error:?}"
        );
        assert!(
            !sent
                .lock()
                .expect("sent frames")
                .iter()
                .any(|(command, _)| *command == [0x01, 0x03] || *command == [0x01, 0x04]),
            "no probe frame was sent for the refused generation"
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn a_generation_replaced_during_a_probe_run_returns_no_report() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]))
            .fail_charging_probe_on_first_connection();
        let sent = device.sent();
        let connections = device.connections();
        let handle = SessionRunner::start_with_policy(device, target(), ReconnectPolicy::Internal);
        let original = handle.confirmed_view().await.expect("confirmed A3027");
        assert!(matches!(original.connection, ConnectionState::Ready(_)));
        let generation = original.generation;
        drop(original);

        let error = handle
            .run_diagnostics_in_generation(generation)
            .await
            .expect_err("a run replaced mid-probe must not return a report");
        assert!(
            matches!(
                error,
                DiagnosticRunError::GenerationChanged
                    | DiagnosticRunError::Command(CommandError::Disconnected)
            ),
            "the run reports the typed connection change instead of a report: {error:?}"
        );
        assert!(
            sent.lock()
                .expect("sent frames")
                .iter()
                .any(|(command, _)| *command == [0x01, 0x04]),
            "the replaced run reached the charging probe"
        );

        let mut view = handle.subscribe();
        let recovered = view
            .wait_for(|view| {
                matches!(view.connection, ConnectionState::Ready(_)) && view.generation > generation
            })
            .await
            .expect("reconnected view");
        let recovered_generation = recovered.generation;
        drop(recovered);
        assert_eq!(*connections.lock().expect("connection count"), 2);

        // The page may not reuse the replaced generation: a command stamped with
        // it is refused, and only the new generation can produce a report.
        assert!(matches!(
            handle.dispatch_in_generation(
                SessionCommand::DiagnosticProbe(ProbeId::Battery),
                generation
            ),
            Err(DispatchError::NotReady)
        ));
        let report = handle
            .run_diagnostics_in_generation(recovered_generation)
            .await
            .expect("new generation run");
        assert_eq!(report.probes().len(), 3);
        assert_eq!(report.model(), Some(ModelDriver::A3027));
        assert_eq!(report.note(), "", "a new run starts with no note");
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn an_unidentified_device_refuses_the_run_without_claiming_reads_are_available() {
        // The framing is valid, but no registered model identifies this state.
        let device = ProbeDevice::with_state(
            vec![0; 12],
            ProbeReply::body(&[3, 4]),
            ProbeReply::body(&[1]),
        );
        let sent = device.sent();
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("unidentified view");
        assert!(matches!(view.connection, ConnectionState::Unidentified(_)));

        let error = handle
            .run_diagnostics_in_generation(view.generation)
            .await
            .expect_err("an unidentified device has no probe layout");
        assert!(
            matches!(error, DiagnosticRunError::Unidentified),
            "the run reports the typed cause for #320: {error:?}"
        );
        let text = error.to_string();
        assert!(
            text.contains("unidentified"),
            "the cause names the unidentified device: {text}"
        );
        assert!(
            !text.contains("read-only"),
            "the cause must not claim that reads are still available: {text}"
        );
        assert!(
            !sent
                .lock()
                .expect("sent frames")
                .iter()
                .any(|(command, _)| *command == [0x01, 0x03] || *command == [0x01, 0x04]),
            "no probe frame is sent to an unidentified device"
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn the_report_export_writes_the_manifest_probes_and_the_captured_frames() {
        let directory = tempfile::tempdir().expect("local export directory");
        let path = directory.path().join("diagnostics.zip");
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let handle = SessionRunner::start(device, target());
        handle.set_frame_capture_enabled(true);
        let view = handle.confirmed_view().await.expect("confirmed A3027");

        let report = handle
            .run_diagnostics_in_generation(view.generation)
            .await
            .expect("diagnostic run");
        assert!(report.frame_count() > 0, "the capture is the frame source");
        let report = report.with_note("left earbud \"pops\" during the run");
        handle
            .export_diagnostics_report(&path, report)
            .await
            .expect("report export");

        let bytes = std::fs::read(&path).expect("written archive");
        let archive = zip_text(&bytes, "manifest.json");
        let manifest: serde_json::Value = serde_json::from_str(&archive).expect("manifest JSON");
        assert_eq!(manifest["model"], "A3027");
        assert_eq!(manifest["note"], "left earbud \"pops\" during the run");
        assert_eq!(manifest["probeCount"], 3);
        assert_eq!(manifest["probes"][0]["id"], "state");
        assert!(manifest["frameCount"].as_u64().expect("frame count") > 0);
        assert_eq!(manifest["redaction"]["serials"], true);
        assert_eq!(manifest["redaction"]["addresses"], true);

        let frames = zip_text(&bytes, "frames.jsonl");
        assert!(!frames.contains("3027TEST00000000"));
        assert!(!frames.contains(&hex_of(A3027_SERIAL)));
        assert!(
            !bytes
                .windows(A3027_SERIAL.len())
                .any(|window| window == A3027_SERIAL)
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn separate_probe_runs_exclude_pre_consent_exchange() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let handle = SessionRunner::start(device, target());
        handle.set_frame_capture_enabled(true);
        let view = handle.confirmed_view().await.expect("confirmed A3027");
        let first = handle
            .start_diagnostic_capture(view.generation)
            .expect("start first capture")
            .run_probes()
            .await
            .expect("first run");
        handle.set_frame_capture_enabled(false);
        handle.set_frame_capture_enabled(true);
        let second = handle
            .start_diagnostic_capture(view.generation)
            .expect("start second capture")
            .run_probes()
            .await
            .expect("second run");
        assert_eq!(
            first.frame_count(),
            6,
            "first run excludes startup exchange"
        );
        assert_eq!(
            second.frame_count(),
            6,
            "second run excludes frames of the first"
        );
        for report in [first, second] {
            assert_eq!(
                report
                    .probes()
                    .iter()
                    .map(|probe| (probe.id(), probe.status()))
                    .collect::<Vec<_>>(),
                vec![
                    (ProbeId::State, ProbeStatus::Ok),
                    (ProbeId::Battery, ProbeStatus::Ok),
                    (ProbeId::Charging, ProbeStatus::Ok),
                ]
            );
        }
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn scoped_capture_ring_and_repeated_zip_export_do_not_mix_runs() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let injector = device.injector.clone();
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");
        injector.send_markers([0x50]).await;

        let mut previous: Option<(openscl4_session::DiagnosticSession, String)> = None;
        for (marker, count) in [(0x51, 0), (0x52, 1), (0x53, 256), (0x54, 257)] {
            let capture = handle
                .start_diagnostic_capture(view.generation)
                .expect("start capture");
            // An extra distinct first marker proves the 257th record really
            // evicts the oldest record instead of dropping a different one.
            let markers = (0..count).map(|index| {
                if count == 257 && index == 0 {
                    0x55
                } else {
                    marker
                }
            });
            injector.send_markers(markers).await;
            let report = capture.finish_capture().expect("finish capture");
            assert_eq!(report.frame_count(), count.min(256), "ring count {count}");
            assert!(report.probes().is_empty(), "capture only, no probes");
            let bytes = report.export_zip().expect("pathless ZIP");
            let manifest: serde_json::Value =
                serde_json::from_str(&zip_text(&bytes, "manifest.json")).expect("manifest");
            assert_eq!(manifest["schema"], 2);
            assert_eq!(manifest["probeCount"], 0);
            assert_eq!(manifest["frameCount"], count.min(256));
            let frames = zip_text(&bytes, "frames.jsonl");
            for line in frames.lines() {
                let record: serde_json::Value = serde_json::from_str(line).expect("record");
                assert_eq!(record["command"], serde_json::json!([0x66, marker]));
                assert_eq!(record["outcome"], "metadata_only");
                assert!(record.get("frame_hex").is_none(), "unreviewed bytes hidden");
            }
            assert_eq!(frames.lines().count(), count.min(256));

            if let Some((old, original_frames)) = previous.take() {
                let later_zip = old.export_zip().expect("repeat export");
                assert_eq!(zip_text(&later_zip, "frames.jsonl"), original_frames);
            }
            previous = Some((report, frames));
        }
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn replacement_and_late_cancel_or_finish_leave_new_capture_running() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let injector = device.injector.clone();
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");
        let first = handle
            .start_diagnostic_capture(view.generation)
            .expect("first capture");
        injector.send_markers([0x51]).await;
        let second = handle
            .start_diagnostic_capture(view.generation)
            .expect("second capture");
        assert!(matches!(
            first.finish_capture(),
            Err(DiagnosticCaptureError::Superseded)
        ));
        injector.send_markers([0x52]).await;
        let third = handle
            .start_diagnostic_capture(view.generation)
            .expect("third capture");
        second.cancel();
        injector.send_markers([0x53, 0x53]).await;
        let report = third
            .finish_capture()
            .expect("late cancel does not stop third capture");
        let frames = zip_text(&report.export_zip().expect("zip"), "frames.jsonl");
        assert_eq!(frames.lines().count(), 2);
        for line in frames.lines() {
            let record: serde_json::Value = serde_json::from_str(line).expect("record");
            assert_eq!(record["command"], serde_json::json!([0x66, 0x53]));
        }

        let cancelled = handle
            .start_diagnostic_capture(view.generation)
            .expect("start");
        injector.send_markers([0x54]).await;
        cancelled.cancel();
        injector.send_markers([0x55]).await;
        let fresh = handle
            .start_diagnostic_capture(view.generation)
            .expect("fresh");
        assert_eq!(
            fresh
                .finish_capture()
                .expect("empty snapshot")
                .frame_count(),
            0
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn scoped_capture_and_desktop_pause_are_independent() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let injector = device.injector.clone();
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");
        handle.set_frame_capture_enabled(true);
        injector.send_markers([0x51]).await;
        let scoped = handle
            .start_diagnostic_capture(view.generation)
            .expect("start");
        handle.set_frame_capture_enabled(false);
        injector.send_markers([0x52]).await;
        assert_eq!(
            scoped
                .finish_capture()
                .expect("not disabled by desktop pause")
                .frames()[0]
                .metadata
                .command,
            Some([0x66, 0x52])
        );

        handle.set_frame_capture_enabled(true);
        let scoped = handle
            .start_diagnostic_capture(view.generation)
            .expect("start");
        scoped.cancel();
        injector.send_markers([0x53]).await;
        handle.set_frame_capture_enabled(false);
        let directory = tempfile::tempdir().expect("directory");
        let path = directory.path().join("desktop.zip");
        handle
            .export_diagnostics(&path)
            .await
            .expect("desktop export");
        let frames = zip_text(&std::fs::read(path).expect("archive"), "frames.jsonl");
        let commands = frames
            .lines()
            .map(|line| {
                serde_json::from_str::<serde_json::Value>(line).expect("record")["command"].clone()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            commands,
            vec![
                serde_json::json!([0x66, 0x51]),
                serde_json::json!([0x66, 0x53])
            ]
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn replaced_probe_future_cannot_publish_its_report_or_stop_new_capture() {
        let device = ProbeDevice::new(ProbeReply::Silent, ProbeReply::body(&[1]));
        let injector = device.injector.clone();
        let sent = device.sent();
        let handle = SessionRunner::start(device, target());
        let generation = handle.confirmed_view().await.expect("confirmed").generation;
        let old = handle.start_diagnostic_capture(generation).expect("old");
        let (progress, mut observed) = mpsc::unbounded_channel();
        let task = tokio::spawn(old.run_probes_with_progress(move |probe| {
            progress.send(probe.id()).expect("progress");
        }));
        assert_eq!(observed.recv().await, Some(ProbeId::State));
        // The silent second probe has been admitted but not completed. The
        // new owner must survive the old command's eventual timeout.
        for _ in 0..20 {
            if sent
                .lock()
                .expect("sent frames")
                .iter()
                .any(|(command, _)| *command == [0x01, 0x03])
            {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert!(
            sent.lock()
                .expect("sent frames")
                .iter()
                .any(|(command, _)| *command == [0x01, 0x03])
        );
        let replacement = handle
            .start_diagnostic_capture(generation)
            .expect("new owner");
        injector.send_markers([0x54]).await;
        assert!(matches!(
            task.await.expect("old task"),
            Err(DiagnosticCaptureError::Superseded)
        ));
        assert_eq!(observed.recv().await, None, "no stale probe progress");
        assert!(
            !sent
                .lock()
                .expect("sent frames")
                .iter()
                .any(|(command, _)| *command == [0x01, 0x04])
        );
        injector.send_markers([0x55]).await;
        let report = replacement
            .finish_capture()
            .expect("new owner remains active");
        assert_eq!(
            report
                .frames()
                .iter()
                .map(|record| record.metadata.command)
                .collect::<Vec<_>>(),
            vec![Some([0x66, 0x54]), Some([0x66, 0x55])]
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn a_probe_queued_by_a_replaced_capture_is_not_outbound_in_the_new_run() {
        use std::{
            future::{Future, poll_fn},
            task::Poll,
        };

        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let injector = device.injector.clone();
        let sent = device.sent();
        let handle = SessionRunner::start(device, target());
        let generation = handle.confirmed_view().await.expect("confirmed").generation;
        let before = sent.lock().expect("wire").len();
        let old = handle.start_diagnostic_capture(generation).expect("old");
        let mut queued = Box::pin(old.run_probes());

        // The current-thread runtime cannot drive the runner until we yield.
        // On this first poll the old run enqueues State and waits for its result.
        poll_fn(|cx| {
            assert!(queued.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        assert_eq!(sent.lock().expect("wire").len(), before);
        let replacement = handle
            .start_diagnostic_capture(generation)
            .expect("replacement");
        assert!(matches!(
            queued.await,
            Err(DiagnosticCaptureError::Superseded)
        ));
        assert_eq!(sent.lock().expect("wire")[before].0, STATE_COMMAND);

        injector.send_markers([0x55]).await;
        let report = replacement
            .finish_capture()
            .expect("new owner remains active");
        // A late incoming response cannot always be attributed on this wire;
        // the outgoing probe, however, has a known initiating run.
        assert!(!report.frames().iter().any(|record| {
            record.metadata.direction == Direction::Outbound
                && record.metadata.command == Some(STATE_COMMAND)
        }));
        assert!(
            report
                .frames()
                .iter()
                .any(|record| { record.metadata.command == Some([0x66, 0x55]) })
        );
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn a_bad_checksum_from_a_replaced_capture_cannot_fail_the_new_state_probe() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let injector = device.injector.clone();
        let tail = Arc::clone(&device.before_next_state_reply);
        let handle = SessionRunner::start(device, target());
        let generation = handle.confirmed_view().await.expect("A3027").generation;
        let old = handle
            .start_diagnostic_capture(generation)
            .expect("old run");

        // The link reader consumes the marker before replacement. Only its
        // corrupted checksum arrives after the new run sends its state read.
        let mut marker = encode_frame(Inbound, [0x66, 0x51], b"old")
            .expect("marker")
            .to_vec();
        let checksum = marker.pop().expect("checksum") ^ 1;
        injector.send_chunks([Bytes::from(marker)]).await;
        *tail.lock().expect("tail") = Some(Bytes::from(vec![checksum]));
        let fresh = handle
            .start_diagnostic_capture(generation)
            .expect("new run");
        old.cancel();

        let report = fresh.run_probes().await.expect("diagnostic run");
        assert!(tail.lock().expect("tail").is_none());
        assert_eq!(
            report
                .probes()
                .iter()
                .map(|p| p.status())
                .collect::<Vec<_>>(),
            [ProbeStatus::Ok; 3]
        );
        assert_eq!(report.frame_count(), 6);
        assert_eq!(report.frames()[1].metadata.direction, Inbound);
        assert_eq!(report.frames()[1].metadata.command, Some(STATE_COMMAND));
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn a_checksum_error_in_the_same_capture_belongs_only_to_its_own_reply_window() {
        // The battery reply shares its read with the start of a corrupt
        // marker. The next read ends the marker and carries the charging reply.
        let mut battery = encode_frame(Inbound, [1, 3], &[3, 4])
            .expect("battery")
            .to_vec();
        let mut marker = encode_frame(Inbound, [0x66, 0x51], b"old")
            .expect("marker")
            .to_vec();
        let checksum = marker.pop().expect("checksum") ^ 1;
        battery.extend(marker);
        let mut charging = vec![checksum];
        charging.extend(encode_frame(Inbound, [1, 4], &[1]).expect("charging"));
        let device = ProbeDevice::new(ProbeReply::raw(battery), ProbeReply::raw(charging));
        let handle = SessionRunner::start(device, target());
        let generation = handle.confirmed_view().await.expect("A3027").generation;
        let capture = handle
            .start_diagnostic_capture(generation)
            .expect("capture");
        let report = capture.run_probes().await.expect("diagnostic run");
        assert_eq!(
            report.frame_count(),
            7,
            "the current run keeps the rejected marker"
        );
        assert_eq!(report.probes()[2].status(), ProbeStatus::Ok);
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn a_frame_started_before_consent_or_replacement_is_not_in_the_new_run() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]));
        let injector = device.injector.clone();
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("confirmed A3027");

        let old_frame = encode_frame(Inbound, [0x66, 0x51], b"old exchange").expect("frame");
        injector.send_chunks([old_frame.slice(..5)]).await;
        let first = handle
            .start_diagnostic_capture(view.generation)
            .expect("first capture");
        injector.send_chunks([old_frame.slice(5..)]).await;
        assert_eq!(
            first
                .finish_capture()
                .expect("pre-consent frame excluded")
                .frame_count(),
            0
        );
        let first = handle
            .start_diagnostic_capture(view.generation)
            .expect("next capture");

        let partial = encode_frame(Inbound, [0x66, 0x52], b"first run").expect("frame");
        injector.send_chunks([partial.slice(..6)]).await;
        let second = handle
            .start_diagnostic_capture(view.generation)
            .expect("second capture");
        first.cancel();
        // This read completes the old partial and starts a distinct new frame.
        let new_frame = encode_frame(Inbound, [0x66, 0x53], b"fresh exchange").expect("frame");
        let mut combined = partial.slice(6..).to_vec();
        combined.extend_from_slice(&new_frame);
        injector.send_chunks([Bytes::from(combined)]).await;
        let snapshot = second.finish_capture().expect("snapshot");
        assert_eq!(snapshot.frame_count(), 1);
        assert_eq!(snapshot.frames()[0].metadata.command, Some([0x66, 0x53]));
        assert!(snapshot.frames()[0].frame_bytes().is_none());
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn capture_only_on_an_unidentified_device_exports_without_any_probe() {
        let device = ProbeDevice::with_state(
            vec![0; 12],
            ProbeReply::body(&[3, 4]),
            ProbeReply::body(&[1]),
        );
        let sent = device.sent();
        let injector = device.injector.clone();
        let handle = SessionRunner::start(device, target());
        let view = handle.confirmed_view().await.expect("unidentified view");
        assert!(matches!(view.connection, ConnectionState::Unidentified(_)));
        let commands_before = sent.lock().expect("sent frames").len();
        let capture = handle
            .start_diagnostic_capture(view.generation)
            .expect("capture only");
        injector.send_markers([0x56]).await;
        let snapshot = capture.finish_capture().expect("snapshot");
        let zip = snapshot.export_zip().expect("pathless report");
        let manifest: serde_json::Value =
            serde_json::from_str(&zip_text(&zip, "manifest.json")).expect("manifest");
        assert!(manifest["model"].is_null());
        assert_eq!(manifest["probeCount"], 0);
        assert_eq!(manifest["frameCount"], 1);
        assert_eq!(sent.lock().expect("sent frames").len(), commands_before);
        assert!(matches!(
            handle
                .start_diagnostic_capture(view.generation)
                .expect("owner")
                .run_probes()
                .await,
            Err(DiagnosticCaptureError::Run(
                DiagnosticRunError::Unidentified
            ))
        ));
        assert_eq!(sent.lock().expect("sent frames").len(), commands_before);
        handle.close().await.expect("close");
    }

    #[tokio::test(start_paused = true)]
    async fn old_capture_and_stale_start_cannot_claim_a_reconnected_generation() {
        let device = ProbeDevice::new(ProbeReply::body(&[3, 4]), ProbeReply::body(&[1]))
            .fail_charging_probe_on_first_connection();
        let injector = device.injector.clone();
        let handle = SessionRunner::start_with_policy(device, target(), ReconnectPolicy::Internal);
        let generation = handle.confirmed_view().await.expect("confirmed").generation;
        let old = handle
            .start_diagnostic_capture(generation)
            .expect("old capture");
        injector.send_markers([0x51]).await;
        assert!(matches!(
            handle
                .dispatch_in_generation(
                    SessionCommand::DiagnosticProbe(ProbeId::Charging),
                    generation
                )
                .expect("probe")
                .wait()
                .await,
            Err(CommandError::Disconnected)
        ));
        let mut view = handle.subscribe();
        let recovered = view
            .wait_for(|view| {
                matches!(view.connection, ConnectionState::Ready(_)) && view.generation > generation
            })
            .await
            .expect("reconnect")
            .generation;
        assert!(matches!(
            old.finish_capture(),
            Err(DiagnosticCaptureError::Run(
                DiagnosticRunError::GenerationChanged
            ))
        ));
        let fresh = handle
            .start_diagnostic_capture(recovered)
            .expect("fresh capture");
        assert!(matches!(
            handle.start_diagnostic_capture(generation),
            Err(DiagnosticCaptureError::Run(
                DiagnosticRunError::GenerationChanged
            ))
        ));
        injector.send_markers([0x52]).await;
        let report = fresh.finish_capture().expect("fresh capture survived");
        assert_eq!(report.frame_count(), 1);
        assert_eq!(report.frames()[0].metadata.command, Some([0x66, 0x52]));
        handle.close().await.expect("close");
    }

    fn zip_text(bytes: &[u8], name: &str) -> String {
        use std::io::Read;
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
        let mut text = String::new();
        archive
            .by_name(name)
            .expect("entry")
            .read_to_string(&mut text)
            .expect("text entry");
        text
    }

    fn hex_of(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    use openscl4_protocol::Direction::Inbound;

    /// What the virtual device answers to one probe command.
    #[derive(Clone)]
    enum ProbeReply {
        /// An encoded reply with this body.
        Body(Vec<u8>),
        /// Raw bytes, used to send a frame with a bad checksum.
        Raw(Vec<u8>),
        /// No reply at all.
        Silent,
    }

    impl ProbeReply {
        fn body(body: &[u8]) -> Self {
            Self::Body(body.to_vec())
        }

        fn raw(bytes: Vec<u8>) -> Self {
            Self::Raw(bytes)
        }
    }

    enum ProbeInbound {
        Data(Result<Bytes, TransportError>),
        Drained(oneshot::Sender<()>),
    }

    // A barrier is acknowledged only when the link reader asks for another
    // chunk, after decoding the injected chunks. No wall-clock sleeps.
    #[derive(Clone, Default)]
    struct Injector(Arc<Mutex<Option<mpsc::UnboundedSender<ProbeInbound>>>>);

    impl Injector {
        async fn send_chunks(&self, chunks: impl IntoIterator<Item = Bytes>) {
            let tx = self
                .0
                .lock()
                .expect("injector")
                .clone()
                .expect("connected link");
            for bytes in chunks {
                tx.send(ProbeInbound::Data(Ok(bytes)))
                    .expect("inject frame");
            }
            let (drained, received) = oneshot::channel();
            tx.send(ProbeInbound::Drained(drained)).expect("barrier");
            received.await.expect("frames drained");
        }

        async fn send_markers(&self, markers: impl IntoIterator<Item = u8>) {
            self.send_chunks(markers.into_iter().map(|marker| {
                encode_frame(Inbound, [0x66, marker], b"unreviewed marker").expect("marker frame")
            }))
            .await;
        }
    }

    struct ProbeDevice {
        before_next_state_reply: Arc<Mutex<Option<Bytes>>>,
        state: Vec<u8>,
        injector: Injector,
        battery: ProbeReply,
        charging: ProbeReply,
        sent: SentFrames,
        connections: Arc<Mutex<usize>>,
        /// Whether the first connection drops its link when the charging probe
        /// is sent, so the session reconnects on a replaced generation.
        fail_charging_on_first_connection: bool,
    }

    impl ProbeDevice {
        fn new(battery: ProbeReply, charging: ProbeReply) -> Self {
            Self::with_state(a3027_state(), battery, charging)
        }

        fn with_state(state: Vec<u8>, battery: ProbeReply, charging: ProbeReply) -> Self {
            Self {
                before_next_state_reply: Arc::default(),
                state,
                injector: Injector::default(),
                battery,
                charging,
                sent: Arc::new(Mutex::new(Vec::new())),
                connections: Arc::new(Mutex::new(0)),
                fail_charging_on_first_connection: false,
            }
        }

        fn fail_charging_probe_on_first_connection(mut self) -> Self {
            self.fail_charging_on_first_connection = true;
            self
        }

        fn sent(&self) -> SentFrames {
            Arc::clone(&self.sent)
        }

        fn connections(&self) -> Arc<Mutex<usize>> {
            Arc::clone(&self.connections)
        }
    }

    #[async_trait]
    impl TransportProvider for ProbeDevice {
        async fn connect(
            &self,
            _: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let connection = {
                let mut connections = self.connections.lock().expect("connection count");
                *connections += 1;
                *connections
            };
            let (replies, incoming) = mpsc::unbounded_channel();
            *self.injector.0.lock().expect("injector") = Some(replies.clone());
            Ok(Box::new(ProbeLink {
                tx: ProbeTx {
                    before_next_state_reply: Arc::clone(&self.before_next_state_reply),
                    decoder: FrameDecoder::default(),
                    replies,
                    state: self.state.clone(),
                    battery: self.battery.clone(),
                    charging: self.charging.clone(),
                    sent: Arc::clone(&self.sent),
                    fail_charging: self.fail_charging_on_first_connection && connection == 1,
                },
                rx: ProbeRx(incoming),
            }))
        }
    }

    struct ProbeLink {
        tx: ProbeTx,
        rx: ProbeRx,
    }

    impl TransportLink for ProbeLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            (Box::new(self.tx), Box::new(self.rx))
        }
    }

    struct ProbeTx {
        before_next_state_reply: Arc<Mutex<Option<Bytes>>>,
        decoder: FrameDecoder,
        replies: mpsc::UnboundedSender<ProbeInbound>,
        state: Vec<u8>,
        battery: ProbeReply,
        charging: ProbeReply,
        sent: SentFrames,
        fail_charging: bool,
    }

    #[async_trait]
    impl LinkTx for ProbeTx {
        async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
            self.decoder.push(&request);
            while let Some(frame) = self.decoder.next_frame().map_err(|_| TransportError::Io)? {
                if frame.direction != Direction::Outbound {
                    continue;
                }
                self.sent
                    .lock()
                    .expect("sent frames")
                    .push((frame.command, frame.body.to_vec()));
                if !frame.body.is_empty() {
                    continue;
                }
                // A dropped link while the charging probe waits: the session
                // must replace the generation instead of returning a report that
                // also holds the state and battery results of the old link.
                if self.fail_charging && frame.command == [0x01, 0x04] {
                    self.replies
                        .send(ProbeInbound::Data(Err(TransportError::Disconnected)))
                        .map_err(|_| TransportError::Closed)?;
                    return Ok(());
                }
                if frame.command == STATE_COMMAND
                    && let Some(tail) = self.before_next_state_reply.lock().expect("tail").take()
                {
                    self.replies
                        .send(ProbeInbound::Data(Ok(tail)))
                        .map_err(|_| TransportError::Closed)?;
                }
                let reply = match frame.command {
                    // The A3027 has no recorded identity response: the session
                    // identifies it from the measured state after the identity
                    // read times out.
                    command if command == STATE_COMMAND => Some(
                        encode_frame(Inbound, command, &self.state)
                            .map_err(|_| TransportError::Io)?,
                    ),
                    [0x01, 0x03] => self.reply(&self.battery, [0x01, 0x03])?,
                    [0x01, 0x04] => self.reply(&self.charging, [0x01, 0x04])?,
                    command if command == IDENTITY_COMMAND => None,
                    _ => None,
                };
                if let Some(reply) = reply {
                    self.replies
                        .send(ProbeInbound::Data(Ok(reply)))
                        .map_err(|_| TransportError::Closed)?;
                }
            }
            Ok(())
        }

        async fn close(&mut self) {}
    }

    impl ProbeTx {
        fn reply(
            &self,
            reply: &ProbeReply,
            command: [u8; 2],
        ) -> Result<Option<Bytes>, TransportError> {
            match reply {
                ProbeReply::Body(body) => encode_frame(Inbound, command, body)
                    .map(Some)
                    .map_err(|_| TransportError::Io),
                ProbeReply::Raw(bytes) => Ok(Some(Bytes::copy_from_slice(bytes))),
                ProbeReply::Silent => Ok(None),
            }
        }
    }

    struct ProbeRx(mpsc::UnboundedReceiver<ProbeInbound>);

    #[async_trait]
    impl LinkRx for ProbeRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            loop {
                match self.0.recv().await {
                    Some(ProbeInbound::Data(data)) => return data,
                    Some(ProbeInbound::Drained(drained)) => {
                        let _ = drained.send(());
                    }
                    None => return Err(TransportError::Closed),
                }
            }
        }
    }
}
