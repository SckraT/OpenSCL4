//! Android A6.1.1 (#466): A3028/A3029 `autoPowerOff` through the shared session
//! and the Android bridge.
//!
//! The 67-byte A3028 body is the documented GitHub issue 141 example carried by
//! the legacy parser test (`a3028/packets/state_update_packet.rs`), with its
//! 16-byte serial replaced by the synthetic `3028TEST00000000` value and the
//! checksum recomputed. The 67-byte A3029 body is a reconstruction: the 60-byte
//! A3029 reference body from `core/data/a3028-a3029-mode-reference.json` plus
//! the same documented seven-byte `ExtraFields` block. The 70-byte A3028 body is
//! the flathub issue 34 example with the same serial masking; its ten-byte tail
//! is not the seven-byte `ExtraFields` block and is never read as auto power off.
//! No physical capture of the 67/70-byte states exists for this ticket.

use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{ModelDriver, ModelError, registry};
use openscl4_protocol::{Direction, FrameDecoder, encode_frame};
use openscl4_transport::{LinkRx, LinkTx, TransportError, TransportLink, TransportProvider};
use openscl4_transport_mock::{VirtualA3028, VirtualA3029};
use openscq30_lib::settings::Setting;

use super::{
    catalog::ModularSettingKind,
    parity_contract::{
        BoxedProvider, OpenCase, SentFrames, SnapshotVariant, assert_catalog_absence,
        catalog_entry, open_case_with, open_recording, parity_target, snapshot_of, string_json,
        wait_for, write_setting,
    },
    types::{
        ModularCommandFailure, ModularConnection, ModularRejection, ModularSnapshot,
        ModularWriteResult,
    },
};
use crate::client::ClientSettingAvailability;

/// The family's auto power off write command, spelled as a protocol literal.
const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];
/// The bulk state request the session uses to confirm a write.
const STATE_COMMAND: [u8; 2] = [0x01, 0x01];

/// 67-byte A3028 body from the GitHub issue 141 example, serial masked.
const A3028_ISSUE_141_MASKED_BODY: [u8; 67] = [
    0x05, 0x00, 0x0e, 0x00, 0x78, 0x96, 0x96, 0x8c, 0xa0, 0xaa, 0x96, 0xa0, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x30, 0x34, 0x2e, 0x33, 0x33, 0x33, 0x30, 0x32, 0x38,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x00, 0x00, 0x01, 0x01,
    0x01, 0x01, 0x01,
];

/// Reconstructed 67-byte A3029 body: its own 60-byte reference plus the
/// documented seven-byte `ExtraFields` block from the issue 141 example.
const A3029_RECONSTRUCTED_BODY: [u8; 67] = [
    0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33, 0x30, 0x32, 0x39,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x00, 0x00, 0x01, 0x01,
    0x01, 0x01, 0x01,
];

/// 70-byte A3028 flathub issue 34 body, serial masked. Its ten-byte tail is not
/// the seven-byte `ExtraFields` block.
const A3028_FLATHUB_34_MASKED_BODY: [u8; 70] = [
    0x05, 0x00, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x01, 0x01, 0x01, 0x00, 0x00, 0x30, 0x35, 0x2e, 0x31, 0x39, 0x33, 0x30, 0x32, 0x38,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x00, 0x01, 0x01, 0x01,
    0x00, 0x01, 0x01, 0x03, 0x04, 0x03,
];

/// 60-byte A3028 reference body without the extra fields.
const A3028_60_BYTE_BODY: [u8; 60] = [
    0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33, 0x30, 0x32, 0x38,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
];

/// 60-byte A3029 reference body without the extra fields.
const A3029_60_BYTE_BODY: [u8; 60] = [
    0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33, 0x30, 0x32, 0x39,
    0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
];

