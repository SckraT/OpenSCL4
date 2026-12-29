//! A3955 Immersive Experience ACK-only acceptance tests (#470).
//!
//! The P40i state update does not report the current immersive experience. The
//! owner decision of 17 December 2026 admits the existing `12 81` write only as
//! an acknowledgement-confirmed action: the three choices are offered without a
//! selected value, an ACK is `Accepted`, a lost acknowledgement is unconfirmed,
//! and the device's actual mode remains unknown on every surface.

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{DeviceState, ModelDriver};
use openscl4_protocol::FrameDecoder;
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{VirtualA3947, VirtualA3955};
use openscq30_lib::client::catalog::{self, Readout};
use openscq30_lib::settings::{CategoryId, Setting, SettingId};

use super::{
    catalog::ModularSettingKind,
    parity_contract::{
        OpenCase, RewriteFn, RewriteProvider, catalog_entry, open_case_with, parity_target,
        snapshot_of, string_json, write_setting,
    },
    rfcomm::{
        AndroidRfcommConnector, AndroidRfcommError, AndroidRfcommLink, ModularRfcommService,
        ModularRfcommTarget,
    },
    types::{
        ModularCommandFailure, ModularConnection, ModularIoStage, ModularRejection,
        ModularSessionFailure, ModularTransportFailure, ModularWriteResult,
    },
};
use crate::client::ClientSettingAvailability;

/// The legacy A3955 command and its three independently derived one-byte bodies.
const IMMERSIVE_EXPERIENCE_COMMAND: [u8; 2] = [0x12, 0x81];
const IMMERSIVE_EXPERIENCE_CHOICES: [(&str, u8); 3] = [
    ("Disabled", 0x00),
    ("GamingMode", 0x01),
    ("MovieMode", 0x02),
];
const A3955_STATE_FIXTURE: &[u8] = include_bytes!("../../../core/data/a3955-pilot-state.bin");
const A3947_STATE_FIXTURE: &[u8] = include_bytes!("../../../core/data/a3947-pilot-state.bin");

fn decoded_state(model: ModelDriver, frame_bytes: &[u8]) -> DeviceState {
    let mut decoder = FrameDecoder::default();
    decoder.push(frame_bytes);
    let frame = decoder
        .next_frame()
        .expect("the masked fixture frame decodes")
        .expect("a complete fixture frame");
    model
        .decode_state(&frame.body)
        .expect("the fixture is a measured state for its model")
}

fn a3955_state() -> DeviceState {
    decoded_state(ModelDriver::A3955, A3955_STATE_FIXTURE)
}

fn a3947_state() -> DeviceState {
    decoded_state(ModelDriver::A3947, A3947_STATE_FIXTURE)
}

fn open_a3955() -> OpenCase {
    open_case_with(VirtualA3955, parity_target("A3955"))
}

fn open_a3947() -> OpenCase {
    open_case_with(VirtualA3947, parity_target("A3947"))
}

#[test]
fn android_action_rows_offer_a3955_immersive_without_a_selected_value() {
    let state = a3955_state();
    let rows = catalog::action_rows(&state);
    assert_eq!(
        rows.len(),
        1,
        "A3955 exposes exactly its one ACK-only action"
    );
    let (category, setting_id, setting) = &rows[0];
    assert_eq!(*category, CategoryId::Miscellaneous);
    assert_eq!(*setting_id, SettingId::ImmersiveExperience);
    let Setting::ActionSelect { setting: choices } = setting else {
        panic!("the ACK-only action is a write-only choice contract: {setting:?}");
    };
    assert_eq!(
        choices
            .options
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>(),
        vec!["Disabled", "GamingMode", "MovieMode"],
        "the offered choices are the legacy enum vocabulary"
    );
    assert_eq!(
        choices.localized_options,
        vec!["Disabled", "Gaming mode", "Movie mode"],
        "the shared catalog publishes the English display labels"
    );
    let serialized = serde_json::to_value(setting).expect("the setting serializes");
    assert_eq!(
        serialized["type"], "actionSelect",
        "the shared typed contract has its own JSON discriminant"
    );
    assert!(
        serialized.get("value").is_none(),
        "no option is presented as the current value: {serialized}"
    );
}

