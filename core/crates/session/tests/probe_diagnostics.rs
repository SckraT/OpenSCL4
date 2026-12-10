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
        CommandError, ConnectionState, DiagnosticRunError, DispatchError, ReconnectPolicy,
        SessionCommand, SessionRunner,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use tokio::sync::mpsc;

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

    struct ProbeDevice {
        state: Vec<u8>,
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
                state,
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
            Ok(Box::new(ProbeLink {
                tx: ProbeTx {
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
        decoder: FrameDecoder,
        replies: mpsc::UnboundedSender<Result<Bytes, TransportError>>,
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
                        .send(Err(TransportError::Disconnected))
                        .map_err(|_| TransportError::Closed)?;
                    return Ok(());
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
                        .send(Ok(reply))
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

    struct ProbeRx(mpsc::UnboundedReceiver<Result<Bytes, TransportError>>);

    #[async_trait]
    impl LinkRx for ProbeRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            self.0.recv().await.unwrap_or(Err(TransportError::Closed))
        }
    }
}