/// The exact outbound frames derived independently from the legacy framing and
/// the `SetAutoPowerOff` body `[enabled, duration index]`.
const WRITE_120M_FRAME: [u8; 12] = [
    0x08, 0xee, 0x00, 0x00, 0x00, 0x01, 0x86, 0x0c, 0x00, 0x01, 0x03, 0x8d,
];
const WRITE_DISABLED_AT_3_FRAME: [u8; 12] = [
    0x08, 0xee, 0x00, 0x00, 0x00, 0x01, 0x86, 0x0c, 0x00, 0x00, 0x03, 0x8c,
];
const WRITE_60M_FRAME: [u8; 12] = [
    0x08, 0xee, 0x00, 0x00, 0x00, 0x01, 0x86, 0x0c, 0x00, 0x01, 0x01, 0x8b,
];

/// A scripted A3028/A3029 family device with an explicit state body.
///
/// The provider serves the body for `01 01` and, when configured, acknowledges
/// and/or applies the `01 86` auto power off write. It is test-local so the
/// expected bytes remain independent of the mock's state generator.
struct ScriptedFamily {
    state: Arc<Mutex<Vec<u8>>>,
    served: Arc<Mutex<Vec<Vec<u8>>>>,
    apply_writes: bool,
    acknowledge_writes: bool,
}

impl ScriptedFamily {
    fn new(body: &[u8]) -> Self {
        Self {
            state: Arc::new(Mutex::new(body.to_vec())),
            served: Arc::new(Mutex::new(Vec::new())),
            apply_writes: true,
            acknowledge_writes: true,
        }
    }

    fn without_applying(mut self) -> Self {
        self.apply_writes = false;
        self
    }

    fn served_handle(&self) -> Arc<Mutex<Vec<Vec<u8>>>> {
        Arc::clone(&self.served)
    }
}

#[async_trait]
impl TransportProvider for ScriptedFamily {
    async fn connect(
        &self,
        _target: &openscl4_transport::ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(Box::new(ScriptedFamilyLink {
            decoder: FrameDecoder::default(),
            state: Arc::clone(&self.state),
            served: Arc::clone(&self.served),
            apply_writes: self.apply_writes,
            acknowledge_writes: self.acknowledge_writes,
        }))
    }
}

struct ScriptedFamilyLink {
    decoder: FrameDecoder,
    state: Arc<Mutex<Vec<u8>>>,
    served: Arc<Mutex<Vec<Vec<u8>>>>,
    apply_writes: bool,
    acknowledge_writes: bool,
}

impl TransportLink for ScriptedFamilyLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (
            Box::new(ScriptedFamilyTx {
                decoder: self.decoder,
                state: self.state,
                served: self.served,
                apply_writes: self.apply_writes,
                acknowledge_writes: self.acknowledge_writes,
                replies: tx,
            }),
            Box::new(ScriptedFamilyRx(rx)),
        )
    }
}

struct ScriptedFamilyTx {
    decoder: FrameDecoder,
    state: Arc<Mutex<Vec<u8>>>,
    served: Arc<Mutex<Vec<Vec<u8>>>>,
    apply_writes: bool,
    acknowledge_writes: bool,
    replies: tokio::sync::mpsc::UnboundedSender<Bytes>,
}

#[async_trait]
impl LinkTx for ScriptedFamilyTx {
    async fn send(&mut self, request: Bytes) -> Result<(), TransportError> {
        self.decoder.push(&request);
        while let Ok(Some(frame)) = self.decoder.next_frame() {
            let reply_body = match frame.command {
                STATE_COMMAND if frame.body.is_empty() => {
                    let body = self.state.lock().expect("scripted state lock").clone();
                    self.served
                        .lock()
                        .expect("served state lock")
                        .push(body.clone());
                    Some(body)
                }
                AUTO_POWER_OFF_COMMAND => {
                    if self.apply_writes && frame.body.len() == 2 {
                        let mut state = self.state.lock().expect("scripted state lock");
                        if state.len() >= 67 {
                            state[63..65].copy_from_slice(&frame.body);
                        }
                    }
                    self.acknowledge_writes.then(Vec::new)
                }
                _ => None,
            };
            if let Some(body) = reply_body {
                let reply = encode_frame(Direction::Inbound, frame.command, &body)
                    .map_err(|_| TransportError::Closed)?;
                self.replies
                    .send(reply)
                    .map_err(|_| TransportError::Closed)?;
            }
        }
        Ok(())
    }

    async fn close(&mut self) {}
}