#[test]
fn shared_catalog_and_desktop_cli_do_not_receive_the_android_action_row() {
    for (model, fixture) in [
        (ModelDriver::A3955, A3955_STATE_FIXTURE),
        (ModelDriver::A3947, A3947_STATE_FIXTURE),
    ] {
        let state = if model == ModelDriver::A3955 {
            a3955_state()
        } else {
            decoded_state(model, fixture)
        };
        let readout = Readout::default();
        let shared_ids: Vec<SettingId> = catalog::categories(&state, &readout)
            .into_iter()
            .flat_map(|(_, ids)| ids)
            .collect();
        assert!(
            !shared_ids.contains(&SettingId::ImmersiveExperience),
            "{model:?}: the shared categories used by CLI/Desktop must not offer immersiveExperience"
        );
        assert!(
            catalog::setting(&state, &readout, SettingId::ImmersiveExperience).is_none(),
            "{model:?}: shared catalog lookup must not offer immersiveExperience"
        );
    }
    assert!(
        catalog::action_rows(&a3947_state()).is_empty(),
        "A3947 has no immersive-experience action"
    );

    // The real Android service opts into the separate action contract.
    let open = open_a3955();
    let snapshot = snapshot_of(&open.ready);
    assert_eq!(
        snapshot.model, "A3955",
        "the virtual A3955 is identified from its measured state"
    );
    let entry = catalog_entry(snapshot, "immersiveExperience")
        .expect("the Android catalog publishes the ACK-only action row");
    assert_eq!(entry.kind, ModularSettingKind::Action);
    assert_eq!(entry.category.0, CategoryId::Miscellaneous);
    assert_eq!(entry.availability, ClientSettingAvailability::Available);
    assert!(
        matches!(entry.setting.0, Setting::ActionSelect { .. }),
        "the row carries only the action choices: {:?}",
        entry.setting.0
    );
    let a3947 = open_a3947();
    assert!(
        catalog_entry(snapshot_of(&a3947.ready), "immersiveExperience").is_none(),
        "A3947 does not gain the A3955 action"
    );
}

#[test]
fn three_choices_send_independent_12_81_bodies_and_ack_as_accepted() {
    for (choice, wire) in IMMERSIVE_EXPERIENCE_CHOICES {
        let open = open_a3955();
        // Let the startup synchronization reads settle before counting.
        std::thread::sleep(Duration::from_millis(100));
        let baseline = snapshot_of(&open.ready).clone();
        let state_reads_before = open.frames.with_command([0x01, 0x01]).len();

        let result = write_setting(
            &open.service,
            &open.ready,
            "immersiveExperience",
            &string_json(choice),
        );
        let ModularWriteResult::Accepted { snapshot } = result else {
            panic!("{choice}: an acknowledged action is Accepted, got {result:?}");
        };
        assert_eq!(
            snapshot.catalog, baseline.catalog,
            "{choice}: the acknowledged action does not claim a changed device state"
        );
        assert_eq!(
            open.frames.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
            vec![vec![wire]],
            "{choice}: the outbound body is the independent one-byte wire value"
        );
        assert_eq!(
            open.frames.with_command(IMMERSIVE_EXPERIENCE_COMMAND).len(),
            1,
            "{choice}: one explicit choice sends one frame"
        );
        assert_eq!(
            open.frames.with_command([0x01, 0x01]).len(),
            state_reads_before + 1,
            "{choice}: one fresh pre-read admits the write; the ACK alone confirms it and no state read-back follows"
        );
        let entry = catalog_entry(&snapshot, "immersiveExperience")
            .expect("the action row stays in the outcome snapshot");
        assert!(
            matches!(entry.setting.0, Setting::ActionSelect { .. }),
            "{choice}: the outcome snapshot still has no current mode"
        );
        let _ = open.service.close_session();
    }
}