struct ScriptedFamilyRx(tokio::sync::mpsc::UnboundedReceiver<Bytes>);

#[async_trait]
impl LinkRx for ScriptedFamilyRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        self.0.recv().await.ok_or(TransportError::Closed)
    }
}

/// Wraps a provider and makes the link fail after the chosen write frame was
/// sent, so the write confirmation is lost after the frame reached the wire.
struct CutLinkAfterWrite<P> {
    inner: P,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
    error: TransportError,
}

#[async_trait]
impl<P: TransportProvider> TransportProvider for CutLinkAfterWrite<P> {
    async fn connect(
        &self,
        target: &openscl4_transport::ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = self.inner.connect(target).await?;
        Ok(Box::new(CutLink {
            inner: link,
            command: self.command,
            cut: Arc::clone(&self.cut),
            error: self.error,
        }))
    }
}

struct CutLink {
    inner: Box<dyn TransportLink>,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
    error: TransportError,
}

impl TransportLink for CutLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(CutTx {
                inner: tx,
                command: self.command,
                cut: Arc::clone(&self.cut),
                error: self.error,
            }),
            Box::new(CutRx {
                inner: rx,
                cut: self.cut,
                error: self.error,
            }),
        )
    }
}

struct CutTx {
    inner: Box<dyn LinkTx>,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
    error: TransportError,
}

#[async_trait]
impl LinkTx for CutTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        if self.cut.load(Ordering::SeqCst) {
            return Err(self.error);
        }
        let is_cut_write = data.get(5..7) == Some(self.command.as_slice());
        let result = self.inner.send(data).await;
        if is_cut_write {
            self.cut.store(true, Ordering::SeqCst);
        }
        result
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

struct CutRx {
    inner: Box<dyn LinkRx>,
    cut: Arc<AtomicBool>,
    error: TransportError,
}

#[async_trait]
impl LinkRx for CutRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        if self.cut.load(Ordering::SeqCst) {
            return Err(self.error);
        }
        self.inner.recv().await
    }
}

fn legacy_demo_reference_ids(code: &str) -> std::collections::BTreeSet<String> {
    let fixture: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../docs/model-parity-android-legacy-demo.json"
        ))
        .expect("the committed legacy demo snapshot is readable"),
    )
    .expect("the legacy demo snapshot is valid JSON");
    fixture["models"][code]["settings"]
        .as_array()
        .unwrap_or_else(|| panic!("{code} has reference settings"))
        .iter()
        .map(|setting| setting["id"].as_str().expect("a reference id").to_owned())
        .collect()
}

fn assert_variant(snapshot: &ModularSnapshot, code: &str, variant: &str, expected_absent: &[&str]) {
    let actual: std::collections::BTreeSet<String> = snapshot
        .catalog
        .iter()
        .map(|entry| entry.setting_id.0.to_string())
        .collect();
    let expectation = SnapshotVariant::new(code, variant, expected_absent.iter().copied());
    assert_catalog_absence(&expectation, &legacy_demo_reference_ids(code), &actual);
}

fn auto_power_off_value(snapshot: &ModularSnapshot) -> Option<String> {
    match &catalog_entry(snapshot, "autoPowerOff")?.setting.0 {
        Setting::Select { value, .. } => Some(value.to_string()),
        other => panic!("autoPowerOff is a select: {other:?}"),
    }
}

fn auto_power_off_options(snapshot: &ModularSnapshot) -> Vec<String> {
    match &catalog_entry(snapshot, "autoPowerOff")
        .expect("autoPowerOff is published")
        .setting
        .0
    {
        Setting::Select { setting, .. } => setting
            .options
            .iter()
            .map(|option| option.to_string())
            .collect(),
        other => panic!("autoPowerOff is a select: {other:?}"),
    }
}

fn other_entries(snapshot: &ModularSnapshot) -> BTreeMap<String, String> {
    snapshot
        .catalog
        .iter()
        .filter(|entry| entry.setting_id.0.to_string() != "autoPowerOff")
        .map(|entry| (entry.setting_id.0.to_string(), format!("{entry:?}")))
        .collect()
}

fn state_reads(frames: &SentFrames) -> usize {
    frames.with_command(STATE_COMMAND).len()
}

fn served_len(served: &Arc<Mutex<Vec<Vec<u8>>>>) -> usize {
    served.lock().expect("served state lock").len()
}

fn last_served(served: &Arc<Mutex<Vec<Vec<u8>>>>) -> Vec<u8> {
    served
        .lock()
        .expect("served state lock")
        .last()
        .expect("the scripted device served a state")
        .clone()
}

fn expect_applied(result: ModularWriteResult) -> ModularSnapshot {
    match result {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("the auto power off write must be confirmed by fresh state: {other:?}"),
    }
}

fn next_ready(
    service: &super::service::ModularSessionService,
    previous_revision: u64,
) -> super::types::ModularSessionView {
    wait_for(service, |view| {
        view.revision > previous_revision
            && matches!(view.connection, ModularConnection::Ready { .. })
    })
}

/// Shared round trip for one model's 67-byte state: choose 120m, disable
/// (keeping the chosen duration index) and restore 60m. Every write is checked
/// against an independent frame literal, a fresh `01 01` read, the exact
/// neighbouring bytes and the unchanged neighbouring catalog rows.
fn assert_round_trip(
    open: OpenCase,
    served: Arc<Mutex<Vec<Vec<u8>>>>,
    code: &str,
    initial_body: &[u8],
) {
    let service = &open.service;
    let frames = &open.frames;
    let ready = &open.ready;
    let snapshot = snapshot_of(ready);
    assert_eq!(snapshot.model, code);
    assert_variant(
        snapshot,
        code,
        "67-byte-documented-extra-fields",
        &["serialNumber"],
    );
    let entry = catalog_entry(snapshot, "autoPowerOff").expect("autoPowerOff is published");
    assert_eq!(entry.kind, ModularSettingKind::Control);
    assert_eq!(entry.availability, ClientSettingAvailability::Available);
    assert_eq!(auto_power_off_value(snapshot).as_deref(), Some("60m"));
    assert_eq!(
        auto_power_off_options(snapshot),
        vec!["disabled", "30m", "60m", "90m", "120m"]
    );
    assert_eq!(
        last_served(&served),
        initial_body,
        "{code}: the session confirmed the initial documented/reconstructed body"
    );
    let neighbours_before = other_entries(snapshot);

    // 60m -> 120m (duration index 3).
    let reads_before = state_reads(frames);
    let served_before = served_len(&served);
    let result = write_setting(service, ready, "autoPowerOff", &string_json("120m"));
    let snapshot = expect_applied(result);
    assert_eq!(auto_power_off_value(&snapshot).as_deref(), Some("120m"));
    assert_eq!(
        frames.bodies(AUTO_POWER_OFF_COMMAND),
        vec![vec![1, 3]],
        "{code}: enabling 120m sends the two-byte enabled/index body"
    );
    assert_eq!(
        frames.with_command(AUTO_POWER_OFF_COMMAND)[0].as_slice(),
        &WRITE_120M_FRAME,
        "{code}: the complete outbound 01 86 frame matches the independent legacy framing"
    );
    assert!(
        state_reads(frames) > reads_before,
        "{code}: the write is confirmed by a fresh 01 01 state read"
    );
    assert!(served_len(&served) > served_before);
    let after_enable = last_served(&served);
    assert_eq!(&after_enable[63..65], &[1, 3]);
    assert_eq!(&after_enable[..63], &initial_body[..63]);
    assert_eq!(&after_enable[65..], &initial_body[65..]);
    assert_eq!(other_entries(&snapshot), neighbours_before);
    let view = next_ready(service, ready.revision);

    // 120m -> disabled, keeping the chosen duration index 3.
    let reads_before = state_reads(frames);
    let served_before = served_len(&served);
    let result = write_setting(service, &view, "autoPowerOff", &string_json("disabled"));
    let snapshot = expect_applied(result);
    assert_eq!(auto_power_off_value(&snapshot).as_deref(), Some("disabled"));
    assert_eq!(
        frames.bodies(AUTO_POWER_OFF_COMMAND),
        vec![vec![1, 3], vec![0, 3]],
        "{code}: disabling keeps the previous duration index"
    );
    assert_eq!(
        frames.with_command(AUTO_POWER_OFF_COMMAND)[1].as_slice(),
        &WRITE_DISABLED_AT_3_FRAME
    );
    assert!(state_reads(frames) > reads_before);
    assert!(served_len(&served) > served_before);
    let after_disable = last_served(&served);
    assert_eq!(&after_disable[63..65], &[0, 3]);
    assert_eq!(&after_disable[..63], &initial_body[..63]);
    assert_eq!(&after_disable[65..], &initial_body[65..]);
    assert_eq!(other_entries(&snapshot), neighbours_before);
    let view = next_ready(service, view.revision);

    // disabled -> 60m restores the exact initial body.
    let reads_before = state_reads(frames);
    let served_before = served_len(&served);
    let result = write_setting(service, &view, "autoPowerOff", &string_json("60m"));
    let snapshot = expect_applied(result);
    assert_eq!(auto_power_off_value(&snapshot).as_deref(), Some("60m"));
    assert_eq!(
        frames.bodies(AUTO_POWER_OFF_COMMAND),
        vec![vec![1, 3], vec![0, 3], vec![1, 1]]
    );
    assert_eq!(
        frames.with_command(AUTO_POWER_OFF_COMMAND)[2].as_slice(),
        &WRITE_60M_FRAME
    );
    assert!(state_reads(frames) > reads_before);
    assert!(served_len(&served) > served_before);
    assert_eq!(
        last_served(&served),
        initial_body,
        "{code}: restoring 60m returns every byte to the initial state"
    );
    assert_eq!(other_entries(&snapshot), neighbours_before);
    let _ = next_ready(service, view.revision);
    assert_eq!(frames.with_command(AUTO_POWER_OFF_COMMAND).len(), 3);
    let _ = service.close_session();
}