#[test]
fn invalid_action_values_are_rejected_before_any_frame() {
    let open = open_a3955();
    let frames_before = open.frames.count();
    for invalid in [
        string_json("Adaptive"),
        string_json("Gaming mode"),
        string_json(""),
        r#"{"type":"bool","value":true}"#.to_owned(),
        r#"{"type":"bool","value":false}"#.to_owned(),
        r#"{"type":"i32","value":1}"#.to_owned(),
        r#"{"type":"optionalString","value":null}"#.to_owned(),
        r#"{"type":"optionalString","value":"GamingMode"}"#.to_owned(),
    ] {
        let result = write_setting(&open.service, &open.ready, "immersiveExperience", &invalid);
        assert!(
            matches!(
                result,
                ModularWriteResult::Rejected {
                    reason: ModularRejection::InvalidValue
                }
            ),
            "{invalid}: an invalid action choice is a typed refusal before a frame, got {result:?}"
        );
    }
    assert!(
        open.frames
            .with_command(IMMERSIVE_EXPERIENCE_COMMAND)
            .is_empty(),
        "no refused value sends a write frame"
    );
    assert_eq!(
        frames_before,
        open.frames.count(),
        "a refused invalid action value sends no frame of any kind"
    );
    assert_eq!(
        snapshot_of(&open.ready)
            .catalog
            .iter()
            .filter(|entry| entry.setting_id.0 == SettingId::ImmersiveExperience)
            .count(),
        1,
        "a refused write keeps the confirmed action row"
    );
    let _ = open.service.close_session();
}

#[test]
fn an_unacknowledged_action_is_unconfirmed_and_never_retried_automatically() {
    let suppress_ack = Arc::new(AtomicBool::new(true));
    let suppress = Arc::clone(&suppress_ack);
    let rewrite: Arc<RewriteFn> = Arc::new(move |bytes| {
        if bytes.len() >= 10
            && bytes.get(5..7) == Some(IMMERSIVE_EXPERIENCE_COMMAND.as_slice())
            && suppress.swap(false, Ordering::SeqCst)
        {
            // Rewrite the acknowledgement into an unrelated valid inbound frame:
            // the session receives no matching ACK and keeps waiting until its
            // confirmation deadline expires.
            bytes[5..7].copy_from_slice(&[0x12, 0x82]);
            let length = usize::from(u16::from_le_bytes([bytes[7], bytes[8]]));
            let checksum = bytes[..length - 1]
                .iter()
                .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
            bytes[length - 1] = checksum;
        }
    });
    let open = open_case_with(
        RewriteProvider {
            inner: VirtualA3955,
            rewrite,
        },
        parity_target("A3955"),
    );
    let baseline = snapshot_of(&open.ready).clone();

    let result = write_setting(
        &open.service,
        &open.ready,
        "immersiveExperience",
        &string_json("MovieMode"),
    );
    let ModularWriteResult::Failed { failure } = result else {
        panic!("a lost ACK must not be Accepted, Applied or AlreadyInState: {result:?}");
    };
    assert_eq!(
        failure,
        ModularCommandFailure::ConfirmationInterrupted {
            failure: ModularSessionFailure::Timeout {
                stage: ModularIoStage::Receive,
            },
        },
        "a sent write whose own ACK is lost is ConfirmationInterrupted with the Receive timeout cause, never the queue-timeout Unconfirmed and never Accepted"
    );
    assert_eq!(
        open.frames.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x02]],
        "the write was sent exactly once and there was no read-back"
    );
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        open.frames.with_command(IMMERSIVE_EXPERIENCE_COMMAND).len(),
        1,
        "the unconfirmed action is never repeated automatically"
    );
    let after = open.service.current_view();
    assert!(
        matches!(
            after.connection,
            super::types::ModularConnection::Ready { .. }
        ),
        "a missed acknowledgement leaves the link usable: {:?}",
        after.connection
    );
    let unchanged = snapshot_of(&after);
    assert_eq!(
        unchanged.catalog, baseline.catalog,
        "the confirmed catalog does not gain a selected mode"
    );
    assert_eq!(
        catalog_entry(unchanged, "immersiveExperience")
            .expect("the action row survives the missed ACK")
            .setting
            .0,
        Setting::ActionSelect {
            setting: match &catalog_entry(&baseline, "immersiveExperience")
                .expect("baseline action row")
                .setting
                .0
            {
                Setting::ActionSelect { setting } => setting.clone(),
                other => panic!("baseline action row: {other:?}"),
            },
        },
        "the actual mode remains unknown after an unconfirmed action"
    );

    // The next explicit action shares the ambiguous `12 81` opcode: because the
    // first write may still have an acknowledgement in flight, it is refused
    // before transmitting its write frame. A new connection is needed first.
    let retried = write_setting(
        &open.service,
        &after,
        "immersiveExperience",
        &string_json("GamingMode"),
    );
    assert_eq!(
        retried,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::AcknowledgementAmbiguous,
        },
        "after the miss the next explicit 12 81 choice is refused before transmission: {retried:?}"
    );
    assert_eq!(
        open.frames.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x02]],
        "the refused repeat sends no second write frame"
    );
    let after_refusal = open.service.current_view();
    assert!(
        matches!(
            after_refusal.connection,
            super::types::ModularConnection::Ready { .. }
        ),
        "the attributed refusal leaves the link usable for other commands: {:?}",
        after_refusal.connection
    );
    assert_eq!(
        snapshot_of(&after_refusal).catalog,
        baseline.catalog,
        "the refused repeat keeps the confirmed state without a selected mode"
    );
    let _ = open.service.close_session();
}