#[test]
fn a3028_example_and_a3029_reconstruction_identify_their_own_model_codes() {
    assert_eq!(
        registry::identify_state(&A3028_ISSUE_141_MASKED_BODY),
        Ok(ModelDriver::A3028),
        "the masked issue 141 example keeps its A3028 serial prefix"
    );
    assert_eq!(
        registry::identify_state(&A3029_RECONSTRUCTED_BODY),
        Ok(ModelDriver::A3029),
        "the reconstruction carries the A3029 reference serial, not the A3028 example"
    );
    assert_eq!(
        ModelDriver::A3029.decode_state(&A3028_ISSUE_141_MASKED_BODY),
        Err(ModelError::UnknownModel),
        "the A3028 example is never accepted as an A3029 capture"
    );
    assert_eq!(
        ModelDriver::A3028.decode_state(&A3029_RECONSTRUCTED_BODY),
        Err(ModelError::UnknownModel)
    );
}

#[test]
fn a3028_documented_issue_141_example_confirms_auto_power_off_and_preserves_neighbours() {
    let provider = ScriptedFamily::new(&A3028_ISSUE_141_MASKED_BODY);
    let served = provider.served_handle();
    let open = open_case_with(provider, parity_target("A3028"));
    assert_round_trip(open, served, "A3028", &A3028_ISSUE_141_MASKED_BODY);
}

#[test]
fn a3029_reconstructed_extra_fields_confirm_auto_power_off_and_preserve_neighbours() {
    let provider = ScriptedFamily::new(&A3029_RECONSTRUCTED_BODY);
    let served = provider.served_handle();
    let open = open_case_with(provider, parity_target("A3029"));
    assert_round_trip(open, served, "A3029", &A3029_RECONSTRUCTED_BODY);
}