/// Cuts the transport link as soon as the given command frame has been sent.
struct CutLinkAfterWrite {
    command: [u8; 2],
    cut: Arc<AtomicBool>,
}

#[async_trait]
impl TransportProvider for CutLinkAfterWrite {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = VirtualA3955.connect(target).await?;
        Ok(Box::new(CutLink {
            inner: link,
            command: self.command,
            cut: Arc::clone(&self.cut),
        }))
    }
}

struct CutLink {
    inner: Box<dyn TransportLink>,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
}

impl TransportLink for CutLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        let (cut_tx, cut_rx) = tokio::sync::watch::channel(false);
        (
            Box::new(CutTx {
                inner: tx,
                command: self.command,
                cut: Arc::clone(&self.cut),
                cut_tx,
            }),
            Box::new(CutRx { inner: rx, cut_rx }),
        )
    }
}

struct CutTx {
    inner: Box<dyn LinkTx>,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
    cut_tx: tokio::sync::watch::Sender<bool>,
}

#[async_trait]
impl LinkTx for CutTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        if self.cut.load(Ordering::SeqCst) {
            return Err(TransportError::Closed);
        }
        let is_cut_write = data.get(5..7) == Some(self.command.as_slice());
        let result = self.inner.send(data).await;
        if is_cut_write {
            self.cut.store(true, Ordering::SeqCst);
            let _ = self.cut_tx.send(true);
        }
        result
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

struct CutRx {
    inner: Box<dyn LinkRx>,
    cut_rx: tokio::sync::watch::Receiver<bool>,
}

#[async_trait]
impl LinkRx for CutRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        if *self.cut_rx.borrow() {
            return Err(TransportError::Closed);
        }
        tokio::select! {
            biased;
            _ = self.cut_rx.changed() => Err(TransportError::Closed),
            result = self.inner.recv() => {
                if *self.cut_rx.borrow() {
                    Err(TransportError::Closed)
                } else {
                    result
                }
            }
        }
    }
}

#[test]
fn a_link_loss_after_the_action_frame_is_typed_and_never_repeats_the_write() {
    let cut = Arc::new(AtomicBool::new(false));
    let open = open_case_with(
        CutLinkAfterWrite {
            command: IMMERSIVE_EXPERIENCE_COMMAND,
            cut: Arc::clone(&cut),
        },
        parity_target("A3955"),
    );
    let result = write_setting(
        &open.service,
        &open.ready,
        "immersiveExperience",
        &string_json("Disabled"),
    );
    let ModularWriteResult::Failed { failure } = result else {
        panic!("a link loss after sending is never Accepted/Applied/AlreadyInState: {result:?}");
    };
    assert_eq!(
        failure,
        ModularCommandFailure::ConfirmationInterrupted {
            failure: ModularSessionFailure::Transport {
                stage: ModularIoStage::Receive,
                failure: ModularTransportFailure::Closed,
            },
        },
        "a link closed after 12 81 was sent is ConfirmationInterrupted with the exact Closed cause; the old Disconnected-or-interrupted alternative ignored that the write had already reached the transport"
    );
    assert_eq!(
        open.frames.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x00]],
        "the action frame was sent once and there was no read-back"
    );
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        open.frames.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x00]],
        "the lost link does not trigger an automatic repeat"
    );
    let _ = open.service.close_session();
}

#[test]
fn explicit_acknowledged_actions_keep_the_existing_queue_order() {
    let open = open_a3955();
    let mut view = open.ready.clone();
    for (choice, wire) in [
        ("Disabled", 0x00u8),
        ("MovieMode", 0x02),
        ("GamingMode", 0x01),
    ] {
        let result = write_setting(
            &open.service,
            &view,
            "immersiveExperience",
            &string_json(choice),
        );
        assert!(
            matches!(result, ModularWriteResult::Accepted { .. }),
            "{choice}: explicit action {wire} is accepted, got {result:?}"
        );
        view = open.service.current_view();
        if !matches!(
            view.connection,
            super::types::ModularConnection::Ready { .. }
        ) {
            view = super::parity_contract::wait_for_ready(&open.service);
        }
    }
    assert_eq!(
        open.frames.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x00], vec![0x02], vec![0x01]],
        "every explicit action is sent once in submission order"
    );
    let _ = open.service.close_session();
}

/// A real-Android-RFCOMM-shaped connector over the virtual P40i.
///
/// The session writes go through the platform connector like Kotlin's socket
/// write does, and the virtual device's replies are queued through the real
/// [`AndroidRfcommLink`] chunk queue. When the device answers the `12 81` write,
/// the pump ends the stream instead of queueing the acknowledgement, exactly
/// as the Android read loop reports `EndOfStream` for a dropped RFCOMM socket.
struct EofOnImmersiveAckConnector {
    link: std::sync::Mutex<Option<Arc<AndroidRfcommLink>>>,
    tx: std::sync::Mutex<Option<Box<dyn LinkTx>>>,
    writes: std::sync::Mutex<Vec<Vec<u8>>>,
    push_ack_before_eof: bool,
}

impl EofOnImmersiveAckConnector {
    fn new() -> Self {
        Self::with_mode(false)
    }

    fn after_ack() -> Self {
        Self::with_mode(true)
    }

    fn with_mode(push_ack_before_eof: bool) -> Self {
        Self {
            link: std::sync::Mutex::new(None),
            tx: std::sync::Mutex::new(None),
            writes: std::sync::Mutex::new(Vec::new()),
            push_ack_before_eof,
        }
    }

    fn bodies(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
        self.writes
            .lock()
            .expect("the write recorder is never poisoned")
            .iter()
            .filter(|frame| frame.get(5..7) == Some(command.as_slice()))
            .map(|frame| frame[9..frame.len() - 1].to_vec())
            .collect()
    }
}

#[async_trait]
impl AndroidRfcommConnector for EofOnImmersiveAckConnector {
    async fn open(
        &self,
        target: ModularRfcommTarget,
        link: Arc<AndroidRfcommLink>,
    ) -> Result<ModularRfcommService, AndroidRfcommError> {
        let connect = ConnectTarget {
            mac: openscl4_transport::RedactedMac::from_octets(target.mac_address.0.into_array()),
            service: Some(target.service_uuid.0.into_bytes()),
        };
        let inner = VirtualA3955
            .connect(&connect)
            .await
            .map_err(|_| AndroidRfcommError::ServiceUnavailable)?;
        let (tx, mut rx) = inner.split();
        *self.tx.lock().expect("the tx slot is never poisoned") = Some(tx);
        *self.link.lock().expect("the link slot is never poisoned") = Some(Arc::clone(&link));
        let push_ack_before_eof = self.push_ack_before_eof;
        let handle = tokio::runtime::Handle::current();
        std::thread::spawn(move || {
            while let Ok(bytes) = handle.block_on(rx.recv()) {
                let is_immersive_ack = bytes.len() >= 10
                    && bytes[4] == 1
                    && bytes.get(5..7) == Some(IMMERSIVE_EXPERIENCE_COMMAND.as_slice());
                if is_immersive_ack {
                    if push_ack_before_eof && link.push_chunk(bytes.to_vec()).is_err() {
                        return;
                    }
                    // The socket read loop sees the remote end of the stream
                    // where the acknowledgement would have arrived (or right
                    // after queueing it, when the ACK must win the race).
                    link.read_ended(AndroidRfcommError::EndOfStream);
                    return;
                }
                if link.push_chunk(bytes.to_vec()).is_err() {
                    return;
                }
            }
            link.read_ended(AndroidRfcommError::EndOfStream);
        });
        Ok(ModularRfcommService {
            mac_address: target.mac_address,
            service_uuid: target.service_uuid,
        })
    }