#[test]
fn a3028_and_a3029_60_byte_states_omit_auto_power_off_and_refuse_before_a_frame() {
    for (code, body) in [
        ("A3028", &A3028_60_BYTE_BODY[..]),
        ("A3029", &A3029_60_BYTE_BODY[..]),
    ] {
        let provider = ScriptedFamily::new(body);
        let served = provider.served_handle();
        let open = open_case_with(provider, parity_target(code));
        assert_eq!(
            last_served(&served),
            body,
            "{code}: the session confirmed the 60-byte reference body"
        );
        let snapshot = snapshot_of(&open.ready);
        assert_variant(
            snapshot,
            code,
            "60-byte-without-extra-fields",
            &["serialNumber", "autoPowerOff"],
        );
        assert!(
            catalog_entry(snapshot, "autoPowerOff").is_none(),
            "{code}: the 60-byte state does not present autoPowerOff as disabled"
        );
        assert_eq!(
            snapshot.catalog.len(),
            11,
            "{code}: 13 legacy ids minus serial and autoPowerOff"
        );
        let result = write_setting(
            &open.service,
            &open.ready,
            "autoPowerOff",
            &string_json("disabled"),
        );
        assert_eq!(
            result,
            ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting
            },
            "{code}: a write without the extra fields is refused before a frame"
        );
        assert!(
            open.frames.with_command(AUTO_POWER_OFF_COMMAND).is_empty(),
            "{code}: no 01 86 frame is sent when autoPowerOff is unavailable"
        );
        let _ = open.service.close_session();
    }
}

#[test]
fn a3028_70_byte_flathub_tail_is_not_guessed_as_auto_power_off() {
    let provider = ScriptedFamily::new(&A3028_FLATHUB_34_MASKED_BODY);
    let served = provider.served_handle();
    let open = open_case_with(provider, parity_target("A3028"));
    let snapshot = snapshot_of(&open.ready);
    assert_eq!(snapshot.model, "A3028");
    assert_eq!(
        last_served(&served),
        A3028_FLATHUB_34_MASKED_BODY,
        "the session accepted the documented 70-byte base state"
    );
    assert_variant(
        snapshot,
        "A3028",
        "70-byte-flathub-issue-34-ten-byte-tail",
        &["serialNumber", "autoPowerOff"],
    );
    assert!(catalog_entry(snapshot, "autoPowerOff").is_none());
    let result = write_setting(
        &open.service,
        &open.ready,
        "autoPowerOff",
        &string_json("disabled"),
    );
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting
        }
    );
    assert!(open.frames.with_command(AUTO_POWER_OFF_COMMAND).is_empty());
    let _ = open.service.close_session();
}

#[test]
fn a3028_and_a3029_invalid_auto_power_off_fields_are_unavailable_and_refuse_before_a_frame() {
    for (code, base) in [
        ("A3028", A3028_ISSUE_141_MASKED_BODY.to_vec()),
        ("A3029", A3029_RECONSTRUCTED_BODY.to_vec()),
    ] {
        for (offset, value, variant) in [
            (63usize, 0x02u8, "67-byte-invalid-auto-power-flag-02"),
            (63, 0xff, "67-byte-invalid-auto-power-flag-ff"),
            (64, 0x04, "67-byte-invalid-duration-index-04"),
            (64, 0xff, "67-byte-invalid-duration-index-ff"),
        ] {
            let mut body = base.clone();
            body[offset] = value;
            let open = open_case_with(ScriptedFamily::new(&body), parity_target(code));
            let snapshot = snapshot_of(&open.ready);
            assert_variant(snapshot, code, variant, &["serialNumber", "autoPowerOff"]);
            assert!(
                catalog_entry(snapshot, "autoPowerOff").is_none(),
                "{code}/{variant}: an unrecognized field is not a confirmed value or disabled"
            );
            let result = write_setting(
                &open.service,
                &open.ready,
                "autoPowerOff",
                &string_json("disabled"),
            );
            assert_eq!(
                result,
                ModularWriteResult::Rejected {
                    reason: ModularRejection::UnsupportedSetting
                }
            );
            assert!(
                open.frames.with_command(AUTO_POWER_OFF_COMMAND).is_empty(),
                "{code}/{variant}: no write frame before a confirmed value"
            );
            let _ = open.service.close_session();
        }
    }
}