    async fn write(&self, data: Vec<u8>) -> Result<(), AndroidRfcommError> {
        self.writes
            .lock()
            .expect("the write recorder is never poisoned")
            .push(data.clone());
        let mut tx = self
            .tx
            .lock()
            .expect("the tx slot is never poisoned")
            .take()
            .ok_or(AndroidRfcommError::Closed)?;
        let result = tx
            .send(Bytes::from(data))
            .await
            .map_err(|_| AndroidRfcommError::Io);
        *self.tx.lock().expect("the tx slot is never poisoned") = Some(tx);
        result
    }

    fn close_socket(&self) {
        let _ = self
            .tx
            .lock()
            .expect("the tx slot is never poisoned")
            .take();
    }
}

#[test]
fn eof_on_the_real_rfcomm_queue_after_the_action_frame_is_confirmation_interrupted() {
    let service = super::service::ModularSessionService::new();
    let connector = Arc::new(EofOnImmersiveAckConnector::new());
    let target = ModularRfcommTarget {
        mac_address: crate::serializable::MacAddr6(macaddr::MacAddr6::from([
            0x10, 0x20, 0x30, 0x40, 0x50, 0x55,
        ])),
        service_uuid: crate::serializable::Uuid(
            uuid::Uuid::parse_str("0cf12d31-fac3-4553-bd80-d6832e703954")
                .expect("a valid test service UUID"),
        ),
        ambiguous_model: false,
    };
    service
        .open_real(target, connector.clone())
        .expect("the real RFCOMM bridge opens over the virtual P40i");
    let ready = super::parity_contract::wait_for_ready(&service);
    let ModularConnection::Ready { snapshot: baseline } = ready.connection.clone() else {
        unreachable!("wait_for_ready only returns Ready");
    };

    let result = write_setting(
        &service,
        &ready,
        "immersiveExperience",
        &string_json("MovieMode"),
    );
    let ModularWriteResult::Failed { failure } = result else {
        panic!("EOF after the sent action is never Accepted/Applied/AlreadyInState: {result:?}");
    };
    assert_eq!(
        failure,
        ModularCommandFailure::ConfirmationInterrupted {
            failure: ModularSessionFailure::Transport {
                stage: ModularIoStage::Receive,
                failure: ModularTransportFailure::Disconnected,
            },
        },
        "EndOfStream on the real RFCOMM queue after 12 81 was written must preserve the Disconnected cause as a typed unconfirmed failure"
    );
    assert_eq!(
        connector.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x02]],
        "the action frame was sent exactly once and there was no read-back"
    );
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        connector.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x02]],
        "the failed RFCOMM session never repeats the action automatically"
    );
    let failed = super::parity_contract::wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    let ModularConnection::Failed {
        failure: connection_failure,
        last_confirmed,
    } = failed.connection
    else {
        unreachable!("the predicate only accepts Failed");
    };
    assert_eq!(
        connection_failure,
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Receive,
            failure: ModularTransportFailure::Disconnected,
        },
        "the failed connection keeps the exact RFCOMM EOF cause"
    );
    assert_eq!(
        last_confirmed,
        Some(baseline),
        "the failed view retains the pre-write baseline as last_confirmed unchanged when EOF interrupts the ACK"
    );
    let _ = service.close_session();
}

#[test]
fn eof_after_the_rfcomm_acknowledged_action_stays_accepted_and_fails_only_the_connection() {
    let service = super::service::ModularSessionService::new();
    let connector = Arc::new(EofOnImmersiveAckConnector::after_ack());
    let target = ModularRfcommTarget {
        mac_address: crate::serializable::MacAddr6(macaddr::MacAddr6::from([
            0x10, 0x20, 0x30, 0x40, 0x50, 0x56,
        ])),
        service_uuid: crate::serializable::Uuid(
            uuid::Uuid::parse_str("0cf12d31-fac3-4553-bd80-d6832e703954")
                .expect("a valid test service UUID"),
        ),
        ambiguous_model: false,
    };
    service
        .open_real(target, connector.clone())
        .expect("the real RFCOMM bridge opens over the virtual P40i");
    let ready = super::parity_contract::wait_for_ready(&service);
    let ModularConnection::Ready { snapshot: baseline } = ready.connection.clone() else {
        unreachable!("wait_for_ready only returns Ready");
    };

    let result = write_setting(
        &service,
        &ready,
        "immersiveExperience",
        &string_json("Disabled"),
    );
    let ModularWriteResult::Accepted { snapshot } = result else {
        panic!(
            "the ACK was delivered before the RFCOMM EOF, so the action is Accepted: {result:?}"
        );
    };
    assert_eq!(
        snapshot.catalog, baseline.catalog,
        "the acknowledged action leaves the confirmed catalog unchanged and selects no mode"
    );
    assert_eq!(snapshot.model, baseline.model);
    assert_eq!(snapshot.mode, baseline.mode);
    assert_eq!(snapshot.equalizer, baseline.equalizer);
    let failed = super::parity_contract::wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    let ModularConnection::Failed {
        failure,
        last_confirmed,
        ..
    } = failed.connection
    else {
        unreachable!("the predicate only accepts Failed");
    };
    assert_eq!(
        failure,
        ModularSessionFailure::Transport {
            stage: ModularIoStage::Receive,
            failure: ModularTransportFailure::Disconnected,
        },
        "after the accepted action the connection independently reports the exact EOF cause"
    );
    let last_confirmed = last_confirmed.expect("the failed view keeps the last confirmed snapshot");
    assert_eq!(
        last_confirmed.catalog, baseline.catalog,
        "the confirmed snapshot remains the pre-action state: the ACK-only action selects no mode"
    );
    assert_eq!(last_confirmed.model, baseline.model);
    assert_eq!(last_confirmed.mode, baseline.mode);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        connector.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x00]],
        "the action was sent once and never repeated after the ACK or the link loss"
    );
    let _ = service.close_session();
}

#[test]
fn closing_the_android_session_while_awaiting_the_ack_is_confirmation_interrupted_closed() {
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| {
        if bytes.len() >= 10 && bytes.get(5..7) == Some(IMMERSIVE_EXPERIENCE_COMMAND.as_slice()) {
            // Replace the acknowledgement with an unrelated valid command so
            // the session keeps waiting for the 12 81 ACK until the close.
            bytes[5..7].copy_from_slice(&[0x12, 0x82]);
            let length = usize::from(u16::from_le_bytes([bytes[7], bytes[8]]));
            let checksum = bytes[..length - 1]
                .iter()
                .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
            bytes[length - 1] = checksum;
        }
    });
    let open = open_case_with(
        RewriteProvider {
            inner: VirtualA3955,
            rewrite,
        },
        parity_target("A3955"),
    );
    let service = Arc::clone(&open.service);
    let view = open.ready.clone();
    let writer = std::thread::spawn(move || {
        write_setting(
            &service,
            &view,
            "immersiveExperience",
            &string_json("MovieMode"),
        )
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while open
        .frames
        .with_command(IMMERSIVE_EXPERIENCE_COMMAND)
        .is_empty()
    {
        assert!(
            std::time::Instant::now() < deadline,
            "the 12 81 write should reach the transport before the close"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    open.service
        .close_session()
        .expect("closing while awaiting the ACK ends cleanly");
    let result = writer.join().expect("the writer thread joins");
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::ConfirmationInterrupted {
                failure: ModularSessionFailure::Closed,
            },
        },
        "closing the Android session while the sent 12 81 awaits its ACK keeps the exact Closed cause as ConfirmationInterrupted"
    );
    assert_eq!(
        open.frames.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x02]],
        "the explicitly submitted action was sent exactly once before the close"
    );
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        open.frames.bodies(IMMERSIVE_EXPERIENCE_COMMAND),
        vec![vec![0x02]],
        "closing the Android session never repeats the action automatically"
    );
}