#[test]
fn a3028_and_a3029_old_read_back_is_unconfirmed_and_keeps_the_confirmed_value() {
    for (code, base) in [
        ("A3028", A3028_ISSUE_141_MASKED_BODY.to_vec()),
        ("A3029", A3029_RECONSTRUCTED_BODY.to_vec()),
    ] {
        let provider = ScriptedFamily::new(&base).without_applying();
        let served = provider.served_handle();
        let open = open_case_with(provider, parity_target(code));
        let ready = &open.ready;
        let snapshot = snapshot_of(ready);
        assert_eq!(auto_power_off_value(snapshot).as_deref(), Some("60m"));
        let neighbours_before = other_entries(snapshot);

        let reads_before = state_reads(&open.frames);
        let result = write_setting(&open.service, ready, "autoPowerOff", &string_json("120m"));
        assert_eq!(
            result,
            ModularWriteResult::Failed {
                failure: ModularCommandFailure::Unconfirmed
            },
            "{code}: an acknowledged write whose fresh state keeps the old value is Unconfirmed"
        );
        assert_eq!(
            open.frames.bodies(AUTO_POWER_OFF_COMMAND),
            vec![vec![1, 3]],
            "{code}: the write frame was sent once before the mismatch was observed"
        );
        assert!(
            state_reads(&open.frames) > reads_before,
            "{code}: the stale answer came from a fresh 01 01 read"
        );
        assert_eq!(
            last_served(&served),
            base,
            "{code}: the read-back reported the old auto power off value"
        );
        let after = next_ready(&open.service, ready.revision);
        let snapshot = snapshot_of(&after);
        assert_eq!(
            auto_power_off_value(snapshot).as_deref(),
            Some("60m"),
            "{code}: the confirmed value stays the device's reported old value"
        );
        assert_eq!(other_entries(snapshot), neighbours_before);
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(
            open.frames.with_command(AUTO_POWER_OFF_COMMAND).len(),
            1,
            "{code}: the failed write is not retried automatically"
        );
        let _ = open.service.close_session();
    }
}

#[test]
fn a3028_and_a3029_lost_confirmation_after_auto_power_off_is_typed_without_retry() {
    for (code, provider) in [
        (
            "A3028",
            BoxedProvider(Box::new(VirtualA3028::with_auto_power_off())),
        ),
        (
            "A3029",
            BoxedProvider(Box::new(VirtualA3029::with_auto_power_off())),
        ),
    ] {
        let cut = Arc::new(AtomicBool::new(false));
        let provider = CutLinkAfterWrite {
            inner: provider,
            command: AUTO_POWER_OFF_COMMAND,
            cut: Arc::clone(&cut),
            error: TransportError::Closed,
        };
        let frames = SentFrames::default();
        let open = open_recording(provider, parity_target(code), frames);
        let ready = &open.ready;
        assert_eq!(
            auto_power_off_value(snapshot_of(ready)).as_deref(),
            Some("60m")
        );
        let result = write_setting(&open.service, ready, "autoPowerOff", &string_json("120m"));
        assert!(
            matches!(
                result,
                ModularWriteResult::Failed {
                    failure: ModularCommandFailure::Disconnected
                } | ModularWriteResult::Failed {
                    failure: ModularCommandFailure::ConfirmationInterrupted { .. }
                }
            ),
            "{code}: a write whose confirmation is lost is a typed failure: {result:?}"
        );
        assert_eq!(
            open.frames.bodies(AUTO_POWER_OFF_COMMAND),
            vec![vec![1, 3]],
            "{code}: the write reached the wire once before the confirmation was lost"
        );
        std::thread::sleep(Duration::from_millis(120));
        assert_eq!(
            open.frames.with_command(AUTO_POWER_OFF_COMMAND).len(),
            1,
            "{code}: a lost confirmation is not retried automatically"
        );
        let failed = wait_for(&open.service, |view| {
            matches!(view.connection, ModularConnection::Failed { .. })
        });
        let ModularConnection::Failed {
            last_confirmed: Some(snapshot),
            ..
        } = failed.connection
        else {
            panic!("{code}: the last confirmed snapshot stays after the lost confirmation");
        };
        assert_eq!(
            auto_power_off_value(&snapshot).as_deref(),
            Some("60m"),
            "{code}: the last confirmed value is the pre-write value, not the requested 120m"
        );
        let _ = open.service.close_session();
    }
}
