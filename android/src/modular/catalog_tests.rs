//! Bridge tests of the shared settings catalog and the typed setting write.
//!
//! Every test drives the exported `ModularSessionService` the same way Kotlin
//! does: it subscribes to confirmed revisions and submits a typed catalog
//! write bound to the snapshot's token and revision. The virtual transports are
//! wrapped in a recorder, so the outbound frames and the independently reported
//! state of the same write are asserted separately.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{SoundMode, SoundModeSetting};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{
    SharedVirtualSoundcoreDevice, VirtualA3004, VirtualA3062, VirtualA3116, VirtualA3876,
    VirtualA3909, VirtualA3949, VirtualA3951, VirtualD1301, VirtualSoundcoreDevice,
    VirtualUnknownIdentity,
};
use openscq30_lib::settings::Setting;

use super::{
    catalog::{ModularCatalogEntry, ModularSettingKind},
    service::{ModularSessionListener, ModularSessionService, virtual_a3954_target},
    types::{
        ModularCommandFailure, ModularConnection, ModularIoStage, ModularListenerError,
        ModularLiveEqualizerOutcome, ModularPeerAction, ModularPostSleepAudio, ModularRejection,
        ModularServiceError, ModularSessionFailure, ModularSessionView, ModularSleepAudio,
        ModularSnapshot, ModularStoredPresetApply, ModularTransportFailure, ModularWriteResult,
    },
};
use crate::{client::ClientSettingAvailability, serializable::AvailabilityReason};

const READY_TIMEOUT: Duration = Duration::from_secs(20);
// Wire command ids and bodies spelled as literal protocol facts. They are
// deliberately not taken from the production command constants: the expected
// frames must disagree with a wrong encoder, not follow it.
const SOUND_MODE_WRITE: [u8; 2] = [0x06, 0x81];
const LDAC_WRITE: [u8; 2] = [0x01, 0xFF];
const SIDE_TONE_WRITE: [u8; 2] = [0x01, 0x84];
const BUTTON_RESET_WRITE: [u8; 2] = [0x04, 0x82];
const AUTO_SWITCH_ONCE_ASLEEP_COMMAND: [u8; 2] = [0x15, 0x8F];
const SLEEP_CONTROL_COMMAND: [u8; 2] = [0x15, 0x85];
const SPATIAL_AUDIO_WRITE: [u8; 2] = [0x10, 0x81];
const EQUALIZER_WRITE: [u8; 2] = [0x03, 0x87];
const LDAC_STATE_READ: [u8; 2] = [0x01, 0x7F];
const PEERS_READ: [u8; 2] = [0x0B, 0x01];
const PEER_CONNECT_WRITE: [u8; 2] = [0x0B, 0x82];
const PEER_DISCONNECT_WRITE: [u8; 2] = [0x0B, 0x81];
const PEER_FORGET_WRITE: [u8; 2] = [0x0B, 0x83];

/// Frames sent through one recorded link, in transport order.
#[derive(Clone, Default)]
struct SentFrames(Arc<Mutex<Vec<Vec<u8>>>>);

impl SentFrames {
    fn push(&self, data: &[u8]) {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .push(data.to_vec());
    }

    fn frames(&self) -> Vec<Vec<u8>> {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .clone()
    }

    fn count(&self) -> usize {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .len()
    }

    /// Frames whose command part (after the five-byte frame prefix) is `command`.
    fn with_command(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
        self.frames()
            .into_iter()
            .filter(|frame| frame.get(5..7) == Some(command.as_slice()))
            .collect()
    }

    /// The body of each recorded frame with `command`, without header or checksum.
    fn bodies(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
        self.with_command(command)
            .into_iter()
            .map(|frame| frame_body(&frame).to_vec())
            .collect()
    }
}

/// A Soundcore frame carries a nine-byte header and the additive checksum byte.
fn frame_body(frame: &[u8]) -> &[u8] {
    assert!(
        frame.len() >= 10,
        "a complete checksummed frame: {frame:02x?}"
    );
    &frame[9..frame.len() - 1]
}

/// A provider that records every outbound frame before forwarding it to the
/// virtual device.
struct RecordingProvider<P> {
    inner: P,
    frames: SentFrames,
}

#[async_trait]
impl<P: TransportProvider> TransportProvider for RecordingProvider<P> {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = self.inner.connect(target).await?;
        Ok(Box::new(RecordingLink {
            inner: link,
            frames: self.frames.clone(),
        }))
    }
}

struct RecordingLink {
    inner: Box<dyn TransportLink>,
    frames: SentFrames,
}

impl TransportLink for RecordingLink {
    fn service_uuid(&self) -> Option<[u8; 16]> {
        self.inner.service_uuid()
    }

    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(RecordingTx {
                inner: tx,
                frames: self.frames,
            }),
            rx,
        )
    }
}

struct RecordingTx {
    inner: Box<dyn LinkTx>,
    frames: SentFrames,
}

#[async_trait]
impl LinkTx for RecordingTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        self.frames.push(&data);
        self.inner.send(data).await
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

/// A provider that closes the link as soon as the given write frame has left.
///
/// The virtual device still receives the frame, but no acknowledgement or
/// read-back can reach the session afterwards: the transport reports the
/// disconnect at the next read. This reproduces a write interrupted by the
/// loss of the link.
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
        target: &ConnectTarget,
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

type RewriteFn = dyn Fn(&mut [u8]) + Send + Sync;

/// A provider that rewrites every inbound frame before the session decodes it.
///
/// The tests use it to make the virtual device report a confirmed state it did
/// not produce through a service write: an externally changed sound-mode
/// strength or a one-earbud TWS status.
struct RewriteProvider<P> {
    inner: P,
    rewrite: Arc<RewriteFn>,
}

#[async_trait]
impl<P: TransportProvider> TransportProvider for RewriteProvider<P> {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = self.inner.connect(target).await?;
        Ok(Box::new(RewriteLink {
            inner: link,
            rewrite: Arc::clone(&self.rewrite),
        }))
    }
}

struct RewriteLink {
    inner: Box<dyn TransportLink>,
    rewrite: Arc<RewriteFn>,
}

impl TransportLink for RewriteLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            tx,
            Box::new(RewriteRx {
                inner: rx,
                rewrite: self.rewrite,
            }),
        )
    }
}

struct RewriteRx {
    inner: Box<dyn LinkRx>,
    rewrite: Arc<RewriteFn>,
}

#[async_trait]
impl LinkRx for RewriteRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        let data = self.inner.recv().await?;
        let mut bytes = data.to_vec();
        (self.rewrite)(&mut bytes);
        Ok(Bytes::from(bytes))
    }
}

/// Rewrites one body byte of any inbound frame and recomputes its checksum.
fn rewrite_frame_body_byte(bytes: &mut [u8], command: [u8; 2], body_offset: usize, value: u8) {
    if bytes.len() < 10 || bytes.get(5..7) != Some(command.as_slice()) {
        return;
    }
    let length = usize::from(u16::from_le_bytes([bytes[7], bytes[8]]));
    if length < 10 || length > bytes.len() || 9 + body_offset >= length - 1 {
        return;
    }
    bytes[9 + body_offset] = value;
    let checksum = bytes[..length - 1]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    bytes[length - 1] = checksum;
}

/// A provider that suppresses the reply to one command so its read times out.
///
/// Other replies and the link itself stay usable. A targeted report whose read
/// timed out has no confirmed value and therefore no catalog rows.
struct DropInboundCommand<P> {
    inner: P,
    command: [u8; 2],
}

#[async_trait]
impl<P: TransportProvider> TransportProvider for DropInboundCommand<P> {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = self.inner.connect(target).await?;
        Ok(Box::new(DropInboundCommandLink {
            inner: link,
            command: self.command,
        }))
    }
}

struct DropInboundCommandLink {
    inner: Box<dyn TransportLink>,
    command: [u8; 2],
}

impl TransportLink for DropInboundCommandLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            tx,
            Box::new(DropInboundCommandRx {
                inner: rx,
                command: self.command,
            }),
        )
    }
}

struct DropInboundCommandRx {
    inner: Box<dyn LinkRx>,
    command: [u8; 2],
}

#[async_trait]
impl LinkRx for DropInboundCommandRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        loop {
            let data = self.inner.recv().await?;
            if data.get(5..7) != Some(self.command.as_slice()) {
                return Ok(data);
            }
        }
    }
}

/// Rewrites one body byte of an inbound A3954 state frame and fixes its checksum.
///
/// The offsets are the literal measured state layout of the fixture
/// (`A3954_SOUND_MODE = 125` with the position at the next byte and
/// `A3954_TWS_CONNECTED = 1`), not derived from the adapter under test.
fn rewrite_a3954_state_frame(bytes: &mut [u8], body_offset: usize, value: u8) {
    if bytes.len() < 10 || bytes.get(5..7) != Some([0x01, 0x01].as_slice()) {
        return;
    }
    let length = usize::from(u16::from_le_bytes([bytes[7], bytes[8]]));
    if length < 10 || length > bytes.len() || 9 + body_offset >= length - 1 {
        return;
    }
    bytes[9 + body_offset] = value;
    let checksum = bytes[..length - 1]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    bytes[length - 1] = checksum;
}

/// A provider whose link never answers: the session stays before its first
/// confirmed state, so a catalog write must be refused as `NotReady`.
struct PendingProvider;

#[async_trait]
impl TransportProvider for PendingProvider {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        Ok(Box::new(PendingLink))
    }
}

struct PendingLink;

impl TransportLink for PendingLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        (Box::new(PendingTx), Box::new(PendingRx))
    }
}

struct PendingTx;

#[async_trait]
impl LinkTx for PendingTx {
    async fn send(&mut self, _data: Bytes) -> Result<(), TransportError> {
        Ok(())
    }

    async fn close(&mut self) {}
}

struct PendingRx;

#[async_trait]
impl LinkRx for PendingRx {
    async fn recv(&mut self) -> Result<Bytes, TransportError> {
        std::future::pending().await
    }
}

/// Reopens the same virtual A3954 state across sessions.
///
/// The shared responder keeps its device state while each connection gets a
/// fresh link, so a test can interrupt one write, close the session and sync
/// again without the virtual device resetting to its factory snapshot.
struct SharedDeviceProvider {
    radio: Arc<SharedVirtualSoundcoreDevice>,
}

#[async_trait]
impl TransportProvider for SharedDeviceProvider {
    async fn connect(
        &self,
        _target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let (link, _disconnect) = self.radio.connect_with_fault_injection();
        Ok(link)
    }
}

fn open_recorded(
    provider: impl TransportProvider + 'static,
    target: ConnectTarget,
) -> (Arc<ModularSessionService>, SentFrames) {
    let frames = SentFrames::default();
    let service = ModularSessionService::new();
    service
        .open_with(
            RecordingProvider {
                inner: provider,
                frames: frames.clone(),
            },
            target,
        )
        .expect("the virtual session opens");
    (service, frames)
}

fn open_a3954() -> (Arc<ModularSessionService>, SentFrames) {
    open_recorded(VirtualSoundcoreDevice, virtual_a3954_target())
}

fn open_a3062() -> (Arc<ModularSessionService>, SentFrames) {
    open_recorded(
        VirtualA3062,
        ConnectTarget {
            mac: RedactedMac::from_octets([0; 6]),
            service: None,
        },
    )
}

fn model_target() -> ConnectTarget {
    ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: None,
    }
}

fn wait_for(
    service: &ModularSessionService,
    predicate: impl Fn(&ModularSessionView) -> bool,
) -> ModularSessionView {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        let view = service.current_view();
        if predicate(&view) {
            return view;
        }
        assert!(
            Instant::now() < deadline,
            "the session did not publish the expected view before the timeout (revision {}, {:?})",
            view.revision,
            view.connection
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for_ready(service: &ModularSessionService) -> ModularSessionView {
    wait_for(service, |view| {
        matches!(view.connection, ModularConnection::Ready { .. })
    })
}

/// Waits for a matching view and then lets the mirror drain the remaining
/// revisions of the same write, so a later write binds to the latest revision.
fn wait_settled(
    service: &ModularSessionService,
    predicate: impl Fn(&ModularSessionView) -> bool,
) -> ModularSessionView {
    wait_for(service, &predicate);
    std::thread::sleep(Duration::from_millis(50));
    let view = service.current_view();
    assert!(
        predicate(&view),
        "the session left the expected confirmed state after settling (revision {})",
        view.revision
    );
    view
}

fn snapshot_of(view: &ModularSessionView) -> &ModularSnapshot {
    match &view.connection {
        ModularConnection::Ready { snapshot } => snapshot,
        other => panic!("expected a ready snapshot, got {other:?}"),
    }
}

fn catalog_entry<'a>(
    view: &'a ModularSessionView,
    setting_id: &str,
) -> Option<&'a ModularCatalogEntry> {
    snapshot_of(view)
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == setting_id)
}

fn bool_json(value: bool) -> String {
    format!("{{\"type\":\"bool\",\"value\":{value}}}")
}

fn string_json(value: &str) -> String {
    format!("{{\"type\":\"string\",\"value\":\"{value}\"}}")
}

fn i32_json(value: i32) -> String {
    format!("{{\"type\":\"i32\",\"value\":{value}}}")
}

fn string_vec_json(values: &[&str]) -> String {
    serde_json::json!({"type": "stringVec", "value": values}).to_string()
}

/// Submits a catalog write bound to the snapshot's token and revision.
fn write_setting(
    service: &ModularSessionService,
    view: &ModularSessionView,
    setting_id: &str,
    value_json: &str,
) -> ModularWriteResult {
    service
        .write_setting(
            view.session_token,
            view.revision,
            setting_id.to_owned(),
            value_json.to_owned(),
        )
        .expect("a write against a confirmed snapshot is a typed result")
}

fn write_peer(
    service: &ModularSessionService,
    view: &ModularSessionView,
    peer_id: u64,
    action: ModularPeerAction,
) -> ModularWriteResult {
    service
        .write_peer(view.session_token, view.revision, peer_id, action)
        .expect("a peer action against a confirmed snapshot is a typed result")
}

/// Asserts that a boundary value, result or error carries no remembered-source
/// name or Bluetooth address.
fn assert_no_peer_identifiers(rendered: &str) {
    let lower = rendered.to_lowercase();
    assert!(
        !lower.contains("synthetic")
            && !lower.contains("peer one")
            && !lower.contains("peer two")
            && !lower.contains("desktop")
            && !lower.contains("phone model"),
        "peer display labels must stay redacted from debug, errors and diagnostics: {rendered}"
    );
    assert!(
        !lower
            .split(|character: char| !character.is_ascii_hexdigit() && character != ':')
            .any(|token| {
                let parts: Vec<&str> = token.split(':').collect();
                parts.len() == 6 && parts.iter().all(|part| part.len() == 2)
            }),
        "a received peer address must not cross the boundary: {rendered}"
    );
}

fn expect_applied(result: ModularWriteResult) -> ModularSnapshot {
    match result {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("expected a read-back confirmation, got {other:?}"),
    }
}

#[test]
fn the_confirmed_snapshot_publishes_the_shared_catalog_on_its_revision() {
    let (service, _frames) = open_a3954();
    let view = wait_for_ready(&service);
    assert!(view.session_token > 0, "an open session carries a token");
    assert!(view.revision > 0, "the ready revision is published");
    let snapshot = snapshot_of(&view);
    assert!(
        !snapshot.catalog.is_empty(),
        "the confirmed state has a catalog"
    );

    let ldac = catalog_entry(&view, "ldac").expect("the A3954 reports LDAC");
    assert_eq!(ldac.kind, ModularSettingKind::Control);
    assert_eq!(ldac.category.0.to_string(), "miscellaneous");
    assert_eq!(ldac.setting_id.0.to_string(), "ldac");
    assert_eq!(ldac.availability, ClientSettingAvailability::Available);
    let Setting::Toggle {
        value: ldac_enabled,
    } = &ldac.setting.0
    else {
        panic!("LDAC is a toggle: {:?}", ldac.setting.0);
    };
    assert_eq!(
        *ldac_enabled,
        snapshot
            .ldac
            .expect("the session LDAC projection reports the flag")
            .enabled,
        "the catalog row and the session projection read the same confirmed state"
    );

    let mode = catalog_entry(&view, "ambientSoundMode").expect("the A3954 reports its mode");
    let Setting::Select { setting, value } = &mode.setting.0 else {
        panic!("the mode is a select: {:?}", mode.setting.0);
    };
    assert_eq!(
        setting
            .options
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>(),
        vec!["Normal", "NoiseCanceling", "Transparency"]
    );
    assert_eq!(value.as_ref(), "NoiseCanceling");
    assert_eq!(
        snapshot.mode,
        Some(super::types::ModularSoundMode::NoiseCanceling)
    );

    // `false` stays a boolean value, `None` stays an absent selection and a
    // missing catalog row is neither of them.
    let cycle = catalog_entry(&view, "normalModeInCycle").expect("the mode cycle is reported");
    let Setting::Toggle {
        value: cycle_enabled,
    } = &cycle.setting.0
    else {
        panic!("the cycle flag is a toggle: {:?}", cycle.setting.0);
    };
    assert!(!*cycle_enabled, "a false toggle is published as false");
    let triple = catalog_entry(&view, "leftTriplePress").expect("the triple press is reported");
    let Setting::OptionalSelect {
        value: triple_value,
        ..
    } = &triple.setting.0
    else {
        panic!(
            "the button gesture is an optional select: {:?}",
            triple.setting.0
        );
    };
    assert_eq!(
        *triple_value, None,
        "an unassigned gesture is absent, not a string"
    );
    let profile =
        catalog_entry(&view, "presetEqualizerProfile").expect("the profile select exists");
    let Setting::PresetEqualizerProfileSelect {
        presets,
        value: profile_value,
        ..
    } = &profile.setting.0
    else {
        panic!("the preset select is published: {:?}", profile.setting.0);
    };
    assert_eq!(presets.len(), 22);
    assert_eq!(
        *profile_value, None,
        "a custom curve selects no factory profile"
    );

    let firmware = catalog_entry(&view, "firmwareVersionLeft").expect("the firmware is reported");
    assert_eq!(firmware.kind, ModularSettingKind::Information);
    assert_eq!(firmware.category.0.to_string(), "deviceInformation");
    assert_eq!(
        firmware.setting.0,
        Setting::Information {
            value: "04.29".into(),
            translated_value: "04.29".into(),
        }
    );
    assert_eq!(firmware.availability, ClientSettingAvailability::Available);

    let reset =
        catalog_entry(&view, "resetButtonsToDefault").expect("the button reset action exists");
    assert_eq!(reset.kind, ModularSettingKind::Action);
    assert_eq!(reset.category.0.to_string(), "general");
    assert_eq!(reset.setting.0, Setting::Action);

    // A row the model does not report, a model-specific setting of another
    // model and a targeted read outside this catalog's state scope are absent.
    assert!(catalog_entry(&view, "noiseCancelingMode").is_none());
    assert!(catalog_entry(&view, "sideTone").is_none());
    assert!(catalog_entry(&view, "autoStopTimer").is_none());
    assert!(catalog_entry(&view, "alarm1Time").is_none());

    // Every id is the legacy camelCase spelling and round-trips through SettingId.
    let mut ids = Vec::with_capacity(snapshot.catalog.len());
    for entry in &snapshot.catalog {
        let id = entry.setting_id.0;
        let spelling = id.to_string();
        assert_eq!(
            spelling
                .parse::<openscq30_lib::settings::SettingId>()
                .expect("a valid setting id"),
            id
        );
        let expected_kind = match &entry.setting.0 {
            Setting::Information { .. } => ModularSettingKind::Information,
            Setting::Action | Setting::ImportString { .. } => ModularSettingKind::Action,
            _ => ModularSettingKind::Control,
        };
        assert_eq!(
            entry.kind, expected_kind,
            "{spelling} is classified by its shared variant"
        );
        ids.push(spelling);
    }
    let unique: std::collections::HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len(), "catalog ids are unique");
    assert!(ids.iter().any(|id| id == "ldac"));

    let _ = service.close_session();
}

#[test]
fn the_shared_availability_rule_reaches_the_catalog_and_refuses_before_a_frame() {
    let (service, frames) = open_recorded(VirtualA3909, model_target());
    let view = wait_for_ready(&service);
    let unavailable = ClientSettingAvailability::Unavailable {
        reason: AvailabilityReason::RequiresBothEarbuds,
    };
    for id in ["volumeAdjustments", "presetEqualizerProfile"] {
        let entry = catalog_entry(&view, id).expect("the A3909 reports the curve setting");
        assert_eq!(
            entry.availability, unavailable,
            "{id} follows the shared one-earbud rule"
        );
    }
    let curves = match &catalog_entry(&view, "volumeAdjustments")
        .expect("the curve is reported")
        .setting
        .0
    {
        Setting::Equalizer { value, .. } => value.clone(),
        other => panic!("the curve is an equalizer: {other:?}"),
    };
    let value = serde_json::json!({"type": "i16Vec", "value": curves}).to_string();
    let before = frames.count();
    let result = write_setting(&service, &view, "volumeAdjustments", &value);
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnavailableSetting,
        }
    );
    assert_eq!(
        frames.count(),
        before,
        "an unavailable catalog setting sends no write frame"
    );
    let _ = service.close_session();
}

#[test]
fn an_a3954_ldac_catalog_toggle_is_confirmed_by_fresh_state_and_reversible() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    let ldac = catalog_entry(&ready, "ldac").expect("the A3954 reports LDAC");
    let Setting::Toggle {
        value: initially_enabled,
    } = &ldac.setting.0
    else {
        panic!("LDAC is a toggle");
    };
    let initially_enabled = *initially_enabled;

    let result = write_setting(&service, &ready, "ldac", &bool_json(!initially_enabled));
    let snapshot = expect_applied(result);
    let confirmed = snapshot.ldac.expect("the state still reports LDAC").enabled;
    assert_eq!(
        confirmed, !initially_enabled,
        "the fresh read-back confirms the toggle"
    );
    let entry = snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "ldac")
        .expect("the confirmed snapshot carries the catalog");
    assert_eq!(
        entry.setting.0,
        Setting::Toggle { value: confirmed },
        "the confirmed catalog row reports the same fresh value"
    );
    assert_eq!(
        frames.bodies(LDAC_WRITE),
        vec![vec![u8::from(!initially_enabled)]],
        "the catalog command writes the measured LDAC flag"
    );
    let changed = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == !initially_enabled)
            )
    });
    assert_eq!(changed.session_token, ready.session_token);

    // Restore the original value on the revision the fresh state published.
    let result = write_setting(&service, &changed, "ldac", &bool_json(initially_enabled));
    let snapshot = expect_applied(result);
    assert_eq!(
        snapshot.ldac.expect("the state still reports LDAC").enabled,
        initially_enabled
    );
    assert_eq!(
        frames.bodies(LDAC_WRITE),
        vec![
            vec![u8::from(!initially_enabled)],
            vec![u8::from(initially_enabled)]
        ],
        "the restore is one more measured LDAC frame with the original value"
    );
    let ldac_frame = |value: bool| {
        vec![
            0x08,
            0xEE,
            0x00,
            0x00,
            0x00,
            0x01,
            0xFF,
            0x0B,
            0x00,
            u8::from(value),
            0x01 + u8::from(value),
        ]
    };
    assert_eq!(
        frames.with_command(LDAC_WRITE),
        vec![
            ldac_frame(!initially_enabled),
            ldac_frame(initially_enabled)
        ],
        "the complete LDAC frames match the measured prefix, length and checksum layout"
    );
    let restored = wait_for(&service, |view| {
        view.revision > changed.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == initially_enabled)
            )
    });
    assert_eq!(
        catalog_entry(&restored, "ldac")
            .map(|entry| entry.setting.0.clone())
            .expect("the catalog is on the restored revision"),
        Setting::Toggle {
            value: initially_enabled
        }
    );
    let _ = service.close_session();
}

#[test]
fn set_sound_mode_repeats_a3954_direct_writes_and_confirms_each_from_state() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    let setting = super::types::ModularSoundModeSetting {
        mode: super::types::ModularSoundMode::Normal,
        position: 6,
    };
    assert_eq!(snapshot_of(&ready).mode_position, Some(11));
    for _ in 0..2 {
        let start = frames.count();
        let confirmed = expect_applied(
            service
                .set_sound_mode(setting)
                .expect("a direct mode write"),
        );
        assert_eq!(confirmed.mode, Some(setting.mode));
        assert_eq!(confirmed.mode_position, Some(setting.position));
        let sent = frames.frames();
        let writes = &sent[start..];
        let index = writes
            .iter()
            .position(|frame| frame[5..7] == SOUND_MODE_WRITE)
            .expect("a mode write");
        assert!(
            writes[index + 1..]
                .iter()
                .any(|frame| frame[5..7] == [0x01, 0x01])
        );
    }
    assert_eq!(frames.bodies(SOUND_MODE_WRITE), vec![vec![2, 6, 0, 1]; 2]);
    let _ = service.close_session();
}

#[test]
fn a3954_mode_write_restores_the_remembered_strength_through_the_shared_catalog() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    assert_eq!(snapshot_of(&ready).mode_position, Some(11));
    assert_eq!(
        catalog_entry(&ready, "ambientSoundMode").map(|entry| entry.setting.0.clone()),
        Some(Setting::Select {
            setting: openscq30_lib::settings::Select {
                options: ["Normal", "NoiseCanceling", "Transparency"]
                    .iter()
                    .map(|option| std::borrow::Cow::Borrowed(*option))
                    .collect(),
                localized_options: ["Normal", "Noise canceling", "Transparency"]
                    .iter()
                    .map(|label| (*label).to_owned())
                    .collect(),
            },
            value: std::borrow::Cow::Borrowed("NoiseCanceling"),
        })
    );

    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "ambientSoundMode",
        &string_json("Normal"),
    ));
    assert_eq!(changed.mode, Some(super::types::ModularSoundMode::Normal));
    assert_eq!(changed.mode_position, Some(6));
    assert_eq!(
        frames.bodies(SOUND_MODE_WRITE),
        vec![vec![2, 6, 0, 1]],
        "the shared command translates Normal to its measured mode and position"
    );

    let normal = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot } if snapshot.mode_position == Some(6)
            )
    });
    let restored = expect_applied(write_setting(
        &service,
        &normal,
        "ambientSoundMode",
        &string_json("NoiseCanceling"),
    ));
    assert_eq!(
        restored.mode_position,
        Some(11),
        "selecting the mode again restores the strength remembered from the confirmed state"
    );
    assert_eq!(
        frames.bodies(SOUND_MODE_WRITE),
        vec![vec![2, 6, 0, 1], vec![0, 11, 0, 1]],
        "the restore frame carries the remembered position, not the legacy minimum"
    );
    let _ = service.close_session();
}

#[test]
fn a3062_side_tone_is_a_different_catalog_setting_confirmed_by_fresh_state() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    assert!(
        catalog_entry(&ready, "sideTone").is_some(),
        "the A3062 reports its side-tone toggle"
    );
    let side_tone = catalog_entry(&ready, "sideTone").expect("the side tone exists");
    let Setting::Toggle {
        value: initially_enabled,
    } = &side_tone.setting.0
    else {
        panic!("the side tone is a toggle: {:?}", side_tone.setting.0);
    };
    let initially_enabled = *initially_enabled;

    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "sideTone",
        &bool_json(!initially_enabled),
    ));
    let entry = changed
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "sideTone")
        .expect("the fresh snapshot carries its catalog");
    assert_eq!(
        entry.setting.0,
        Setting::Toggle {
            value: !initially_enabled
        }
    );
    assert_eq!(
        frames.bodies(SIDE_TONE_WRITE),
        vec![vec![u8::from(!initially_enabled)]],
        "the A3062 side-tone write uses its own measured command"
    );
    let next = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot
                        .catalog
                        .iter()
                        .any(|entry| entry.setting_id.0.to_string() == "sideTone"
                            && entry.setting.0 == Setting::Toggle { value: !initially_enabled })
            )
    });
    let restored = expect_applied(write_setting(
        &service,
        &next,
        "sideTone",
        &bool_json(initially_enabled),
    ));
    let entry = restored
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "sideTone")
        .expect("the restored snapshot carries its catalog");
    assert_eq!(
        entry.setting.0,
        Setting::Toggle {
            value: initially_enabled
        }
    );
    assert_eq!(
        frames.bodies(SIDE_TONE_WRITE),
        vec![
            vec![u8::from(!initially_enabled)],
            vec![u8::from(initially_enabled)]
        ]
    );
    let _ = service.close_session();
}

#[test]
fn a_sleep_audio_value_already_in_state_is_reported_without_a_write_frame() {
    let (service, frames) = open_recorded(VirtualD1301, model_target());
    let ready = wait_for_ready(&service);
    let entry =
        catalog_entry(&ready, "autoSwitchOnceAsleep").expect("the D1301 reports sleep audio");
    assert_eq!(entry.kind, ModularSettingKind::Control);
    let Setting::Select { value, .. } = &entry.setting.0 else {
        panic!("the sleep audio choice is a select: {:?}", entry.setting.0);
    };
    let initially_selected = value.to_string();
    assert_eq!(initially_selected, "PauseAudio");

    // The shared command starts with the enable flag; the fresh pre-read finds
    // the configured action already in effect and the session reports
    // AlreadyInState without sending the enable write.
    let result = write_setting(
        &service,
        &ready,
        "autoSwitchOnceAsleep",
        &string_json(&initially_selected),
    );
    let ModularWriteResult::AlreadyInState { snapshot } = result else {
        panic!("the same confirmed sleep-audio choice is AlreadyInState, got {result:?}");
    };
    assert!(
        snapshot.catalog.iter().any(|entry| {
            entry.setting_id.0.to_string() == "autoSwitchOnceAsleep"
                && matches!(
                    &entry.setting.0,
                    Setting::Select { value, .. } if value.as_ref() == initially_selected
                )
        }),
        "the confirmed catalog keeps the unchanged choice"
    );
    assert!(
        frames
            .with_command(AUTO_SWITCH_ONCE_ASLEEP_COMMAND)
            .is_empty(),
        "AlreadyInState sends no enable write frame"
    );

    // AlreadyInState publishes no new revision, so the same snapshot revision
    // still binds the next action. Another action is the second command of the
    // shared two-step write: the enable flag already matches, so only the
    // measured sleep-control frame is sent, and its fresh read-back confirms
    // the action.
    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "autoSwitchOnceAsleep",
        &string_json("PlayLocalAudio"),
    ));
    assert!(changed.catalog.iter().any(|entry| {
        entry.setting_id.0.to_string() == "autoSwitchOnceAsleep"
            && matches!(
                &entry.setting.0,
                Setting::Select { value, .. } if value.as_ref() == "PlayLocalAudio"
            )
    }));
    assert!(
        frames
            .with_command(AUTO_SWITCH_ONCE_ASLEEP_COMMAND)
            .is_empty(),
        "the switch was already enabled, so its fresh pre-read sends no frame"
    );
    assert_eq!(
        frames.bodies(SLEEP_CONTROL_COMMAND),
        vec![vec![0xFF, 0xFF, 0xFF, 1]],
        "the post-sleep action is the measured sleep-control frame for PlayLocalAudio"
    );
    let paused = wait_for(&service, |view| view.revision > ready.revision);
    let restored = expect_applied(write_setting(
        &service,
        &paused,
        "autoSwitchOnceAsleep",
        &string_json(&initially_selected),
    ));
    assert!(restored.catalog.iter().any(|entry| {
        entry.setting_id.0.to_string() == "autoSwitchOnceAsleep"
            && matches!(
                &entry.setting.0,
                Setting::Select { value, .. } if value.as_ref() == initially_selected
            )
    }));
    assert_eq!(
        frames.bodies(SLEEP_CONTROL_COMMAND),
        vec![vec![0xFF, 0xFF, 0xFF, 1], vec![0xFF, 0xFF, 0xFF, 0]],
        "restoring the action sends the measured frame with the original action"
    );
    let _ = service.close_session();
}

#[test]
fn a_sleep_audio_action_failure_after_the_enable_flag_is_a_partial_outcome() {
    let cut = Arc::new(AtomicBool::new(false));
    let provider = CutLinkAfterWrite {
        inner: VirtualD1301,
        command: SLEEP_CONTROL_COMMAND,
        cut: Arc::clone(&cut),
        error: TransportError::Disconnected,
    };
    let (service, frames) = open_recorded(provider, model_target());
    let ready = wait_for_ready(&service);
    let Setting::Select { value, .. } = &catalog_entry(&ready, "autoSwitchOnceAsleep")
        .expect("the D1301 reports sleep audio")
        .setting
        .0
    else {
        panic!("the sleep audio choice is a select");
    };
    assert_eq!(value.as_ref(), "PauseAudio");

    // Disable the flag first so the next choice has to change the enable flag
    // and then write the post-sleep action as its second command.
    let disabled = expect_applied(write_setting(
        &service,
        &ready,
        "autoSwitchOnceAsleep",
        &string_json("KeepAudio"),
    ));
    assert!(disabled.catalog.iter().any(|entry| {
        entry.setting_id.0.to_string() == "autoSwitchOnceAsleep"
            && matches!(
                &entry.setting.0,
                Setting::Select { value, .. } if value.as_ref() == "KeepAudio"
            )
    }));
    let disabled_view = wait_for(&service, |view| view.revision > ready.revision);

    // The next choice confirms the enable flag, then the action frame is sent
    // and the link is lost before its confirmation.
    let result = write_setting(
        &service,
        &disabled_view,
        "autoSwitchOnceAsleep",
        &string_json("PlayLocalAudio"),
    );
    assert_eq!(
        result,
        ModularWriteResult::SleepAudioPartial {
            observed: Some(ModularSleepAudio {
                enabled: Some(true),
                action: ModularPostSleepAudio::Pause,
            }),
            failure: ModularCommandFailure::Disconnected,
        },
        "the confirmed enable flag is retained with the action failure, never reported as applied"
    );
    assert_eq!(
        frames.bodies(AUTO_SWITCH_ONCE_ASLEEP_COMMAND),
        vec![vec![0], vec![1]],
        "the disable and enable writes are the measured enable-flag frames"
    );
    assert_eq!(
        frames.bodies(SLEEP_CONTROL_COMMAND),
        vec![vec![0xFF, 0xFF, 0xFF, 1]],
        "the action frame was sent before the link was lost"
    );
    let _ = service.close_session();
}

#[test]
fn an_acknowledged_action_is_accepted_and_not_reported_as_applied() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    let result = write_setting(&service, &ready, "resetButtonsToDefault", &bool_json(true));
    let ModularWriteResult::Accepted { snapshot } = result else {
        panic!("the acknowledged button reset is Accepted, got {result:?}");
    };
    assert_eq!(snapshot.model, "A3954");
    assert_eq!(
        frames.bodies(BUTTON_RESET_WRITE),
        vec![Vec::<u8>::new()],
        "the reset action is one acknowledged frame without a body"
    );
    // The value is a write-only action: there is no readable reset value and the
    // action is not presented as an Applied change of a setting.
    assert_eq!(
        catalog_entry(&ready, "resetButtonsToDefault").map(|entry| entry.kind),
        Some(ModularSettingKind::Action)
    );
    let _ = service.close_session();
}

#[test]
fn a_lost_confirmation_is_a_typed_failure_and_keeps_the_devices_fresh_state() {
    let provider = VirtualSoundcoreDevice::with_first_sound_mode_mismatch(
        SoundModeSetting {
            mode: SoundMode::NoiseCanceling,
            position: 10,
        },
        SoundModeSetting {
            mode: SoundMode::NoiseCanceling,
            position: 8,
        },
    );
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    assert_eq!(snapshot_of(&ready).mode_position, Some(10));
    assert_eq!(
        catalog_entry(&ready, "ambientSoundMode").map(|entry| entry.setting.0.clone()),
        Some(Setting::Select {
            setting: openscq30_lib::settings::Select {
                options: ["Normal", "NoiseCanceling", "Transparency"]
                    .iter()
                    .map(|option| std::borrow::Cow::Borrowed(*option))
                    .collect(),
                localized_options: ["Normal", "Noise canceling", "Transparency"]
                    .iter()
                    .map(|label| (*label).to_owned())
                    .collect(),
            },
            value: std::borrow::Cow::Borrowed("NoiseCanceling"),
        })
    );

    let result = write_setting(&service, &ready, "ambientSoundMode", &string_json("Normal"));
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::Unconfirmed,
        },
        "an acknowledged write whose read-back disagrees is Unconfirmed, never Applied"
    );
    assert_eq!(
        frames.bodies(SOUND_MODE_WRITE),
        vec![vec![2, 6, 0, 0]],
        "the write reached the wire before the device reported a different state"
    );
    let after = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot } if snapshot.mode_position == Some(8)
            )
    });
    assert_eq!(
        snapshot_of(&after).mode,
        Some(super::types::ModularSoundMode::NoiseCanceling),
        "the screen keeps the state the device actually reported"
    );
    let _ = service.close_session();
}

#[test]
fn a3954_airplane_mode_mismatch_is_unconfirmed_and_keeps_the_confirmed_controls() {
    // The first sound-mode write is acknowledged but its read-back keeps the
    // previous airplane byte (ManualUpdate = false); the frame carries the
    // requested automatic-update byte plus every nonzero neighbouring control
    // of the fixed session state (NoiseCanceling at position 11, wind on).
    let (service, frames) = open_recorded(
        VirtualSoundcoreDevice::with_first_airplane_mode_mismatch(false),
        virtual_a3954_target(),
    );
    let ready = wait_for_ready(&service);
    let snapshot = snapshot_of(&ready);
    assert_eq!(select_value(snapshot, "airplaneMode"), "ManualUpdate");
    assert_eq!(select_value(snapshot, "ambientSoundMode"), "NoiseCanceling");
    assert_eq!(snapshot.mode_position, Some(11));
    assert!(toggle_value(snapshot, "windNoiseSuppression"));
    assert_eq!(information_value(snapshot, "windNoiseDetected"), "false");

    let result = write_setting(
        &service,
        &ready,
        "airplaneMode",
        &string_json("AutomaticUpdate"),
    );
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::Unconfirmed,
        },
        "a sent airplane frame whose read-back reports the old value is Unconfirmed, never Rejected"
    );
    assert_eq!(
        frames.bodies(SOUND_MODE_WRITE),
        vec![vec![0x00, 0x0b, 0x01, 0x01]],
        "the airplane write put the requested byte and all three confirmed neighbouring bytes on the wire"
    );

    let after = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(view.connection, ModularConnection::Ready { .. })
            && select_value(snapshot_of(view), "airplaneMode") == "ManualUpdate"
    });
    let snapshot = snapshot_of(&after);
    assert_eq!(
        select_value(snapshot, "airplaneMode"),
        "ManualUpdate",
        "the fresh read-back keeps the confirmed old airplane value, not the requested one"
    );
    assert_eq!(snapshot.mode_position, Some(11));
    assert_eq!(select_value(snapshot, "ambientSoundMode"), "NoiseCanceling");
    assert!(toggle_value(snapshot, "windNoiseSuppression"));
    assert_eq!(information_value(snapshot, "windNoiseDetected"), "false");

    // The scripted mismatch is consumed once; the next attempt applies.
    let applied = write_setting(
        &service,
        &after,
        "airplaneMode",
        &string_json("AutomaticUpdate"),
    );
    let snapshot = match applied {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("the second airplane attempt is confirmed: {other:?}"),
    };
    assert_eq!(select_value(&snapshot, "airplaneMode"), "AutomaticUpdate");
    assert_eq!(snapshot.mode_position, Some(11));
    assert_eq!(
        select_value(&snapshot, "ambientSoundMode"),
        "NoiseCanceling"
    );
    assert!(toggle_value(&snapshot, "windNoiseSuppression"));
    assert_eq!(information_value(&snapshot, "windNoiseDetected"), "false");
    assert_eq!(
        frames.bodies(SOUND_MODE_WRITE),
        vec![vec![0x00, 0x0b, 0x01, 0x01], vec![0x00, 0x0b, 0x01, 0x01]],
        "both airplane attempts are the same measured four-byte frame"
    );
    let _ = service.close_session();
}

#[test]
fn airplane_mode_refusals_before_a_frame_stay_distinct_from_unconfirmed_writes() {
    // A state whose reported mode/position pair is not writable passes state
    // decoding but fails the session's pre-write admission: the command was
    // accepted by the handle only to be refused before any frame, and the
    // bridge reports that pre-write refusal, never Unconfirmed.
    let (service, frames) = open_recorded(
        VirtualSoundcoreDevice::with_a3954_sound_mode_controls([0x00, 0x06, 0x01, 0x03]),
        virtual_a3954_target(),
    );
    let ready = wait_for_ready(&service);
    let snapshot = snapshot_of(&ready);
    assert_eq!(snapshot.mode_position, Some(6));
    assert_eq!(select_value(snapshot, "airplaneMode"), "AutomaticUpdate");
    let before = frames.count();
    let rejected = write_setting(
        &service,
        &ready,
        "airplaneMode",
        &string_json("ManualUpdate"),
    );
    assert_eq!(
        rejected,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::Rejected {
                reason: ModularRejection::UnsupportedSoundMode,
            },
        },
        "the session's admission refusal is the typed Rejected cause, not an Unconfirmed write"
    );
    assert_eq!(
        frames.count(),
        before,
        "the pre-write refusal sends no sound-mode frame or read"
    );
    let _ = service.close_session();

    // A model whose confirmed snapshot has no airplaneMode row refuses the
    // setting before dispatch: a top-level Rejected with no frame at all.
    let (service, frames) = open_recorded(VirtualA3004, model_target());
    let ready = wait_for_ready(&service);
    let before = frames.count();
    let rejected = write_setting(
        &service,
        &ready,
        "airplaneMode",
        &string_json("AutomaticUpdate"),
    );
    assert_eq!(
        rejected,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting,
        }
    );
    assert_eq!(
        frames.count(),
        before,
        "an unsupported airplaneMode row sends no frame on another model"
    );
    let _ = service.close_session();
}

#[test]
fn a_link_lost_after_the_write_frame_is_disconnected_and_keeps_the_last_confirmed_state() {
    let cut = Arc::new(AtomicBool::new(false));
    let provider = CutLinkAfterWrite {
        inner: VirtualSoundcoreDevice,
        command: LDAC_WRITE,
        cut: Arc::clone(&cut),
        error: TransportError::Disconnected,
    };
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    let Setting::Toggle {
        value: initially_enabled,
    } = &catalog_entry(&ready, "ldac")
        .expect("the A3954 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let initially_enabled = *initially_enabled;

    let result = write_setting(&service, &ready, "ldac", &bool_json(!initially_enabled));
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::Disconnected,
        },
        "a link lost after the write frame is Disconnected, not Applied"
    );
    assert_eq!(
        frames.bodies(LDAC_WRITE),
        vec![vec![u8::from(!initially_enabled)]],
        "the write frame did leave before the link was lost"
    );
    let failed = wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    let failed_token = failed.session_token;
    let failed_revision = failed.revision;
    let ModularConnection::Failed {
        last_confirmed: Some(snapshot),
        ..
    } = failed.connection
    else {
        panic!("the failed revision retains the last confirmed snapshot: {failed:?}");
    };
    assert_eq!(
        snapshot
            .ldac
            .expect("the retained snapshot reports LDAC")
            .enabled,
        initially_enabled,
        "the interrupted write is not shown as applied"
    );
    assert!(
        snapshot
            .catalog
            .iter()
            .any(|entry| entry.setting_id.0.to_string() == "ldac"
                && entry.setting.0
                    == Setting::Toggle {
                        value: initially_enabled
                    }),
        "the retained catalog still carries the last confirmed value"
    );
    let before_closed = frames.count();
    let closed = service
        .write_setting(
            failed_token,
            failed_revision,
            "ldac".to_owned(),
            bool_json(initially_enabled),
        )
        .expect("a closed terminal session still returns a typed result");
    assert_eq!(
        closed,
        ModularWriteResult::Rejected {
            reason: ModularRejection::Closed,
        },
        "a session object that is still attached in a terminal state refuses as Closed"
    );
    assert_eq!(
        frames.count(),
        before_closed,
        "a closed terminal session sends no frame"
    );
    // A failed session is closed best-effort; its typed close failure is the
    // already observed link loss.
    let _ = service.close_session();
}

#[test]
fn a_link_closed_after_the_write_frame_interrupts_the_confirmation() {
    let cut = Arc::new(AtomicBool::new(false));
    let provider = CutLinkAfterWrite {
        inner: VirtualSoundcoreDevice,
        command: LDAC_WRITE,
        cut: Arc::clone(&cut),
        error: TransportError::Closed,
    };
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    let Setting::Toggle {
        value: initially_enabled,
    } = &catalog_entry(&ready, "ldac")
        .expect("the A3954 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let result = write_setting(&service, &ready, "ldac", &bool_json(!initially_enabled));
    let ModularWriteResult::Failed {
        failure: ModularCommandFailure::ConfirmationInterrupted { failure },
    } = result
    else {
        panic!("a closed link after the write frame interrupts the confirmation, got {result:?}");
    };
    assert!(
        matches!(
            failure,
            ModularSessionFailure::Transport {
                failure: ModularTransportFailure::Closed | ModularTransportFailure::Disconnected,
                ..
            } | ModularSessionFailure::Closed
        ),
        "the interruption carries the typed link cause: {failure:?}"
    );
    assert_eq!(
        frames.bodies(LDAC_WRITE),
        vec![vec![u8::from(!initially_enabled)]],
        "the write frame left before the confirmation was interrupted"
    );
    let _ = service.close_session();
}

#[test]
fn a_read_only_a3949_equalizer_is_read_only_with_the_shared_reason_and_sends_no_frame() {
    let (service, frames) = open_recorded(VirtualA3949, model_target());
    let ready = wait_for_ready(&service);
    let entry =
        catalog_entry(&ready, "volumeAdjustments").expect("the A3949 reports its observed curve");
    let Setting::Equalizer {
        read_only, value, ..
    } = &entry.setting.0
    else {
        panic!(
            "the volume adjustments are an equalizer: {:?}",
            entry.setting.0
        );
    };
    assert!(*read_only, "the A3949 reports its custom curve read-only");
    assert_eq!(
        entry.availability,
        ClientSettingAvailability::ReadOnly {
            reason: AvailabilityReason::ModelWithoutWrite,
        },
        "the read-only curve keeps the shared model-without-write reason instead of Available"
    );
    let curve_json = serde_json::json!({"type": "i16Vec", "value": value}).to_string();
    let before = frames.count();
    let result = write_setting(&service, &ready, "volumeAdjustments", &curve_json);
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnavailableSetting,
        }
    );
    assert_eq!(
        frames.count(),
        before,
        "the read-only curve refuses before any frame"
    );
    let _ = service.close_session();
}

#[test]
fn a_ldac_flag_with_one_earbud_is_read_only_and_refuses_before_a_frame() {
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| rewrite_a3954_state_frame(bytes, 1, 0));
    let provider = RewriteProvider {
        inner: VirtualSoundcoreDevice,
        rewrite,
    };
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    let entry = catalog_entry(&ready, "ldac").expect("the A3954 still reports the LDAC flag");
    assert_eq!(
        entry.availability,
        ClientSettingAvailability::ReadOnly {
            reason: AvailabilityReason::RequiresBothEarbuds,
        },
        "the shared one-earbud rule makes LDAC read-only"
    );
    let Setting::Toggle { value } = &entry.setting.0 else {
        panic!("LDAC is a toggle");
    };
    let before = frames.count();
    let result = write_setting(&service, &ready, "ldac", &bool_json(!*value));
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnavailableSetting,
        }
    );
    assert_eq!(
        frames.count(),
        before,
        "a read-only LDAC flag sends no write frame"
    );
    let _ = service.close_session();
}

#[test]
fn an_externally_changed_strength_is_remembered_before_the_next_ambient_switch() {
    let active = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&active);
    let rewrite: Arc<RewriteFn> = Arc::new(move |bytes| {
        if flag.load(Ordering::SeqCst) {
            // The device reports NoiseCanceling at position 8, an external
            // change no service write performed.
            rewrite_a3954_state_frame(bytes, 125, 0);
            rewrite_a3954_state_frame(bytes, 126, 8);
        }
    });
    let provider = RewriteProvider {
        inner: VirtualSoundcoreDevice,
        rewrite,
    };
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);

    // Seed the session memory from the initial NoiseCanceling position 11 and
    // move the confirmed state to Normal at 6.
    let normal = expect_applied(write_setting(
        &service,
        &ready,
        "ambientSoundMode",
        &string_json("Normal"),
    ));
    assert_eq!(normal.mode_position, Some(6));
    let normal_view = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot } if snapshot.mode_position == Some(6)
            )
    });

    // The device changes its strength outside the session; the next state read
    // (here a write to another setting) observes NoiseCanceling at 8.
    active.store(true, Ordering::SeqCst);
    let observed = write_setting(&service, &normal_view, "ldac", &bool_json(false));
    assert!(
        matches!(observed, ModularWriteResult::Applied { .. }),
        "the unrelated write is confirmed by the fresh state: {observed:?}"
    );
    let after_observation = wait_settled(&service, |view| {
        view.revision > normal_view.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.mode_position == Some(8)
                        && snapshot.ldac.is_some_and(|ldac| !ldac.enabled)
            )
    });
    assert_eq!(
        snapshot_of(&after_observation).mode_position,
        Some(8),
        "the fresh state carries the externally changed NoiseCanceling strength"
    );
    // The external condition ends; the device reports its own state again.
    // The next switch to Normal is confirmed by the unmodified read-back.
    active.store(false, Ordering::SeqCst);

    // Switching away and back restores the strength the device actually
    // reported (8), not the old remembered strength (11).
    let normal_again = expect_applied(write_setting(
        &service,
        &after_observation,
        "ambientSoundMode",
        &string_json("Normal"),
    ));
    assert_eq!(normal_again.mode_position, Some(6));
    let normal_again_view = wait_settled(&service, |view| {
        view.revision > after_observation.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot } if snapshot.mode_position == Some(6)
            )
    });
    let restored = expect_applied(write_setting(
        &service,
        &normal_again_view,
        "ambientSoundMode",
        &string_json("NoiseCanceling"),
    ));
    assert_eq!(
        restored.mode_position,
        Some(8),
        "the reset chooses the externally reported strength, not the stale one"
    );
    assert_eq!(
        frames.bodies(SOUND_MODE_WRITE).last(),
        Some(&vec![0, 8, 0, 1]),
        "the restore frame carries the externally reported position 8"
    );
    let _ = service.close_session();
}

#[test]
fn a_catalog_write_before_the_first_confirmed_state_is_not_ready() {
    let (service, _frames) = open_recorded(PendingProvider, virtual_a3954_target());
    let opening = wait_for(&service, |view| view.revision > 0);
    assert!(matches!(opening.connection, ModularConnection::Connecting));
    let result = write_setting(&service, &opening, "ldac", &bool_json(false));
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::NotReady,
        }
    );
    let _ = service.close_session();
}

#[test]
fn stale_tokens_revisions_and_invalid_requests_are_refused_before_any_frame() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    let Setting::Toggle {
        value: initially_enabled,
    } = &catalog_entry(&ready, "ldac")
        .expect("the A3954 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let initially_enabled = *initially_enabled;
    let before = frames.count();

    // Stale revision: the next revision of the snapshot has not been requested.
    let stale_revision = service
        .write_setting(
            ready.session_token,
            ready.revision + 1,
            "ldac".to_owned(),
            bool_json(!initially_enabled),
        )
        .expect("a typed refusal");
    assert_eq!(
        stale_revision,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        }
    );
    // Stale token: a token that does not name the active service session.
    let stale_token = service
        .write_setting(
            ready.session_token + 1,
            ready.revision,
            "ldac".to_owned(),
            bool_json(!initially_enabled),
        )
        .expect("a typed refusal");
    assert_eq!(
        stale_token,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleSession,
        }
    );

    // Unknown setting id, a setting absent from this model, a read-only row, a
    // malformed value, a wrong value type, an unknown option and an out-of-range
    // number are all typed refusals before a frame can leave.
    for (id, value, reason) in [
        (
            "somethingNew",
            bool_json(true),
            ModularRejection::UnsupportedSetting,
        ),
        (
            "noiseCancelingMode",
            string_json("Adaptive"),
            ModularRejection::UnsupportedSetting,
        ),
        (
            "firmwareVersionLeft",
            string_json("04.29"),
            ModularRejection::UnsupportedSetting,
        ),
        (
            "ldac",
            "{not json".to_owned(),
            ModularRejection::InvalidValue,
        ),
        (
            "ldac",
            "{\"type\":\"somethingElse\",\"value\":1}".to_owned(),
            ModularRejection::InvalidValue,
        ),
        ("ldac", string_json("true"), ModularRejection::InvalidValue),
        (
            "ambientSoundMode",
            bool_json(true),
            ModularRejection::InvalidValue,
        ),
        (
            "ambientSoundMode",
            string_json("Bogus"),
            ModularRejection::InvalidValue,
        ),
        (
            "limitHighVolumeDbLimit",
            i32_json(50),
            ModularRejection::InvalidValue,
        ),
        (
            "limitHighVolumeDbLimit",
            i32_json(91),
            ModularRejection::InvalidValue,
        ),
        (
            "resetButtonsToDefault",
            string_json("true"),
            ModularRejection::InvalidValue,
        ),
    ] {
        let result = write_setting(&service, &ready, id, &value);
        assert_eq!(
            result,
            ModularWriteResult::Rejected { reason },
            "{id} with {value} is refused with its typed reason"
        );
    }
    assert_eq!(
        frames.count(),
        before,
        "every refused request leaves without sending a frame"
    );
    assert_eq!(
        snapshot_of(&ready)
            .ldac
            .expect("LDAC is still reported")
            .enabled,
        initially_enabled
    );

    // A successful write advances the confirmed revision; the earlier revision
    // can no longer write even with the same token.
    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "ldac",
        &bool_json(!initially_enabled),
    ));
    assert_eq!(
        changed.ldac.expect("LDAC reported").enabled,
        !initially_enabled
    );
    let advanced = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == !initially_enabled)
            )
    });
    let ldac_frames = frames.with_command(LDAC_WRITE).len();
    let old_revision = service
        .write_setting(
            advanced.session_token,
            ready.revision,
            "ldac".to_owned(),
            bool_json(initially_enabled),
        )
        .expect("a typed refusal");
    assert_eq!(
        old_revision,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        }
    );
    assert_eq!(
        frames.with_command(LDAC_WRITE).len(),
        ldac_frames,
        "the stale revision cannot send another write frame"
    );

    // A new service session has a new token even when its own revisions start
    // over; the old token is a typed StaleSession against the new session.
    let old_token = ready.session_token;
    let _ = service.close_session();
    service.open_demo().expect("reopen the virtual A3954");
    let reopened = wait_for_ready(&service);
    assert!(
        reopened.session_token > old_token,
        "a reopened session never reuses the previous token"
    );
    let stale_after_reopen = service
        .write_setting(
            old_token,
            reopened.revision,
            "ldac".to_owned(),
            bool_json(initially_enabled),
        )
        .expect("a typed refusal");
    assert_eq!(
        stale_after_reopen,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleSession,
        }
    );
    let restored = expect_applied(write_setting(
        &service,
        &reopened,
        "ldac",
        &bool_json(initially_enabled),
    ));
    assert_eq!(
        restored.ldac.expect("LDAC reported").enabled,
        initially_enabled
    );
    let _ = service.close_session();
}

#[test]
fn an_unknown_model_stays_read_only_without_a_catalog_or_a_write() {
    let (service, frames) = open_recorded(VirtualUnknownIdentity, model_target());
    let read_only = wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::ReadOnly { .. })
    });
    let ModularConnection::ReadOnly {
        reason,
        model,
        last_confirmed,
    } = &read_only.connection
    else {
        panic!("expected a read-only connection: {read_only:?}");
    };
    assert_eq!(
        *reason,
        super::types::ModularReadOnlyReason::UnknownIdentity
    );
    assert_eq!(*model, None);
    assert!(
        last_confirmed.is_none(),
        "no state is invented for an unknown model"
    );
    assert!(read_only.session_token > 0);
    assert_selection_refused(&service, &frames, &read_only, ModularRejection::ReadOnly);
    let before = frames.count();
    let result = service
        .write_setting(
            read_only.session_token,
            read_only.revision,
            "ldac".to_owned(),
            bool_json(false),
        )
        .expect("a typed refusal");
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::ReadOnly,
        }
    );
    assert_eq!(
        frames.count(),
        before,
        "an unknown model sends no write frame"
    );
    let _ = service.close_session();
}

#[test]
fn no_device_identifier_reaches_the_catalog_snapshot() {
    let (service, _frames) = open_a3954();
    let view = wait_for_ready(&service);
    let debug = format!("{view:?}");
    assert!(!debug.contains("DEMO0000000"));
    assert!(
        !debug
            .split(|character: char| !character.is_ascii_hexdigit() && character != ':')
            .any(|token| {
                let parts: Vec<&str> = token.split(':').collect();
                parts.len() == 6 && parts.iter().all(|part| part.len() == 2)
            }),
        "the catalog snapshot must not carry a Bluetooth address"
    );
    let _ = service.close_session();
}

#[test]
fn a_3876_zero_range_value_stays_distinct_from_a_false_toggle() {
    let (service, _frames) = open_recorded(VirtualA3876, model_target());
    let view = wait_for_ready(&service);
    let balance = catalog_entry(&view, "volumeBalance").expect("the A3876 reports volume balance");
    assert_eq!(
        balance.setting.0,
        Setting::I32Range {
            setting: openscq30_lib::settings::Range {
                range: -6..=6,
                step: 1,
            },
            value: 0,
        }
    );
    assert_eq!(balance.kind, ModularSettingKind::Control);
    let toggle = snapshot_of(&view)
        .catalog
        .iter()
        .find(|entry| matches!(entry.setting.0, Setting::Toggle { value: false }))
        .expect("the A3876 also reports a false toggle");
    assert_ne!(
        toggle.setting.0, balance.setting.0,
        "zero and false keep their own typed values"
    );
    // The zero value is a valid write of the range.
    let result = write_setting(&service, &view, "volumeBalance", &i32_json(0));
    assert!(
        matches!(
            result,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "zero passes the range validation: {result:?}"
    );
    let _ = service.close_session();
}

#[test]
fn a3062_submodes_come_from_its_catalog_and_a_mode_write_is_confirmed_by_fresh_state() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    assert_eq!(
        snapshot_of(&ready).mode,
        Some(super::types::ModularSoundMode::Normal),
        "the virtual Space One Pro starts in Normal and has no positioned scale"
    );
    let ambient =
        catalog_entry(&ready, "ambientSoundMode").expect("the A3062 offers its ambient modes");
    let Setting::Select {
        setting: ambient_select,
        value: ambient_value,
    } = &ambient.setting.0
    else {
        panic!("ambientSoundMode is a select");
    };
    assert_eq!(
        ambient_select
            .options
            .iter()
            .map(std::borrow::Cow::as_ref)
            .collect::<Vec<_>>(),
        vec!["NoiseCanceling", "Transparency", "Normal"],
        "the A3062 keeps the shared ambient option order"
    );
    assert_eq!(ambient_value.as_ref(), "Normal");
    assert_eq!(ambient.availability, ClientSettingAvailability::Available);

    let sub = catalog_entry(&ready, "noiseCancelingMode").expect("the A3062 reports its sub-mode");
    let Setting::Select {
        setting: sub_select,
        value: sub_value,
    } = &sub.setting.0
    else {
        panic!("noiseCancelingMode is a select");
    };
    assert_eq!(
        sub_select
            .options
            .iter()
            .map(std::borrow::Cow::as_ref)
            .collect::<Vec<_>>(),
        vec!["Custom", "Adaptive"],
        "the sub-mode options belong to the A3062, not to the A3954's catalog"
    );
    assert_eq!(sub_value.as_ref(), "Adaptive");
    assert_eq!(sub.availability, ClientSettingAvailability::Available);
    for (id, initial) in [("manualNoiseCanceling", 5), ("manualTransparency", 5)] {
        let entry = catalog_entry(&ready, id).unwrap_or_else(|| panic!("the A3062 reports {id}"));
        match &entry.setting.0 {
            Setting::I32Range { setting, value } => {
                assert_eq!(setting.range, 1..=5);
                assert_eq!(setting.step, 1);
                assert_eq!(*value, initial);
            }
            other => panic!("{id} is an integer range, got {other:?}"),
        }
        assert_eq!(entry.availability, ClientSettingAvailability::Available);
    }
    assert!(matches!(
        catalog_entry(&ready, "windNoiseSuppression").map(|entry| &entry.setting.0),
        Some(Setting::Toggle { value: false })
    ));
    let before = frames.count();
    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "ambientSoundMode",
        &string_json("NoiseCanceling"),
    ));
    assert_eq!(
        changed.mode,
        Some(super::types::ModularSoundMode::NoiseCanceling)
    );
    assert_eq!(changed.mode_position, None);
    assert!(
        frames.count() > before,
        "the mode write reached the virtual transport"
    );
    let next = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.mode == Some(super::types::ModularSoundMode::NoiseCanceling)
            )
    });
    let restored = expect_applied(write_setting(
        &service,
        &next,
        "ambientSoundMode",
        &string_json("Normal"),
    ));
    assert_eq!(restored.mode, Some(super::types::ModularSoundMode::Normal));
    let _ = service.close_session();
}

#[test]
fn a3949_catalog_contains_only_its_own_rows_and_keeps_the_read_only_curve() {
    let (service, _frames) = open_recorded(VirtualA3949, model_target());
    let ready = wait_for_ready(&service);
    let snapshot = snapshot_of(&ready);
    assert_eq!(snapshot.model, "A3949");
    assert_eq!(snapshot.mode, None, "the P20i family has no sound mode");
    let ids = snapshot
        .catalog
        .iter()
        .map(|entry| entry.setting_id.0.to_string())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        vec![
            "resetButtonsToDefault",
            "gamingMode",
            "presetEqualizerProfile",
            "volumeAdjustments",
            "importCustomEqualizerProfiles",
            "leftSinglePress",
            "rightSinglePress",
            "leftDoublePress",
            "rightDoublePress",
            "leftLongPress",
            "rightLongPress",
            "touchTone",
            "firmwareVersionLeft",
            "firmwareVersionRight",
            "batteryLevelLeft",
            "batteryLevelRight",
            "isChargingLeft",
            "isChargingRight",
            "twsStatus",
            "hostDevice",
        ],
        "the A3949 does not inherit A3954 or A3062 rows"
    );
    for absent in [
        "ambientSoundMode",
        "noiseCancelingMode",
        "transparencyMode",
        "manualNoiseCanceling",
        "manualTransparency",
        "ldac",
        "sideTone",
    ] {
        assert!(
            catalog_entry(&ready, absent).is_none(),
            "the A3949 has no {absent} row"
        );
    }
    assert_eq!(
        catalog_entry(&ready, "volumeAdjustments")
            .unwrap()
            .availability,
        ClientSettingAvailability::ReadOnly {
            reason: AvailabilityReason::ModelWithoutWrite,
        }
    );
    assert!(
        snapshot
            .catalog
            .iter()
            .filter(|entry| entry.setting_id.0.to_string() != "volumeAdjustments")
            .all(|entry| entry.availability == ClientSettingAvailability::Available),
        "the remaining confirmed A3949 rows stay available"
    );
    let _ = service.close_session();
}

/// The shared catalog's `volumeAdjustments` value as the i16Vec JSON the boundary takes.
fn equalizer_json(curve: &[i16]) -> String {
    serde_json::json!({"type": "i16Vec", "value": curve}).to_string()
}

/// The curve the shared catalog of one snapshot reports, when the model reports one.
fn snapshot_curve(snapshot: &ModularSnapshot) -> Option<Vec<i16>> {
    let entry = snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "volumeAdjustments")?;
    match &entry.setting.0 {
        Setting::Equalizer { value, .. } => Some(value.clone()),
        _ => None,
    }
}

fn view_curve(view: &ModularSessionView) -> Option<Vec<i16>> {
    match &view.connection {
        ModularConnection::Ready { snapshot } => snapshot_curve(snapshot),
        _ => None,
    }
}

/// Submits one live curve bound to a confirmed snapshot.
fn live_equalizer(
    service: &ModularSessionService,
    view: &ModularSessionView,
    curve: &[i16],
) -> ModularLiveEqualizerOutcome {
    service
        .set_equalizer_live(view.session_token, view.revision, equalizer_json(curve))
        .expect("a live value against a confirmed snapshot is a typed outcome")
}

/// A factory preset of the A3062 other than the initially reported one, and its visible curve.
fn a3062_second_preset(view: &ModularSessionView) -> (String, Vec<i16>) {
    let entry = catalog_entry(view, "presetEqualizerProfile")
        .expect("the A3062 reports its factory equalizer table");
    let Setting::PresetEqualizerProfileSelect {
        select, presets, ..
    } = &entry.setting.0
    else {
        panic!("presetEqualizerProfile is a preset select");
    };
    (select.options[1].to_string(), presets[1].clone())
}

/// The captured A3062 write is the independent reference for the outbound request.
/// The shared catalog exposes the eight visible bands; its custom-curve rule pads
/// the two hidden bands with zero. The capture was written with hidden band [9]
/// at -120, so the expected body is the captured body with the two hidden bands
/// replaced by the zero-gain byte. Everything else (header, hear-id fields, both
/// curve blocks, terminator) is the captured measured layout.
#[test]
fn a3062_custom_equalizer_body_is_the_captured_frame_and_a_fresh_state_confirms_it() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let curve = vec![30i16, -30, 60, 0, -60, 20, 0, -20];

    let result = write_setting(
        &service,
        &ready,
        "volumeAdjustments",
        &equalizer_json(&curve),
    );
    let snapshot = expect_applied(result);
    assert_eq!(
        snapshot_curve(&snapshot).as_deref(),
        Some(curve.as_slice()),
        "the fresh state confirms the requested curve"
    );
    let writes = frames.with_command([0x03, 0x87]);
    assert_eq!(writes.len(), 1, "one equalizer write frame was sent");
    let capture: &[u8] = include_bytes!("../../../core/data/a3062-eq-write.bin");
    let captured_body = frame_body(capture);
    let mut expected_body = captured_body.to_vec();
    expected_body[13] = 0x78;
    expected_body[51] = 0x78;
    assert_eq!(
        frame_body(&writes[0]),
        expected_body.as_slice(),
        "the outbound body is the captured measured layout with the hidden bands the shared catalog pads"
    );
    assert_eq!(
        writes[0].get(..9),
        capture.get(..9),
        "the header, command and length are the captured ones"
    );
    assert_eq!(writes[0].len(), capture.len());
    let _ = service.close_session();
}

#[test]
fn a3062_live_equalizer_positions_coalesce_into_one_confirmed_curve() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let before = frames.with_command([0x03, 0x87]).len();
    let final_curve = vec![60i16, -30, 0, 0, 0, 0, 0, 0];
    for first_band in [20i16, 40, 60] {
        let mut step = final_curve.clone();
        step[0] = first_band;
        assert_eq!(
            live_equalizer(&service, &ready, &step),
            ModularLiveEqualizerOutcome::Queued
        );
    }

    let settled = wait_for(&service, |view| {
        view_curve(view).as_deref() == Some(final_curve.as_slice())
    });
    assert_eq!(
        frames.with_command([0x03, 0x87]).len(),
        before + 1,
        "the session's live-equalizer interval coalesces the three positions into one write"
    );
    assert_eq!(
        view_curve(&settled).as_deref(),
        Some(final_curve.as_slice()),
        "the confirmed curve is the latest position"
    );
    let _ = service.close_session();
}

#[test]
fn a_live_equalizer_value_submitted_after_a_preset_applies_last() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let (preset_name, preset_curve) = a3062_second_preset(&ready);
    let applied = expect_applied(write_setting(
        &service,
        &ready,
        "presetEqualizerProfile",
        &string_json(&preset_name),
    ));
    assert_eq!(
        snapshot_curve(&applied).as_deref(),
        Some(preset_curve.as_slice()),
        "the factory preset is confirmed by the fresh state"
    );
    let after_preset = wait_settled(&service, |view| {
        view_curve(view).as_deref() == Some(preset_curve.as_slice())
    });

    let live = vec![60i16, -20, 0, 0, 0, 0, 0, 0];
    assert_eq!(
        live_equalizer(&service, &after_preset, &live),
        ModularLiveEqualizerOutcome::Queued
    );
    wait_for(&service, |view| {
        view_curve(view).as_deref() == Some(live.as_slice())
    });

    let writes = frames.with_command([0x03, 0x87]);
    assert_eq!(writes.len(), 2, "the preset and the live curve each wrote");
    assert_eq!(
        writes.last().and_then(|frame| frame.get(9..11)),
        Some([0xfe, 0xfe].as_slice()),
        "the later live curve carries the custom marker after the preset write"
    );
    let _ = service.close_session();
}

#[test]
fn a_factory_preset_submitted_after_a_pending_live_value_supersedes_it() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let (preset_name, preset_curve) = a3062_second_preset(&ready);
    let live = vec![60i16, -20, 0, 0, 0, 0, 0, 0];
    assert_eq!(
        live_equalizer(&service, &ready, &live),
        ModularLiveEqualizerOutcome::Queued
    );

    let applied = expect_applied(write_setting(
        &service,
        &ready,
        "presetEqualizerProfile",
        &string_json(&preset_name),
    ));
    assert_eq!(
        snapshot_curve(&applied).as_deref(),
        Some(preset_curve.as_slice()),
        "the factory preset is confirmed by the fresh state"
    );
    std::thread::sleep(Duration::from_millis(300));
    let settled = wait_settled(&service, |view| {
        view_curve(view).as_deref() == Some(preset_curve.as_slice())
    });
    assert_eq!(
        frames.with_command([0x03, 0x87]).len(),
        1,
        "the superseded live position never writes after the preset"
    );
    assert_eq!(
        view_curve(&settled).as_deref(),
        Some(preset_curve.as_slice())
    );
    let _ = service.close_session();
}

#[test]
fn a3949_offers_22_factory_presets_and_refuses_a_custom_or_split_pair_curve_before_a_frame() {
    let (service, frames) = open_recorded(VirtualA3949, model_target());
    let ready = wait_for_ready(&service);
    let preset_entry = catalog_entry(&ready, "presetEqualizerProfile")
        .expect("the A3949 reports its factory table");
    let Setting::PresetEqualizerProfileSelect {
        select, presets, ..
    } = &preset_entry.setting.0
    else {
        panic!("presetEqualizerProfile is a preset select");
    };
    assert_eq!(select.options.len(), 22, "22 factory profiles are offered");
    assert_eq!(presets.len(), 22, "each profile carries its own curve");
    let curve = snapshot_curve(snapshot_of(&ready)).expect("the A3949 reports its curve");
    let before = frames.count();
    assert_eq!(
        live_equalizer(&service, &ready, &curve),
        ModularLiveEqualizerOutcome::Rejected {
            reason: ModularRejection::UnavailableSetting,
        },
        "a custom A3949 curve is refused by the shared write rule"
    );
    assert_eq!(
        frames.count(),
        before,
        "the refused custom curve sends no frame"
    );

    // The captured fixture reports the earbuds disconnected from each other. The
    // shared availability rule then refuses both equalizer rows before a frame.
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| rewrite_a3954_state_frame(bytes, 1, 0));
    let (service, frames) = open_recorded(
        RewriteProvider {
            inner: VirtualA3949,
            rewrite,
        },
        model_target(),
    );
    let split = wait_for_ready(&service);
    assert!(
        catalog_entry(&split, "volumeAdjustments").is_none(),
        "the split pair reports no writable curve row"
    );
    let preset =
        catalog_entry(&split, "presetEqualizerProfile").expect("the preset row is still reported");
    assert_eq!(
        preset.availability,
        ClientSettingAvailability::Unavailable {
            reason: AvailabilityReason::RequiresBothEarbuds,
        }
    );
    let Setting::PresetEqualizerProfileSelect {
        select, presets, ..
    } = &preset.setting.0
    else {
        panic!("presetEqualizerProfile is a preset select");
    };
    let before = frames.count();
    assert_eq!(
        live_equalizer(&service, &split, &presets[0]),
        ModularLiveEqualizerOutcome::Rejected {
            reason: ModularRejection::UnsupportedSetting,
        },
        "a live curve has no admitted catalog row with the pair split"
    );
    assert_eq!(
        write_setting(
            &service,
            &split,
            "presetEqualizerProfile",
            &string_json(&select.options[0]),
        ),
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnavailableSetting,
        },
        "a factory preset of the split pair is refused before a frame"
    );
    assert_eq!(
        frames.count(),
        before,
        "the split pair refuses both equalizer paths without a frame"
    );
    let _ = service.close_session();
}

/// The captured A3909 state reports the earbuds disconnected from each other. Its
/// legacy driver has no TWS gate for the equalizer, so this test rewrites the
/// captured TWS status to a connected pair to reach the acknowledgement path the
/// shared catalog only admits when the pair is connected.
#[test]
fn a3909_acknowledges_a_custom_equalizer_curve_while_a_factory_preset_confirms_from_state() {
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| rewrite_a3954_state_frame(bytes, 1, 1));
    let (service, frames) = open_recorded(
        RewriteProvider {
            inner: VirtualA3909,
            rewrite,
        },
        model_target(),
    );
    let ready = wait_for_ready(&service);
    let Setting::Equalizer { setting, .. } = &catalog_entry(&ready, "volumeAdjustments")
        .expect("the A3909 reports its curve")
        .setting
        .0
    else {
        panic!("volumeAdjustments is an equalizer");
    };
    assert_eq!(setting.band_hz.len(), 8);
    assert_eq!(
        (setting.fraction_digits, setting.min, setting.max),
        (0, -12, 12),
        "the A3909 catalog publishes its whole-decibel scale, not tenths"
    );
    assert_eq!(
        catalog_entry(&ready, "volumeAdjustments")
            .expect("the A3909 reports its curve")
            .availability,
        ClientSettingAvailability::Available,
        "the connected pair admits the equalizer rows"
    );
    let before = frames.count();
    for (invalid, label) in [
        (
            vec![31i16, 0, 0, 0, 0, 0, 0, 0],
            "3.1 dB in the former tenths scale",
        ),
        (
            vec![134i16, 0, 0, 0, 0, 0, 0, 0],
            "13.4 dB in the former tenths scale",
        ),
    ] {
        assert_eq!(
            live_equalizer(&service, &ready, &invalid),
            ModularLiveEqualizerOutcome::Rejected {
                reason: ModularRejection::InvalidValue,
            },
            "{label} is outside the catalog's whole-decibel scale"
        );
        assert_eq!(
            write_setting(
                &service,
                &ready,
                "volumeAdjustments",
                &equalizer_json(&invalid),
            ),
            ModularWriteResult::Rejected {
                reason: ModularRejection::InvalidValue,
            },
            "{label} is refused before any command reaches the model"
        );
    }
    assert_eq!(
        frames.count(),
        before,
        "the out-of-scale values leave without a frame"
    );

    // The A3909's SoundcoreSignature preset (id 0) is the flat curve the state
    // reports, so the fresh read-back confirms the factory preset by its id.
    let applied = expect_applied(write_setting(
        &service,
        &ready,
        "presetEqualizerProfile",
        &string_json("SoundcoreSignature"),
    ));
    assert_eq!(
        snapshot_curve(&applied).as_deref(),
        Some([0i16; 8].as_slice()),
        "the factory preset is confirmed by a fresh state read-back"
    );
    assert_eq!(
        applied.equalizer.map(|curve| curve.preset_id),
        Some(0),
        "the read-back reports the preset id"
    );
    let after_preset = wait_settled(&service, |view| {
        view.revision > ready.revision && view_curve(view) == Some(vec![0i16; 8])
    });

    let custom = vec![-6i16, -3, 0, 3, 6, -1, 1, 2];
    let result = write_setting(
        &service,
        &after_preset,
        "volumeAdjustments",
        &equalizer_json(&custom),
    );
    let ModularWriteResult::Accepted { snapshot } = result else {
        panic!("the A3909 custom curve is acknowledged, never confirmed from state: {result:?}");
    };
    assert_ne!(
        snapshot_curve(&snapshot).as_deref(),
        Some(custom.as_slice()),
        "the acknowledged custom gains are not reported as a confirmed curve"
    );
    let writes = frames.with_command([0x02, 0x81]);
    assert_eq!(
        writes.len(),
        2,
        "the preset and the custom curve each wrote"
    );
    assert_eq!(
        writes[0].get(9..11),
        Some([0x00, 0x00].as_slice()),
        "the factory preset frame names the preset id"
    );
    assert_eq!(
        writes[1].get(9..11),
        Some([0xfe, 0xfe].as_slice()),
        "the custom curve frame carries the user preset marker"
    );
    let _ = service.close_session();
}

#[test]
fn a3116_offers_nine_whole_decibel_bands_and_refuses_other_shapes_before_a_frame() {
    let (service, frames) = open_recorded(VirtualA3116, model_target());
    let ready = wait_for_ready(&service);
    let entry = catalog_entry(&ready, "volumeAdjustments").expect("the A3116 reports its curve");
    let Setting::Equalizer {
        setting,
        value,
        read_only,
    } = &entry.setting.0
    else {
        panic!("volumeAdjustments is an equalizer");
    };
    assert_eq!(setting.band_hz.len(), 9, "the Motion+ exposes nine bands");
    assert_eq!(
        setting.fraction_digits, 0,
        "its legacy scale is whole decibels"
    );
    assert_eq!((setting.min, setting.max), (-6, 6));
    assert_eq!(value.len(), 9);
    assert!(!*read_only);

    let before = frames.count();
    assert_eq!(
        live_equalizer(&service, &ready, &[0i16; 8]),
        ModularLiveEqualizerOutcome::Rejected {
            reason: ModularRejection::InvalidValue,
        },
        "an eight-band vector is not the nine-band layout the catalog reported"
    );
    assert_eq!(
        live_equalizer(&service, &ready, &[7i16, 0, 0, 0, 0, 0, 0, 0, 0]),
        ModularLiveEqualizerOutcome::Rejected {
            reason: ModularRejection::InvalidValue,
        },
        "a gain past the reported whole-decibel bound is refused"
    );
    assert_eq!(
        frames.count(),
        before,
        "both invalid shapes are refused before a frame"
    );

    let requested = vec![1i16, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(
        live_equalizer(&service, &ready, &requested),
        ModularLiveEqualizerOutcome::Queued
    );
    let settled = wait_for(&service, |view| {
        view_curve(view).as_deref() == Some(requested.as_slice())
    });
    let eq = snapshot_of(&settled)
        .equalizer
        .as_ref()
        .expect("the confirmed snapshot reports the A3116 curve");
    assert_eq!(
        eq.gains_tenths,
        vec![10, 0, 0, 0, 0, 0, 0, 0, 0],
        "one whole decibel is the measured ten tenths while the catalog stays whole decibels"
    );
    let _ = service.close_session();
}

#[test]
fn a_custom_curve_survives_a_mode_change_on_a3954_and_a3062() {
    let curve = vec![30i16, -30, 60, 0, -60, 20, 0, -20];

    let (service, _) = open_a3954();
    let ready = wait_for_ready(&service);
    let applied = expect_applied(write_setting(
        &service,
        &ready,
        "volumeAdjustments",
        &equalizer_json(&curve),
    ));
    assert_eq!(snapshot_curve(&applied).as_deref(), Some(curve.as_slice()));
    let with_curve = wait_for(&service, |view| {
        view.revision > ready.revision && view_curve(view).as_deref() == Some(curve.as_slice())
    });
    let changed = expect_applied(write_setting(
        &service,
        &with_curve,
        "ambientSoundMode",
        &string_json("Normal"),
    ));
    assert_eq!(changed.mode, Some(super::types::ModularSoundMode::Normal));
    assert_eq!(
        snapshot_curve(&changed).as_deref(),
        Some(curve.as_slice()),
        "the A3954 mode change keeps the applied equalizer curve"
    );
    let _ = service.close_session();

    let (service, _) = open_a3062();
    let ready = wait_for_ready(&service);
    let applied = expect_applied(write_setting(
        &service,
        &ready,
        "volumeAdjustments",
        &equalizer_json(&curve),
    ));
    assert_eq!(snapshot_curve(&applied).as_deref(), Some(curve.as_slice()));
    let with_curve = wait_for(&service, |view| {
        view.revision > ready.revision && view_curve(view).as_deref() == Some(curve.as_slice())
    });
    let changed = expect_applied(write_setting(
        &service,
        &with_curve,
        "ambientSoundMode",
        &string_json("Transparency"),
    ));
    assert_eq!(
        changed.mode,
        Some(super::types::ModularSoundMode::Transparency)
    );
    assert_eq!(
        snapshot_curve(&changed).as_deref(),
        Some(curve.as_slice()),
        "the A3062 ambient switch keeps the applied equalizer curve"
    );
    let _ = service.close_session();
}

#[test]
fn a_lost_equalizer_confirmation_is_typed_and_a_reconnect_does_not_repeat_the_write() {
    let cut = Arc::new(AtomicBool::new(false));
    let (service, frames) = open_recorded(
        CutLinkAfterWrite {
            inner: VirtualA3062,
            command: [0x03, 0x87],
            cut: Arc::clone(&cut),
            error: TransportError::Disconnected,
        },
        model_target(),
    );
    let ready = wait_for_ready(&service);
    let before_curve = view_curve(&ready);
    let curve = vec![30i16, -30, 60, 0, -60, 20, 0, -20];
    let result = write_setting(
        &service,
        &ready,
        "volumeAdjustments",
        &equalizer_json(&curve),
    );
    assert!(
        matches!(result, ModularWriteResult::Failed { .. }),
        "a link lost after the write frame is not a confirmation: {result:?}"
    );
    assert_eq!(frames.with_command([0x03, 0x87]).len(), 1);
    let failed = wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    assert_eq!(
        match &failed.connection {
            ModularConnection::Failed {
                last_confirmed: Some(snapshot),
                ..
            } => snapshot_curve(snapshot),
            _ => None,
        },
        before_curve,
        "the failed revision retains the last confirmed curve"
    );

    // Retry is a new explicit session. It must not replay the interrupted write.
    let _ = service.close_session();
    let reopened_frames = SentFrames::default();
    service
        .open_with(
            RecordingProvider {
                inner: VirtualA3062,
                frames: reopened_frames.clone(),
            },
            model_target(),
        )
        .expect("the fresh session opens");
    let reopened = wait_for_ready(&service);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(
        reopened_frames.with_command([0x03, 0x87]).len(),
        0,
        "the reconnected session sends no equalizer write on its own"
    );
    assert_eq!(
        view_curve(&reopened),
        before_curve,
        "the reconnected session reports only its freshly read curve"
    );
    let _ = service.close_session();
}

#[test]
fn a_live_equalizer_requires_the_displayed_token_revision_and_a_well_formed_curve() {
    let (service, frames) = open_a3954();
    let ready = wait_for_ready(&service);
    let before = frames.count();
    let curve = vec![10i16; 8];
    let refused = |outcome: ModularLiveEqualizerOutcome, reason: ModularRejection| {
        assert_eq!(outcome, ModularLiveEqualizerOutcome::Rejected { reason });
    };
    refused(
        service
            .set_equalizer_live(
                ready.session_token,
                ready.revision + 1,
                equalizer_json(&curve),
            )
            .expect("a stale revision is a typed outcome"),
        ModularRejection::StaleRevision,
    );
    refused(
        service
            .set_equalizer_live(
                ready.session_token + 1,
                ready.revision,
                equalizer_json(&curve),
            )
            .expect("a stale token is a typed outcome"),
        ModularRejection::StaleSession,
    );
    refused(
        service
            .set_equalizer_live(ready.session_token, ready.revision, "{not json".to_owned())
            .expect("malformed JSON is a typed outcome"),
        ModularRejection::InvalidValue,
    );
    refused(
        service
            .set_equalizer_live(ready.session_token, ready.revision, bool_json(true))
            .expect("a wrong value type is a typed outcome"),
        ModularRejection::InvalidValue,
    );
    refused(
        service
            .set_equalizer_live(
                ready.session_token,
                ready.revision,
                equalizer_json(&[0i16; 7]),
            )
            .expect("a seven-band curve is a typed outcome"),
        ModularRejection::InvalidValue,
    );
    refused(
        service
            .set_equalizer_live(
                ready.session_token,
                ready.revision,
                equalizer_json(&[200i16; 8]),
            )
            .expect("an out-of-range curve is a typed outcome"),
        ModularRejection::InvalidValue,
    );
    assert_eq!(
        frames.count(),
        before,
        "every refused live curve leaves without sending a frame"
    );
    let _ = service.close_session();
    assert_eq!(
        service.set_equalizer_live(ready.session_token, ready.revision, equalizer_json(&curve)),
        Err(ModularServiceError::NotOpen),
        "an explicitly closed service has no session to publish to"
    );
}

#[test]
fn a_live_equalizer_before_the_first_confirmed_state_is_not_ready() {
    let (service, frames) = open_recorded(PendingProvider, virtual_a3954_target());
    let opening = wait_for(&service, |view| view.revision > 0);
    assert!(matches!(opening.connection, ModularConnection::Connecting));
    assert_selection_refused(&service, &frames, &opening, ModularRejection::NotReady);
    assert_eq!(
        service
            .set_equalizer_live(
                opening.session_token,
                opening.revision,
                equalizer_json(&[0i16; 8]),
            )
            .expect("an unconfirmed session is a typed outcome"),
        ModularLiveEqualizerOutcome::Rejected {
            reason: ModularRejection::NotReady,
        }
    );
    let _ = service.close_session();
}

#[test]
fn a3909_captured_disconnected_pair_refuses_both_equalizer_rows_before_a_frame() {
    let (service, frames) = open_recorded(VirtualA3909, model_target());
    let ready = wait_for_ready(&service);
    for id in ["volumeAdjustments", "presetEqualizerProfile"] {
        assert_eq!(
            catalog_entry(&ready, id)
                .expect("the captured A3909 reports the row")
                .availability,
            ClientSettingAvailability::Unavailable {
                reason: AvailabilityReason::RequiresBothEarbuds,
            },
            "{id} follows the shared one-earbud rule on the captured pair"
        );
    }
    let curve = snapshot_curve(snapshot_of(&ready)).expect("the captured A3909 reports its curve");
    let before = frames.count();
    assert_eq!(
        live_equalizer(&service, &ready, &curve),
        ModularLiveEqualizerOutcome::Rejected {
            reason: ModularRejection::UnavailableSetting,
        },
        "the captured disconnected pair refuses the live curve before a frame"
    );
    assert_eq!(
        write_setting(
            &service,
            &ready,
            "presetEqualizerProfile",
            &string_json("SoundcoreSignature"),
        ),
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnavailableSetting,
        },
        "the captured disconnected pair refuses the factory preset before a frame"
    );
    assert_eq!(
        frames.count(),
        before,
        "neither equalizer path sends a frame on the captured disconnected pair"
    );
    let _ = service.close_session();
}

#[test]
fn a3954_live_equalizer_and_equalizer_write_loss_do_not_replay_after_reconnect() {
    let service = ModularSessionService::new();
    let initial_curve;

    // Live equalizer: the accepted value reaches the wire, the link is cut before
    // any confirmation, and the failed revision retains the last confirmed curve.
    {
        let cut = Arc::new(AtomicBool::new(false));
        let frames = SentFrames::default();
        service
            .open_with(
                RecordingProvider {
                    inner: CutLinkAfterWrite {
                        inner: VirtualSoundcoreDevice,
                        command: [0x03, 0x87],
                        cut,
                        error: TransportError::Disconnected,
                    },
                    frames: frames.clone(),
                },
                virtual_a3954_target(),
            )
            .expect("the virtual A3954 opens");
        let ready = wait_for_ready(&service);
        initial_curve = view_curve(&ready);
        assert!(initial_curve.is_some(), "the A3954 reports its curve");
        let requested = vec![30i16, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(
            live_equalizer(&service, &ready, &requested),
            ModularLiveEqualizerOutcome::Queued
        );
        let failed = wait_for(&service, |view| {
            matches!(view.connection, ModularConnection::Failed { .. })
        });
        assert_eq!(
            frames.with_command([0x03, 0x87]).len(),
            1,
            "the live value reached the wire once before the link was cut"
        );
        assert_eq!(
            match &failed.connection {
                ModularConnection::Failed {
                    last_confirmed: Some(snapshot),
                    ..
                } => snapshot_curve(snapshot),
                _ => None,
            },
            initial_curve,
            "the interrupted live write is not published as a confirmed curve"
        );
        let _ = service.close_session();
    }

    // A fresh explicit session must not replay the old live value.
    {
        let frames = SentFrames::default();
        service
            .open_with(
                RecordingProvider {
                    inner: VirtualSoundcoreDevice,
                    frames: frames.clone(),
                },
                virtual_a3954_target(),
            )
            .expect("the virtual A3954 reconnects");
        let reopened = wait_for_ready(&service);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(
            frames.with_command([0x03, 0x87]).len(),
            0,
            "the reconnected session sends no pending live curve on its own"
        );
        assert_eq!(
            view_curve(&reopened),
            initial_curve,
            "the reconnected session reports only its freshly read curve"
        );
        let _ = service.close_session();
    }

    // A typed equalizer write whose confirmation is lost is a typed failure.
    {
        let cut = Arc::new(AtomicBool::new(false));
        let frames = SentFrames::default();
        service
            .open_with(
                RecordingProvider {
                    inner: CutLinkAfterWrite {
                        inner: VirtualSoundcoreDevice,
                        command: [0x03, 0x87],
                        cut,
                        error: TransportError::Disconnected,
                    },
                    frames: frames.clone(),
                },
                virtual_a3954_target(),
            )
            .expect("the virtual A3954 opens");
        let ready = wait_for_ready(&service);
        let requested = vec![30i16, 0, 0, 0, 0, 0, 0, 0];
        let result = write_setting(
            &service,
            &ready,
            "volumeAdjustments",
            &equalizer_json(&requested),
        );
        assert!(
            matches!(result, ModularWriteResult::Failed { .. }),
            "a link lost after the equalizer write frame is not a confirmation: {result:?}"
        );
        assert_eq!(
            frames.with_command([0x03, 0x87]).len(),
            1,
            "the typed write reached the wire once"
        );
        let failed = wait_for(&service, |view| {
            matches!(view.connection, ModularConnection::Failed { .. })
        });
        assert_eq!(
            match &failed.connection {
                ModularConnection::Failed {
                    last_confirmed: Some(snapshot),
                    ..
                } => snapshot_curve(snapshot),
                _ => None,
            },
            initial_curve,
            "the failed revision retains the last confirmed curve after the typed write loss"
        );
        let _ = service.close_session();
    }

    // Another explicit session after the lost typed write must not repeat it.
    {
        let frames = SentFrames::default();
        service
            .open_with(
                RecordingProvider {
                    inner: VirtualSoundcoreDevice,
                    frames: frames.clone(),
                },
                virtual_a3954_target(),
            )
            .expect("the virtual A3954 reconnects");
        let reopened = wait_for_ready(&service);
        std::thread::sleep(Duration::from_millis(250));
        assert_eq!(
            frames.with_command([0x03, 0x87]).len(),
            0,
            "the reconnected session sends no automatic equalizer write"
        );
        assert_eq!(view_curve(&reopened), initial_curve);
        let _ = service.close_session();
    }
}

/// The #427 rows of the shared catalog: buttons, gestures and the ordinary
/// headphone switches. The expected membership comes from the legacy Android
/// inventory (`docs/model-parity-1.2.json`) filtered to this ticket's rows,
/// plus the two documented state-backed extensions that the legacy inventory
/// does not contain (`voicePrompt` on A3116 and `gamingMode` on A3959); their
/// catalog rows and writes are checked separately below.
const BUTTON_AND_HEADPHONE_IDS: &[&str] = &[
    "ambientSoundPrompt",
    "autoPlayPause",
    "autoPowerOff",
    "autoPowerOffPrompt",
    "buttonsEnabled",
    "doublePress",
    "gamingMode",
    "leftDoublePress",
    "leftDoublePressDuringCall",
    "leftLongPress",
    "leftLongPressDuringCall",
    "leftSinglePress",
    "leftSlideDown",
    "leftSlideUp",
    "leftTriplePress",
    "limitHighVolume",
    "limitHighVolumeDbLimit",
    "limitHighVolumeRefreshRate",
    "listeningModePrompt",
    "lowBatteryPrompt",
    "noiseCancelingPrompt",
    "powerOnBatteryNotice",
    "pressSensitivity",
    "resetButtonsToDefault",
    "rightDoublePress",
    "rightDoublePressDuringCall",
    "rightLongPress",
    "rightLongPressDuringCall",
    "rightSinglePress",
    "rightSlideDown",
    "rightSlideUp",
    "rightTriplePress",
    "sideTone",
    "singlePress",
    "touchLock",
    "touchTone",
    "voicePrompt",
    "wearingDetection",
    "wearingTone",
];

const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];
const BUTTON_ENABLED_COMMAND: [u8; 2] = [0x04, 0x83];
const BUTTON_RESET_COMMAND: [u8; 2] = [0x04, 0x82];

fn button_and_headphone_rows(view: &ModularSessionView) -> Vec<String> {
    let mut ids = snapshot_of(view)
        .catalog
        .iter()
        .map(|entry| entry.setting_id.0.to_string())
        .filter(|id| BUTTON_AND_HEADPHONE_IDS.contains(&id.as_str()))
        .collect::<Vec<_>>();
    ids.sort();
    ids
}

fn assert_button_and_headphone_rows(
    provider: impl TransportProvider + 'static,
    target: ConnectTarget,
    model: &str,
    expected: &[&str],
) {
    let (service, _frames) = open_recorded(provider, target);
    let ready = wait_for_ready(&service);
    let actual = button_and_headphone_rows(&ready);
    let mut wanted = expected
        .iter()
        .map(|id| (*id).to_owned())
        .collect::<Vec<_>>();
    wanted.sort();
    assert_eq!(
        actual, wanted,
        "{model} must publish exactly the legacy button, gesture and headphone rows its confirmed state reports"
    );
    let _ = service.close_session();
}

/// Writes the six family enabled-flag bytes of the A3931/A3935 capture to
/// enabled, the state the legacy Android inventory was recorded from.
fn enable_a3931_family_buttons(bytes: &mut [u8]) {
    for index in 0..6 {
        rewrite_a3954_state_frame(bytes, 24 + 2 * index, 1);
    }
}

#[test]
fn button_and_headphone_rows_follow_the_confirmed_catalog_for_single_and_packed_models() {
    use openscl4_transport_mock::*;
    let m = model_target;
    assert_button_and_headphone_rows(VirtualA3004, m(), "A3004", &[]);
    assert_button_and_headphone_rows(VirtualA3005, m(), "A3005", &["autoPowerOff"]);
    assert_button_and_headphone_rows(VirtualA3027, m(), "A3027", &["wearingDetection"]);
    assert_button_and_headphone_rows(
        VirtualA3028::with_auto_power_off(),
        m(),
        "A3028",
        &["autoPowerOff"],
    );
    assert_button_and_headphone_rows(
        VirtualA3029::with_auto_power_off(),
        m(),
        "A3029",
        &["autoPowerOff"],
    );
    assert_button_and_headphone_rows(VirtualA3030, m(), "A3030", &["wearingDetection"]);
    assert_button_and_headphone_rows(VirtualA3031, m(), "A3031", &["autoPowerOff", "touchTone"]);
    assert_button_and_headphone_rows(VirtualA3033, m(), "A3033", &["wearingDetection"]);
    assert_button_and_headphone_rows(
        VirtualA3035,
        m(),
        "A3035",
        &[
            "autoPlayPause",
            "autoPowerOff",
            "doublePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "powerOnBatteryNotice",
            "singlePress",
            "voicePrompt",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3040,
        m(),
        "A3040",
        &[
            "autoPowerOff",
            "doublePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "singlePress",
            "voicePrompt",
        ],
    );
}

#[test]
fn button_and_headphone_rows_follow_the_confirmed_catalog_for_tws_families() {
    use openscl4_transport_mock::*;
    let m = model_target;
    assert_button_and_headphone_rows(
        VirtualA3062,
        m(),
        "A3062",
        &[
            "autoPowerOff",
            "doublePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "sideTone",
            "singlePress",
            "voicePrompt",
        ],
    );
    // The shared catalog also exposes A3116's confirmed voice prompt, which
    // is read and written through its measured targeted command.
    assert_button_and_headphone_rows(VirtualA3116, m(), "A3116", &["autoPowerOff", "voicePrompt"]);
    assert_button_and_headphone_rows(
        VirtualA3330,
        m(),
        "A3330",
        &[
            "buttonsEnabled",
            "leftDoublePress",
            "leftDoublePressDuringCall",
            "leftLongPress",
            "leftLongPressDuringCall",
            "leftTriplePress",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightDoublePressDuringCall",
            "rightLongPress",
            "rightLongPressDuringCall",
            "rightTriplePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3388,
        m(),
        "A3388",
        &[
            "buttonsEnabled",
            "leftDoublePress",
            "leftTriplePress",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightTriplePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3876,
        m(),
        "A3876",
        &[
            "autoPowerOff",
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "voicePrompt",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3909,
        m(),
        "A3909",
        &[
            "leftDoublePress",
            "leftLongPress",
            "rightDoublePress",
            "rightLongPress",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3926,
        m(),
        "A3926",
        &[
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3930,
        m(),
        "A3930",
        &[
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
        ],
    );
    let enabled = || -> Arc<RewriteFn> { Arc::new(enable_a3931_family_buttons) };
    assert_button_and_headphone_rows(
        RewriteProvider {
            inner: VirtualA3931,
            rewrite: enabled(),
        },
        m(),
        "A3931",
        &[
            "autoPowerOff",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        RewriteProvider {
            inner: VirtualA3935,
            rewrite: enabled(),
        },
        m(),
        "A3935",
        &[
            "autoPowerOff",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
        ],
    );
}

#[test]
fn button_and_headphone_rows_follow_the_confirmed_catalog_for_richer_families() {
    use openscl4_transport_mock::*;
    let m = model_target;
    assert_button_and_headphone_rows(
        VirtualA3933,
        m(),
        "A3933",
        &[
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "wearingDetection",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3936,
        m(),
        "A3936",
        &[
            "autoPowerOff",
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3939,
        m(),
        "A3939",
        &[
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "wearingDetection",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3944,
        m(),
        "A3944",
        &[
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3945,
        m(),
        "A3945",
        &[
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "wearingDetection",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3947,
        m(),
        "A3947",
        &[
            "autoPlayPause",
            "autoPowerOff",
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "touchLock",
            "touchTone",
            "wearingTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3948,
        m(),
        "A3948",
        &[
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3949,
        m(),
        "A3949",
        &[
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3951,
        m(),
        "A3951",
        &[
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "wearingDetection",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3952,
        m(),
        "A3952",
        &[
            "autoPowerOff",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
            "wearingDetection",
            "wearingTone",
        ],
    );
}

#[test]
fn button_and_headphone_rows_follow_the_confirmed_catalog_for_remaining_models() {
    use openscl4_transport_mock::*;
    let m = model_target;
    assert_button_and_headphone_rows(
        VirtualA3953,
        m(),
        "A3953",
        &[
            "ambientSoundPrompt",
            "autoPowerOff",
            "leftDoublePress",
            "leftSinglePress",
            "leftTriplePress",
            "lowBatteryPrompt",
            "pressSensitivity",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightSinglePress",
            "rightTriplePress",
            "wearingDetection",
            "wearingTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualSoundcoreDevice,
        m(),
        "A3954",
        &[
            "autoPowerOff",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftSlideDown",
            "leftSlideUp",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightSlideDown",
            "rightSlideUp",
            "rightTriplePress",
            "wearingDetection",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3955,
        m(),
        "A3955",
        &[
            "autoPowerOff",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3957,
        m(),
        "A3957",
        &[
            "autoPowerOff",
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "touchTone",
            "wearingDetection",
            "wearingTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3959,
        m(),
        "A3959",
        &[
            "autoPowerOff",
            "gamingMode",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualA3968,
        m(),
        "A3968",
        &[
            "autoPowerOff",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualD1101,
        m(),
        "D1101",
        &[
            "autoPowerOff",
            "buttonsEnabled",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "lowBatteryPrompt",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
        ],
    );
    let d1202_target = || m().with_service(openscl4_models::D1202_SERVICE_ID);
    assert_button_and_headphone_rows(
        VirtualD1202,
        d1202_target(),
        "D1202",
        &[
            "autoPowerOff",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "touchTone",
        ],
    );
    let d1202c_target = || m().with_service(openscl4_models::D1202C_SERVICE_ID);
    assert_button_and_headphone_rows(
        VirtualD1202C,
        d1202c_target(),
        "D1202C",
        &[
            "autoPowerOff",
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "leftTriplePress",
            "limitHighVolume",
            "limitHighVolumeDbLimit",
            "limitHighVolumeRefreshRate",
            "lowBatteryPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
            "rightTriplePress",
            "touchTone",
        ],
    );
    assert_button_and_headphone_rows(
        VirtualD1301,
        m(),
        "D1301",
        &[
            "autoPowerOffPrompt",
            "buttonsEnabled",
            "leftDoublePress",
            "leftTriplePress",
            "listeningModePrompt",
            "lowBatteryPrompt",
            "noiseCancelingPrompt",
            "resetButtonsToDefault",
            "rightDoublePress",
            "rightTriplePress",
        ],
    );
}

#[test]
fn disabled_buttons_hide_their_actions_while_the_other_confirmed_controls_stay() {
    use openscl4_transport_mock::*;
    fn check(provider: impl TransportProvider + 'static, code: &str) {
        let (service, frames) = open_recorded(provider, model_target());
        let ready = wait_for_ready(&service);
        for id in [
            "leftDoublePress",
            "leftLongPress",
            "leftSinglePress",
            "rightDoublePress",
            "rightLongPress",
            "rightSinglePress",
        ] {
            assert!(
                catalog_entry(&ready, id).is_none(),
                "{code} reports this button disabled, so the legacy screen does not offer {id}"
            );
        }
        for id in ["autoPowerOff", "resetButtonsToDefault", "touchTone"] {
            assert!(
                catalog_entry(&ready, id).is_some(),
                "{code} still reports {id} beside the disabled buttons"
            );
        }
        let before = frames.count();
        let result = write_setting(
            &service,
            &ready,
            "leftSinglePress",
            &string_json("NextSong"),
        );
        assert_eq!(
            result,
            ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            },
            "{code} refuses a hidden disabled button before a frame"
        );
        assert_eq!(frames.count(), before);
        let _ = service.close_session();
    }
    check(VirtualA3931, "A3931");
    check(VirtualA3935, "A3935");
}

#[test]
fn unknown_tws_hides_button_rows_and_refuses_before_any_frame() {
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| rewrite_a3954_state_frame(bytes, 1, 2));
    let provider = RewriteProvider {
        inner: VirtualSoundcoreDevice,
        rewrite,
    };
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    for id in [
        "leftSinglePress",
        "leftDoublePress",
        "leftLongPress",
        "leftTriplePress",
        "leftSlideUp",
        "leftSlideDown",
        "rightSinglePress",
        "rightDoublePress",
        "rightLongPress",
        "rightTriplePress",
        "rightSlideUp",
        "rightSlideDown",
    ] {
        assert!(
            catalog_entry(&ready, id).is_none(),
            "an unconfirmed TWS byte cannot offer the {id} action"
        );
    }
    assert!(catalog_entry(&ready, "resetButtonsToDefault").is_some());
    let before = frames.count();
    let result = write_setting(
        &service,
        &ready,
        "leftSinglePress",
        &string_json("NextSong"),
    );
    assert_eq!(
        result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting,
        }
    );
    assert_eq!(frames.count(), before, "no button frame is sent");
    let _ = service.close_session();
}

fn changed_optional_value(setting: &Setting) -> String {
    let Setting::OptionalSelect { setting, value } = setting else {
        panic!("expected an optional button action, got {setting:?}");
    };
    setting
        .options
        .iter()
        .find(|option| Some(option.as_ref()) != value.as_deref())
        .expect("the button offers another action")
        .to_string()
}

#[test]
fn a3945_enables_a_disabled_button_with_the_two_frame_operation() {
    use openscl4_transport_mock::VirtualA3945;

    let (service, frames) = open_recorded(VirtualA3945, model_target());
    let ready = wait_for_ready(&service);
    let entry =
        catalog_entry(&ready, "leftDoublePress").expect("the disabled gesture stays visible");
    let Setting::OptionalSelect { value, .. } = &entry.setting.0 else {
        panic!("the gesture is an optional select");
    };
    assert_eq!(
        *value, None,
        "the measured A3945 starts with left double press disabled"
    );
    let requested = changed_optional_value(&entry.setting.0);
    // A3945's legacy table offers id 3 (NextSong) for this gesture. The test
    // changes to a known different action and checks both frames and read-back.
    let result = write_setting(
        &service,
        &ready,
        "leftDoublePress",
        &string_json("NextSong"),
    );
    let snapshot = expect_applied(result);
    let applied = snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "leftDoublePress")
        .expect("the enabled gesture is still reported");
    let Setting::OptionalSelect { value, .. } = &applied.setting.0 else {
        panic!("the gesture remains an optional select");
    };
    assert_eq!(value.as_deref(), Some("NextSong"));
    assert_ne!(requested, "NextSong");
    assert_eq!(
        frames.bodies(BUTTON_CONFIGURATION_COMMAND),
        vec![vec![0, 0, 3]],
        "the action frame addresses the measured left double press wire id"
    );
    assert_eq!(
        frames.bodies(BUTTON_ENABLED_COMMAND),
        vec![vec![0, 0, 1]],
        "the second frame enables the disabled button in the confirmed layout"
    );
    let _ = service.close_session();
}

#[test]
fn an_unknown_button_action_hides_only_that_button_and_the_neighbour_stays_writable() {
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| {
        rewrite_a3954_state_frame(bytes, openscl4_models::A3954_BUTTONS_MAIN.start, 0x69);
    });
    let provider = RewriteProvider {
        inner: VirtualSoundcoreDevice,
        rewrite,
    };
    let (service, frames) = open_recorded(provider, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    assert!(
        catalog_entry(&ready, "leftSinglePress").is_none(),
        "an unrecognized action id makes only that button unavailable"
    );
    let entry = catalog_entry(&ready, "leftDoublePress").expect("the neighbouring button stays");
    let requested = changed_optional_value(&entry.setting.0);
    let snapshot = match write_setting(
        &service,
        &ready,
        "leftDoublePress",
        &string_json(&requested),
    ) {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("the untouched neighbouring button is writable: {other:?}"),
    };
    let applied = snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "leftDoublePress")
        .expect("the changed gesture is reported");
    let Setting::OptionalSelect { value, .. } = &applied.setting.0 else {
        panic!("the gesture remains an optional select");
    };
    assert_eq!(value.as_deref(), Some(requested.as_str()));
    assert!(
        !snapshot
            .catalog
            .iter()
            .any(|entry| entry.setting_id.0.to_string() == "leftSinglePress"),
        "the unrecognized neighbour stays absent instead of being rewritten as a known action"
    );
    assert_eq!(
        frames.bodies(BUTTON_CONFIGURATION_COMMAND).len(),
        1,
        "writing the neighbour sends one action frame only"
    );
    let request = &frames.bodies(BUTTON_CONFIGURATION_COMMAND)[0];
    assert_eq!(
        request[..2],
        [0, 0],
        "the frame addresses left double press"
    );
    assert_eq!(request.len(), 3);
    let _ = service.close_session();
}

#[test]
fn a3954_gesture_write_reaches_the_family_command_and_restores_the_original_action() {
    let (service, frames) = open_recorded(VirtualSoundcoreDevice, virtual_a3954_target());
    let ready = wait_for_ready(&service);
    let entry = catalog_entry(&ready, "leftSinglePress").expect("A3954 reports left single press");
    let Setting::OptionalSelect { value, .. } = &entry.setting.0 else {
        panic!("the gesture is an optional select");
    };
    let original = value.clone().expect("the gesture has a confirmed action");
    let requested = changed_optional_value(&entry.setting.0);
    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "leftSinglePress",
        &string_json(&requested),
    ));
    let changed_entry = changed
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "leftSinglePress")
        .unwrap();
    let Setting::OptionalSelect { value, .. } = &changed_entry.setting.0 else {
        unreachable!()
    };
    assert_eq!(value.as_deref(), Some(requested.as_str()));
    let fresh = wait_for(&service, |view| {
        view.revision > ready.revision
            && catalog_entry(view, "leftSinglePress").is_some_and(|entry| {
                matches!(
                    &entry.setting.0,
                    Setting::OptionalSelect { value, .. } if value.as_deref() == Some(requested.as_str())
                )
            })
    });
    let restored = expect_applied(write_setting(
        &service,
        &fresh,
        "leftSinglePress",
        &string_json(&original),
    ));
    let restored_entry = restored
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "leftSinglePress")
        .unwrap();
    let Setting::OptionalSelect { value, .. } = &restored_entry.setting.0 else {
        unreachable!()
    };
    assert_eq!(value.as_deref(), Some(original.as_ref()));
    assert_eq!(
        frames.bodies(BUTTON_CONFIGURATION_COMMAND).len(),
        2,
        "each explicit gesture write sends one action frame; no automatic repeat is added"
    );
    let _ = service.close_session();
}

fn applied_and_settled(
    service: &ModularSessionService,
    view: &mut ModularSessionView,
    setting_id: &str,
    value_json: &str,
) -> ModularSnapshot {
    let previous_revision = view.revision;
    let snapshot = expect_applied(write_setting(service, view, setting_id, value_json));
    *view = wait_settled(service, |next| next.revision > previous_revision);
    snapshot
}

fn optional_select_value<'a>(snapshot: &'a ModularSnapshot, id: &str) -> Option<&'a str> {
    match &snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == id)
        .unwrap_or_else(|| panic!("{id} is reported"))
        .setting
        .0
    {
        Setting::OptionalSelect { value, .. } => value.as_deref(),
        other => panic!("{id} is an optional select: {other:?}"),
    }
}

fn toggle_value(snapshot: &ModularSnapshot, id: &str) -> bool {
    match &snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == id)
        .unwrap_or_else(|| panic!("{id} is reported"))
        .setting
        .0
    {
        Setting::Toggle { value } => *value,
        other => panic!("{id} is a toggle: {other:?}"),
    }
}

fn select_value(snapshot: &ModularSnapshot, id: &str) -> String {
    match &snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == id)
        .unwrap_or_else(|| panic!("{id} is reported"))
        .setting
        .0
    {
        Setting::Select { value, .. } => value.to_string(),
        other => panic!("{id} is a select: {other:?}"),
    }
}

fn information_value(snapshot: &ModularSnapshot, id: &str) -> String {
    match &snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == id)
        .unwrap_or_else(|| panic!("{id} is reported"))
        .setting
        .0
    {
        Setting::Information { value, .. } => value.clone(),
        other => panic!("{id} is information: {other:?}"),
    }
}

#[test]
fn ordinary_headphone_switches_and_prompts_write_through_the_catalog() {
    let (service, _frames) = open_a3062();
    let mut view = wait_for_ready(&service);
    let mut snapshot =
        applied_and_settled(&service, &mut view, "doublePress", &string_json("BassUp"));
    assert_eq!(
        optional_select_value(&snapshot, "doublePress"),
        Some("BassUp")
    );
    snapshot = applied_and_settled(
        &service,
        &mut view,
        "doublePress",
        "{\"type\":\"optionalString\",\"value\":null}",
    );
    assert_eq!(
        optional_select_value(&snapshot, "doublePress"),
        None,
        "double press keeps None distinct from a BassUp selection"
    );
    snapshot = applied_and_settled(&service, &mut view, "limitHighVolume", &bool_json(true));
    assert!(toggle_value(&snapshot, "limitHighVolume"));
    snapshot = applied_and_settled(&service, &mut view, "limitHighVolumeDbLimit", &i32_json(90));
    assert!(matches!(
        snapshot
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == "limitHighVolumeDbLimit")
            .map(|entry| &entry.setting.0),
        Some(Setting::I32Range { value: 90, .. })
    ));
    snapshot = applied_and_settled(
        &service,
        &mut view,
        "limitHighVolumeRefreshRate",
        &string_json("1m"),
    );
    assert!(matches!(
        snapshot
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == "limitHighVolumeRefreshRate")
            .map(|entry| &entry.setting.0),
        Some(Setting::Select { value, .. }) if value.as_ref() == "1m"
    ));
    for id in ["voicePrompt", "lowBatteryPrompt", "sideTone"] {
        snapshot = applied_and_settled(&service, &mut view, id, &bool_json(false));
        assert!(!toggle_value(&snapshot, id), "{id} accepted the disable");
    }
    snapshot = applied_and_settled(&service, &mut view, "autoPowerOff", &string_json("30m"));
    assert!(matches!(
        snapshot
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == "autoPowerOff")
            .map(|entry| &entry.setting.0),
        Some(Setting::Select { value, .. }) if value.as_ref() == "30m"
    ));
    let _ = service.close_session();
}

#[test]
fn paired_and_dual_buttons_ordinary_controls_write_through_the_catalog() {
    // A3330: inverted buttons-enabled flag, second call-button table, ordinary
    // prompt/touch-tone toggles and the explicit reset.
    let (service, _frames) = open_recorded(openscl4_transport_mock::VirtualA3330, model_target());
    let mut view = wait_for_ready(&service);
    let snapshot = applied_and_settled(&service, &mut view, "buttonsEnabled", &bool_json(false));
    assert!(!toggle_value(&snapshot, "buttonsEnabled"));
    let snapshot = applied_and_settled(
        &service,
        &mut view,
        "leftDoublePress",
        &string_json("PlayPause"),
    );
    assert_eq!(
        optional_select_value(&snapshot, "leftDoublePress"),
        Some("PlayPause")
    );
    let snapshot = applied_and_settled(
        &service,
        &mut view,
        "leftDoublePressDuringCall",
        &string_json("AnswerCall"),
    );
    assert_eq!(
        optional_select_value(&snapshot, "leftDoublePressDuringCall"),
        Some("AnswerCall")
    );
    let snapshot = applied_and_settled(&service, &mut view, "lowBatteryPrompt", &bool_json(false));
    assert!(!toggle_value(&snapshot, "lowBatteryPrompt"));
    let snapshot = applied_and_settled(&service, &mut view, "touchTone", &bool_json(false));
    assert!(!toggle_value(&snapshot, "touchTone"));
    let reset = write_setting(&service, &view, "resetButtonsToDefault", &bool_json(true));
    assert!(matches!(reset, ModularWriteResult::Accepted { .. }));
    let _ = service.close_session();

    // A3936: dual-button action, gaming mode, touch tone and auto power off.
    let (service, _frames) = open_recorded(openscl4_transport_mock::VirtualA3936, model_target());
    let mut view = wait_for_ready(&service);
    let entry = catalog_entry(&view, "leftSinglePress").expect("the dual button is reported");
    let requested = changed_optional_value(&entry.setting.0);
    let snapshot = applied_and_settled(
        &service,
        &mut view,
        "leftSinglePress",
        &string_json(&requested),
    );
    assert_eq!(
        optional_select_value(&snapshot, "leftSinglePress"),
        Some(requested.as_str())
    );
    let snapshot = applied_and_settled(&service, &mut view, "gamingMode", &bool_json(true));
    assert!(toggle_value(&snapshot, "gamingMode"));
    let snapshot = applied_and_settled(&service, &mut view, "touchTone", &bool_json(false));
    assert!(!toggle_value(&snapshot, "touchTone"));
    let snapshot = applied_and_settled(&service, &mut view, "autoPowerOff", &string_json("60m"));
    assert!(matches!(
        snapshot
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == "autoPowerOff")
            .map(|entry| &entry.setting.0),
        Some(Setting::Select { value, .. }) if value.as_ref() == "60m"
    ));
    let _ = service.close_session();
}

#[test]
fn state_backed_extensions_beyond_the_legacy_android_inventory_are_writable() {
    // The A3116 voice prompt is read and written through its targeted command;
    // the legacy Android demo inventory does not list it. The A3959 gaming mode
    // (firmware >= 1.60) is likewise a state-backed row beyond that inventory.
    let (service, _frames) = open_recorded(openscl4_transport_mock::VirtualA3116, model_target());
    let mut view = wait_for_ready(&service);
    let initial = toggle_value(snapshot_of(&view), "voicePrompt");
    let snapshot = applied_and_settled(&service, &mut view, "voicePrompt", &bool_json(!initial));
    assert_eq!(toggle_value(&snapshot, "voicePrompt"), !initial);
    let _ = service.close_session();

    let (service, _frames) = open_recorded(openscl4_transport_mock::VirtualA3959, model_target());
    let mut view = wait_for_ready(&service);
    let initial = toggle_value(snapshot_of(&view), "gamingMode");
    let snapshot = applied_and_settled(&service, &mut view, "gamingMode", &bool_json(!initial));
    assert_eq!(toggle_value(&snapshot, "gamingMode"), !initial);
    let _ = service.close_session();
}

#[test]
fn d1301_buttons_enabled_prompts_and_reset_write_through_the_adapter() {
    let (service, _frames) = open_recorded(openscl4_transport_mock::VirtualD1301, model_target());
    let mut view = wait_for_ready(&service);
    let initial = toggle_value(snapshot_of(&view), "buttonsEnabled");
    let snapshot = applied_and_settled(&service, &mut view, "buttonsEnabled", &bool_json(!initial));
    assert_eq!(toggle_value(&snapshot, "buttonsEnabled"), !initial);
    for id in [
        "lowBatteryPrompt",
        "autoPowerOffPrompt",
        "listeningModePrompt",
        "noiseCancelingPrompt",
    ] {
        let initial = toggle_value(snapshot_of(&view), id);
        let snapshot = applied_and_settled(&service, &mut view, id, &bool_json(!initial));
        assert_eq!(toggle_value(&snapshot, id), !initial, "{id}");
    }
    let reset = write_setting(&service, &view, "resetButtonsToDefault", &bool_json(true));
    assert!(
        matches!(reset, ModularWriteResult::Accepted { .. }),
        "the D1301 reset is acknowledged without a confirmed new button state: {reset:?}"
    );
    let _ = service.close_session();
}

fn rewrite_a3949_connection(bytes: &mut [u8], tws: u8, host: u8) {
    rewrite_a3954_state_frame(bytes, 1, tws);
    rewrite_a3954_state_frame(bytes, 0, host);
}

#[test]
fn a3949_one_earbud_uses_the_present_host_side_and_refuses_the_absent_side_before_a_frame() {
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| rewrite_a3949_connection(bytes, 0, 1));
    let (service, frames) = open_recorded(
        RewriteProvider {
            inner: VirtualA3949,
            rewrite,
        },
        model_target(),
    );
    let ready = wait_for_ready(&service);
    let info = |id: &str| match &catalog_entry(&ready, id)
        .expect("information row")
        .setting
        .0
    {
        Setting::Information { value, .. } => value.clone(),
        other => panic!("{id} is information: {other:?}"),
    };
    assert_eq!(info("twsStatus"), "Disconnected");
    assert_eq!(info("hostDevice"), "Right");
    for id in ["leftSinglePress", "leftDoublePress", "leftLongPress"] {
        assert!(
            catalog_entry(&ready, id).is_none(),
            "the absent A3949 side is omitted from the shared catalog: {id}"
        );
        assert!(
            catalog_entry(&ready, &id.replacen("left", "right", 1)).is_some(),
            "the present A3949 side stays visible beside {id}"
        );
    }
    let before = frames.bodies(BUTTON_CONFIGURATION_COMMAND).len();
    let entry =
        catalog_entry(&ready, "rightSinglePress").expect("the present side reports its gesture");
    let Setting::OptionalSelect { value, .. } = &entry.setting.0 else {
        panic!("the gesture is an optional select");
    };
    assert_eq!(*value, None, "the measured A3949 single press is disabled");
    let applied = write_setting(
        &service,
        &ready,
        "rightSinglePress",
        &string_json("PreviousSong"),
    );
    let snapshot = expect_applied(applied);
    let right = snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "rightSinglePress")
        .unwrap();
    let Setting::OptionalSelect { value, .. } = &right.setting.0 else {
        unreachable!()
    };
    assert_eq!(value.as_deref(), Some("PreviousSong"));
    let written = frames.bodies(BUTTON_CONFIGURATION_COMMAND);
    assert_eq!(written.len(), before + 1);
    assert_eq!(
        written.last().unwrap(),
        &vec![1, 2, 0x2f],
        "the present right side writes the high TWS nibble and keeps the low neighbour sentinel"
    );

    let changed = wait_for(&service, |view| {
        view.revision > ready.revision
            && catalog_entry(view, "rightSinglePress").is_some_and(|entry| {
                matches!(&entry.setting.0, Setting::OptionalSelect { value, .. } if value.as_deref() == Some("PreviousSong"))
            })
    });
    let before_absent = frames.bodies(BUTTON_CONFIGURATION_COMMAND).len();
    let absent = write_setting(
        &service,
        &changed,
        "leftSinglePress",
        &string_json("NextSong"),
    );
    assert!(
        matches!(
            absent,
            ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting
            }
        ),
        "the omitted side of a one-earbud A3949 is not a catalog setting: {absent:?}"
    );
    assert_eq!(
        frames.bodies(BUTTON_CONFIGURATION_COMMAND).len(),
        before_absent,
        "the absent side cannot send a button frame"
    );
    let _ = service.close_session();
}

#[test]
fn a3949_one_earbud_refuses_a_host_side_change_on_the_fresh_read_before_a_frame() {
    let host_changed = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&host_changed);
    let rewrite: Arc<RewriteFn> = Arc::new(move |bytes| {
        let host = u8::from(flag.load(Ordering::SeqCst));
        rewrite_a3949_connection(bytes, 0, host);
    });
    let (service, frames) = open_recorded(
        RewriteProvider {
            inner: VirtualA3949,
            rewrite,
        },
        model_target(),
    );
    let ready = wait_for_ready(&service);
    let host =
        |view: &ModularSessionView| match &catalog_entry(view, "hostDevice").unwrap().setting.0 {
            Setting::Information { value, .. } => value.clone(),
            other => panic!("hostDevice is information: {other:?}"),
        };
    assert_eq!(host(&ready), "Left");
    assert!(catalog_entry(&ready, "leftSinglePress").is_some());
    assert!(catalog_entry(&ready, "rightSinglePress").is_none());
    let before = frames.bodies(BUTTON_CONFIGURATION_COMMAND).len();
    // The displayed snapshot belongs to host Left; the fresh pre-read before
    // the write now reports host Right.
    host_changed.store(true, Ordering::SeqCst);
    let result = write_setting(
        &service,
        &ready,
        "leftSinglePress",
        &string_json("NextSong"),
    );
    assert!(
        matches!(
            result,
            ModularWriteResult::Failed {
                failure: ModularCommandFailure::Rejected {
                    reason: ModularRejection::UnavailableSetting
                }
            }
        ),
        "a host change before the write must be a typed refusal: {result:?}"
    );
    std::thread::sleep(Duration::from_millis(120));
    assert_eq!(
        frames.bodies(BUTTON_CONFIGURATION_COMMAND).len(),
        before,
        "the changed host refuses before any action frame"
    );
    let _ = service.close_session();
}

#[test]
fn a3949_unknown_host_refuses_a_button_action_before_a_frame() {
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| rewrite_a3949_connection(bytes, 0, 0xff));
    let (service, frames) = open_recorded(
        RewriteProvider {
            inner: VirtualA3949,
            rewrite,
        },
        model_target(),
    );
    let ready = wait_for_ready(&service);
    assert!(
        catalog_entry(&ready, "hostDevice").is_none(),
        "an unconfirmed host byte is not published as a side"
    );
    for id in [
        "leftSinglePress",
        "rightSinglePress",
        "leftDoublePress",
        "rightDoublePress",
        "leftLongPress",
        "rightLongPress",
    ] {
        assert!(
            catalog_entry(&ready, id).is_none(),
            "an A3949 with no confirmed host admits no side gesture: {id}"
        );
    }
    assert!(
        catalog_entry(&ready, "resetButtonsToDefault").is_some(),
        "the non-side reset row remains available"
    );
    let before = frames.count();
    let result = write_setting(
        &service,
        &ready,
        "rightSinglePress",
        &string_json("PreviousSong"),
    );
    assert!(
        matches!(
            result,
            ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting
            }
        ),
        "the omitted A3949 gesture is refused as an unsupported catalog setting: {result:?}"
    );
    assert_eq!(
        frames.count(),
        before,
        "no frame is sent for an unknown host"
    );
    let _ = service.close_session();
}

#[test]
fn non_a3949_one_earbud_without_a_host_keeps_both_sides_and_accepts_writes() {
    // Only the A3949 ties its one-earbud button side to the host. On the A3954
    // a one-earbud state with host Right, or with an unconfirmed host byte,
    // keeps both sides available and the session accepts writes on either side.
    for (host_byte, expected_host) in [(1u8, Some("Right")), (0xff, None)] {
        let rewrite: Arc<RewriteFn> = Arc::new(move |bytes| {
            rewrite_a3954_state_frame(bytes, 0, host_byte);
            rewrite_a3954_state_frame(bytes, 1, 0);
        });
        let provider = RewriteProvider {
            inner: VirtualSoundcoreDevice,
            rewrite,
        };
        let (service, frames) = open_recorded(provider, virtual_a3954_target());
        let ready = wait_for_ready(&service);
        let tws = match &catalog_entry(&ready, "twsStatus")
            .expect("the TWS row")
            .setting
            .0
        {
            Setting::Information { value, .. } => value.clone(),
            other => panic!("the TWS row is information: {other:?}"),
        };
        assert_eq!(tws, "Disconnected");
        let host = catalog_entry(&ready, "hostDevice").map(|entry| match &entry.setting.0 {
            Setting::Information { value, .. } => value.clone(),
            other => panic!("the host row is information: {other:?}"),
        });
        assert_eq!(host.as_deref(), expected_host, "host byte {host_byte:#x}");
        for id in ["leftSinglePress", "rightSinglePress"] {
            let entry =
                catalog_entry(&ready, id).unwrap_or_else(|| panic!("{id} stays in the catalog"));
            assert_eq!(entry.availability, ClientSettingAvailability::Available);
        }

        let left = catalog_entry(&ready, "leftSinglePress").unwrap();
        let left_action = changed_optional_value(&left.setting.0);
        let applied_left = expect_applied(write_setting(
            &service,
            &ready,
            "leftSinglePress",
            &string_json(&left_action),
        ));
        assert_eq!(
            optional_select_value(&applied_left, "leftSinglePress"),
            Some(left_action.as_str())
        );
        let left_view = wait_settled(&service, |view| {
            view.revision > ready.revision
                && optional_select_value(snapshot_of(view), "leftSinglePress")
                    == Some(left_action.as_str())
        });

        let right = catalog_entry(&left_view, "rightSinglePress").unwrap();
        let right_action = changed_optional_value(&right.setting.0);
        let applied_right = expect_applied(write_setting(
            &service,
            &left_view,
            "rightSinglePress",
            &string_json(&right_action),
        ));
        assert_eq!(
            optional_select_value(&applied_right, "rightSinglePress"),
            Some(right_action.as_str())
        );
        assert_eq!(
            frames.bodies(BUTTON_CONFIGURATION_COMMAND).len(),
            2,
            "both sides of a one-earbud non-A3949 state reach the family command (host {host_byte:#x})"
        );
        let _ = service.close_session();
    }
}

#[test]
fn a_reset_ack_then_closed_read_back_send_is_confirmation_interrupted_without_repeat() {
    let cut = Arc::new(AtomicBool::new(false));
    let provider = CutLinkAfterWrite {
        inner: VirtualA3949,
        command: BUTTON_RESET_COMMAND,
        cut: Arc::clone(&cut),
        error: TransportError::Closed,
    };
    let (service, frames) = open_recorded(provider, model_target());
    let ready = wait_for_ready(&service);
    let result = write_setting(&service, &ready, "resetButtonsToDefault", &bool_json(true));
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::ConfirmationInterrupted {
                failure: ModularSessionFailure::Transport {
                    stage: ModularIoStage::Send,
                    failure: ModularTransportFailure::Closed,
                },
            },
        },
        "the reset ACK was received but the following read-back send failed with Closed, so the reset stays unconfirmed as ConfirmationInterrupted with the exact Send/Closed cause rather than Accepted or the old Disconnected-or-interrupted alternative: {result:?}"
    );
    assert_eq!(
        frames.bodies(BUTTON_RESET_COMMAND),
        vec![Vec::<u8>::new()],
        "the reset was sent once explicitly and never retried automatically"
    );
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(
        frames.bodies(BUTTON_RESET_COMMAND).len(),
        1,
        "the failed reset stays failed without an automatic repeat"
    );
    let failed = wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    let ModularConnection::Failed {
        last_confirmed: Some(snapshot),
        ..
    } = failed.connection
    else {
        panic!("the last confirmed snapshot stays after the interrupted read-back");
    };
    assert!(
        snapshot
            .catalog
            .iter()
            .any(|entry| entry.setting_id.0.to_string() == "resetButtonsToDefault")
    );
    let _ = service.close_session();
}

#[test]
fn a3954_spatial_profile_change_while_disabled_uses_a_fresh_intermediate_read() {
    // Make the first confirmed state report spatial audio disabled while
    // keeping its other measured fields (including a valid profile) intact.
    let rewritten = Arc::new(AtomicBool::new(false));
    let first = Arc::clone(&rewritten);
    let rewrite: Arc<RewriteFn> = Arc::new(move |bytes| {
        if bytes.get(5..7) == Some([0x01, 0x01].as_slice()) && !first.swap(true, Ordering::SeqCst) {
            rewrite_a3954_state_frame(bytes, 148, 0);
        }
    });
    let (service, frames) = open_recorded(
        RewriteProvider {
            inner: VirtualSoundcoreDevice,
            rewrite,
        },
        virtual_a3954_target(),
    );
    let ready = wait_for_ready(&service);
    let spatial = catalog_entry(&ready, "spatialAudio").expect("the A3954 reports spatial audio");
    assert_eq!(spatial.setting.0, Setting::Toggle { value: false });

    let profile = catalog_entry(&ready, "spatialAudioMode").expect("the A3954 reports profiles");
    let Setting::Select { setting, value } = &profile.setting.0 else {
        panic!("the spatial profile is a select: {:?}", profile.setting.0);
    };
    assert_eq!(
        setting
            .options
            .iter()
            .map(std::borrow::Cow::as_ref)
            .collect::<Vec<_>>(),
        vec!["Music", "Podcast", "Movie", "Gaming"],
        "the profile choices come from the shared catalog, not a Kotlin table"
    );
    let target = if value.as_ref() == "Movie" {
        "Gaming"
    } else {
        "Movie"
    };

    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "spatialAudioMode",
        &string_json(target),
    ));
    let changed_spatial = changed
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "spatialAudio")
        .expect("the outcome snapshot keeps the spatial state");
    assert_eq!(changed_spatial.setting.0, Setting::Toggle { value: false });
    let changed_profile = changed
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == "spatialAudioMode")
        .expect("the outcome snapshot keeps the spatial profile");
    let Setting::Select { value, .. } = &changed_profile.setting.0 else {
        panic!("the spatial profile remains a select");
    };
    assert_eq!(
        value.as_ref(),
        target,
        "the profile changed while spatial audio remains disabled"
    );

    let all = frames.frames();
    let command = |frame: &[u8]| frame.get(5..7).map(|bytes| [bytes[0], bytes[1]]);
    let enable = all
        .iter()
        .position(|frame| command(frame) == Some(SPATIAL_AUDIO_WRITE))
        .expect("the composite write enables spatial audio with the requested profile first");
    let disable = all
        .iter()
        .position(|frame| command(frame) == Some(EQUALIZER_WRITE))
        .expect("the composite write resends the equalizer configuration to disable it");
    assert!(
        enable < disable,
        "the enable frame precedes the disable frame"
    );
    assert!(
        all[enable + 1..disable]
            .iter()
            .any(|frame| command(frame) == Some([0x01, 0x01])),
        "the disable frame is resolved only after a fresh intermediate state read"
    );
    assert!(
        all[disable + 1..]
            .iter()
            .any(|frame| command(frame) == Some([0x01, 0x01])),
        "the final state read confirms the retained disabled profile"
    );
    let _ = service.close_session();
}

#[test]
fn a3062_remembered_sources_keep_their_opaque_identity_across_reorder_and_forget() {
    let (service, frames) = open_recorded(VirtualA3062::with_reordered_peers(), model_target());
    let ready = wait_for_ready(&service);
    let initial = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    assert_eq!(initial.len(), 2);
    assert_ne!(initial[0].id, initial[1].id);
    assert_eq!(
        initial
            .iter()
            .map(|peer| peer.connected)
            .collect::<Vec<_>>(),
        vec![true, false],
        "the two control tokens separately identify an active and a remembered source"
    );
    let first = initial[0].clone();
    let second = initial[1].clone();
    assert_no_peer_identifiers(&format!("{ready:?}"));

    let before_connect = frames.count();
    expect_applied(write_peer(
        &service,
        &ready,
        second.id,
        ModularPeerAction::Connect,
    ));
    let reordered = wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|peers| {
                    peers.len() == 2
                        && peers[0]
                            == super::types::ModularPeer {
                                id: second.id,
                                connected: true,
                                controls_this_device: None,
                                source_name: Some("Phone model".to_owned()),
                            }
                        && peers[1]
                            == super::types::ModularPeer {
                                id: first.id,
                                connected: true,
                                controls_this_device: None,
                                source_name: Some("Desktop".to_owned()),
                            }
                })
        )
    });
    assert_eq!(
        frames.with_command(PEER_CONNECT_WRITE).len(),
        1,
        "the connect action addressed exactly one source"
    );
    assert_eq!(frames.with_command(PEER_FORGET_WRITE).len(), 0);
    assert!(frames.count() > before_connect);
    assert!(
        frames.with_command(PEERS_READ).len() >= 3,
        "the startup list, action pre-read and confirmation read were all complete lists"
    );

    // A delayed action from the pre-reorder revision is refused before it can
    // reinterpret the old position against the reordered list.
    let before_stale = frames.count();
    let stale = write_peer(&service, &ready, first.id, ModularPeerAction::Forget);
    assert_eq!(
        stale,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        }
    );
    assert_eq!(frames.count(), before_stale);

    let disconnected = write_peer(
        &service,
        &reordered,
        first.id,
        ModularPeerAction::Disconnect,
    );
    assert!(
        matches!(
            disconnected,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "disconnect is confirmed by the fresh source list: {disconnected:?}"
    );
    let disconnected_view = wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|peers| {
                    peers.len() == 2
                        && peers[0].id == second.id
                        && peers[0].connected
                        && peers[1].id == first.id
                        && !peers[1].connected
                })
        )
    });
    assert_eq!(frames.with_command(PEER_DISCONNECT_WRITE).len(), 1);

    // The disconnected first source still sits second. Forgetting it by its
    // unchanged token removes that source, not the one now occupying its old position.
    let forgotten = write_peer(
        &service,
        &disconnected_view,
        first.id,
        ModularPeerAction::Forget,
    );
    assert!(
        matches!(
            forgotten,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "forget completes against the fresh source list: {forgotten:?}"
    );
    let remaining = wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|peers| {
                    peers
                        == [super::types::ModularPeer {
                            id: second.id,
                            connected: true,
                            controls_this_device: None,
                            source_name: Some("Phone model".to_owned()),
                        }]
                })
        )
    });
    let listed = snapshot_of(&remaining)
        .peers
        .clone()
        .expect("the fresh list remains confirmed");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, second.id);
    assert_eq!(frames.with_command(PEER_FORGET_WRITE).len(), 1);
    let _ = service.close_session();
}

#[test]
fn a3062_replaced_or_unknown_source_is_refused_without_addressing_another_peer() {
    let (service, frames) =
        open_recorded(VirtualA3062::replacing_the_selected_peer(), model_target());
    let ready = wait_for_ready(&service);
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    let selected = peers[1].clone();

    let before_unknown = frames.count();
    let unknown = write_peer(&service, &ready, u64::MAX, ModularPeerAction::Forget);
    assert_eq!(
        unknown,
        ModularWriteResult::Rejected {
            reason: ModularRejection::PeerNotFound,
        },
        "an unknown opaque token is a typed refusal, never a guessed position"
    );
    assert_eq!(frames.count(), before_unknown);
    assert_no_peer_identifiers(&format!("{unknown:?}"));

    let before_connects = frames.with_command(PEER_CONNECT_WRITE).len();
    let replaced = write_peer(&service, &ready, selected.id, ModularPeerAction::Connect);
    assert!(
        matches!(
            replaced,
            ModularWriteResult::Failed {
                failure: ModularCommandFailure::PeerListChanged,
            }
        ),
        "the pre-read no longer holds the selected identity, so the list-change failure is typed: {replaced:?}"
    );
    assert_no_peer_identifiers(&format!("{replaced:?}"));
    assert_eq!(
        frames.with_command(PEER_CONNECT_WRITE).len(),
        before_connects,
        "the replacement peer at the same old position receives no connect frame"
    );
    let _ = service.close_session();
}

#[test]
fn a_ldac_flag_with_a_targeted_read_is_confirmed_and_an_unsupported_setting_is_refused() {
    let (service, frames) = open_recorded(VirtualA3951, model_target());
    let ready = wait_for_ready(&service);
    let Setting::Toggle { value: initial } = &catalog_entry(&ready, "ldac")
        .expect("the A3951 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let initial = *initial;

    let before_unsupported = frames.count();
    let unsupported = write_setting(&service, &ready, "spatialAudio", &bool_json(true));
    assert_eq!(
        unsupported,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting,
        },
        "a setting the model has no catalog row and command for is refused"
    );
    assert_eq!(
        frames.count(),
        before_unsupported,
        "the unsupported operation sends no frame of any kind"
    );

    let changed = expect_applied(write_setting(
        &service,
        &ready,
        "ldac",
        &bool_json(!initial),
    ));
    assert_eq!(
        changed.ldac.expect("LDAC remains reported").enabled,
        !initial
    );
    let all = frames.frames();
    let command = |frame: &[u8]| frame.get(5..7).map(|bytes| [bytes[0], bytes[1]]);
    let write = all
        .iter()
        .rposition(|frame| command(frame) == Some(LDAC_WRITE))
        .expect("the LDAC flag write reached the transport");
    assert!(
        all[write + 1..]
            .iter()
            .any(|frame| command(frame) == Some(LDAC_STATE_READ)),
        "this model confirms LDAC with the dedicated 01 7F read, not a bulk-state echo"
    );
    assert_eq!(
        all.iter()
            .filter(|frame| command(frame) == Some(LDAC_WRITE))
            .count(),
        1
    );

    let next = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == !initial)
            )
    });
    let restored = expect_applied(write_setting(&service, &next, "ldac", &bool_json(initial)));
    assert_eq!(
        restored.ldac.expect("LDAC remains reported").enabled,
        initial
    );
    let _ = service.close_session();
}

#[test]
fn an_interrupted_ldac_write_is_not_repeated_after_fresh_synchronization() {
    let radio = Arc::new(VirtualSoundcoreDevice::with_shared_state());
    let cut = Arc::new(AtomicBool::new(false));
    let (service, first_frames) = open_recorded(
        CutLinkAfterWrite {
            inner: SharedDeviceProvider {
                radio: Arc::clone(&radio),
            },
            command: LDAC_WRITE,
            cut,
            error: TransportError::Disconnected,
        },
        virtual_a3954_target(),
    );
    let ready = wait_for_ready(&service);
    let Setting::Toggle { value: initial } = &catalog_entry(&ready, "ldac")
        .expect("the A3954 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let initial = *initial;

    let result = write_setting(&service, &ready, "ldac", &bool_json(!initial));
    assert_eq!(
        result,
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::Disconnected,
        },
        "the lost link is not a confirmed LDAC write"
    );
    assert_eq!(
        first_frames.with_command(LDAC_WRITE).len(),
        1,
        "the one submitted write left once"
    );
    let failed = wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    let failed_token = failed.session_token;
    let failed_revision = failed.revision;
    let ModularConnection::Failed {
        last_confirmed: Some(retained),
        ..
    } = &failed.connection
    else {
        panic!("the failed revision retains the last confirmed snapshot");
    };
    assert_eq!(
        retained.ldac.expect("LDAC remains reported").enabled,
        initial,
        "the interrupted request is not shown as confirmed"
    );
    let _ = service.close_session();

    let second_frames = SentFrames::default();
    service
        .open_with(
            RecordingProvider {
                inner: SharedDeviceProvider { radio },
                frames: second_frames.clone(),
            },
            virtual_a3954_target(),
        )
        .expect("the syncing session opens");
    let synced = wait_for_ready(&service);
    let ModularConnection::Ready { snapshot } = &synced.connection else {
        panic!("the reopened session is ready");
    };
    assert_eq!(
        snapshot.ldac.expect("LDAC remains reported").enabled,
        !initial,
        "fresh synchronization adopts the value the device actually applied while the link was lost"
    );
    assert!(
        second_frames.with_command(LDAC_WRITE).is_empty(),
        "synchronization reads the device state and never replays the interrupted LDAC write"
    );

    let before_stale = second_frames.count();
    let stale = service
        .write_setting(
            failed_token,
            failed_revision,
            "ldac".to_owned(),
            bool_json(initial),
        )
        .expect("a stale token is a typed refusal");
    assert_eq!(
        stale,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleSession,
        }
    );
    assert_eq!(second_frames.count(), before_stale);
    let _ = service.close_session();
}

#[test]
fn a3062_wind_and_ldac_are_confirmed_and_reversible_through_the_catalog() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    assert!(matches!(
        catalog_entry(&ready, "windNoiseSuppression").map(|entry| &entry.setting.0),
        Some(Setting::Toggle { value: false })
    ));

    let wind = expect_applied(write_setting(
        &service,
        &ready,
        "windNoiseSuppression",
        &bool_json(true),
    ));
    assert!(
        wind.catalog.iter().any(|entry| {
            entry.setting_id.0.to_string() == "windNoiseSuppression"
                && entry.setting.0 == Setting::Toggle { value: true }
        }),
        "the A3062 wind suppression write is confirmed by fresh state"
    );
    let with_wind = wait_for(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.catalog.iter().any(|entry| {
                        entry.setting_id.0.to_string() == "windNoiseSuppression"
                            && entry.setting.0 == Setting::Toggle { value: true }
                    })
            )
    });

    let Setting::Toggle { value: initial } = &catalog_entry(&with_wind, "ldac")
        .expect("the A3062 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let initial = *initial;
    let changed = expect_applied(write_setting(
        &service,
        &with_wind,
        "ldac",
        &bool_json(!initial),
    ));
    assert_eq!(
        changed.ldac.expect("LDAC remains reported").enabled,
        !initial
    );
    let with_ldac = wait_for(&service, |view| {
        view.revision > with_wind.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == !initial)
            )
    });
    assert_eq!(
        frames.with_command(LDAC_WRITE).len(),
        1,
        "one LDAC write reached the A3062 transport"
    );

    let restored = expect_applied(write_setting(
        &service,
        &with_ldac,
        "ldac",
        &bool_json(initial),
    ));
    assert_eq!(
        restored.ldac.expect("LDAC remains reported").enabled,
        initial
    );
    let after_ldac = wait_for(&service, |view| {
        view.revision > with_ldac.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.ldac.is_some_and(|ldac| ldac.enabled == initial)
            )
    });
    let restored_wind = expect_applied(write_setting(
        &service,
        &after_ldac,
        "windNoiseSuppression",
        &bool_json(false),
    ));
    assert!(
        restored_wind.catalog.iter().any(|entry| {
            entry.setting_id.0.to_string() == "windNoiseSuppression"
                && entry.setting.0 == Setting::Toggle { value: false }
        }),
        "wind suppression restores to its initial disabled value"
    );
    assert_eq!(
        frames.with_command(LDAC_WRITE).len(),
        2,
        "the reversible LDAC cycle sent exactly its two measured writes"
    );
    let _ = service.close_session();
}

#[test]
fn a3062_remembered_source_disconnects_and_reconnects_through_its_token() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    let active = peers[0].clone();
    let remembered = peers[1].clone();
    assert!(active.connected && !remembered.connected);

    let disconnected = write_peer(&service, &ready, active.id, ModularPeerAction::Disconnect);
    assert!(
        matches!(
            disconnected,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "disconnect is confirmed by the fresh source list: {disconnected:?}"
    );
    let disconnected_view = wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|listed| {
                    listed
                        == [
                            super::types::ModularPeer {
                                id: active.id,
                                connected: false,
                                controls_this_device: Some(false),
                                source_name: Some("Desktop".to_owned()),
                            },
                            super::types::ModularPeer {
                                id: remembered.id,
                                connected: false,
                                controls_this_device: Some(false),
                                source_name: Some("Phone model".to_owned()),
                            },
                        ]
                })
        )
    });

    let connected = write_peer(
        &service,
        &disconnected_view,
        active.id,
        ModularPeerAction::Connect,
    );
    assert!(
        matches!(
            connected,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "connect is confirmed by the fresh source list: {connected:?}"
    );
    wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|listed| {
                    listed
                        == [
                            super::types::ModularPeer {
                                id: active.id,
                                connected: true,
                                controls_this_device: None,
                                source_name: Some("Desktop".to_owned()),
                            },
                            super::types::ModularPeer {
                                id: remembered.id,
                                connected: false,
                                controls_this_device: Some(false),
                                source_name: Some("Phone model".to_owned()),
                            },
                        ]
                })
        )
    });
    assert_eq!(frames.with_command(PEER_DISCONNECT_WRITE).len(), 1);
    assert_eq!(frames.with_command(PEER_CONNECT_WRITE).len(), 1);
    let _ = service.close_session();
}

#[test]
fn a3062_local_adapter_name_marks_only_a_unique_connected_match() {
    let frames = SentFrames::default();
    let service = ModularSessionService::new();
    service.set_local_source_name(Some("  desktop ".to_owned()));
    service
        .open_with(
            RecordingProvider {
                inner: VirtualA3062,
                frames: frames.clone(),
            },
            model_target(),
        )
        .expect("the virtual A3062 session opens");
    let ready = wait_for_ready(&service);
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    assert_eq!(peers[0].source_name.as_deref(), Some("Desktop"));
    assert_eq!(peers[0].controls_this_device, Some(true));
    assert_eq!(
        peers[1].controls_this_device,
        Some(false),
        "the inactive source is not connected and cannot be confused with the controlling phone"
    );
    let _ = service.close_session();

    let frames = SentFrames::default();
    let service = ModularSessionService::new();
    service.set_local_source_name(Some("Renamed phone".to_owned()));
    service
        .open_with(
            RecordingProvider {
                inner: VirtualA3062,
                frames: frames.clone(),
            },
            model_target(),
        )
        .expect("the virtual A3062 session opens");
    let ready = wait_for_ready(&service);
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    assert_eq!(
        peers[0].controls_this_device, None,
        "a renamed phone leaves the connected source's control identity unknown, not foreign"
    );
    assert_no_peer_identifiers(&format!("{ready:?}"));
    let _ = service.close_session();
}

#[test]
fn a3062_last_confirmed_sources_survive_link_loss_and_close() {
    let cut = Arc::new(AtomicBool::new(false));
    let (service, frames) = open_recorded(
        CutLinkAfterWrite {
            inner: VirtualA3062,
            command: LDAC_WRITE,
            cut,
            error: TransportError::Disconnected,
        },
        model_target(),
    );
    let ready = wait_for_ready(&service);
    let initial = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    let Setting::Toggle {
        value: initial_ldac,
    } = &catalog_entry(&ready, "ldac")
        .expect("the A3062 reports LDAC")
        .setting
        .0
    else {
        panic!("LDAC is a toggle");
    };
    let initial_ldac = *initial_ldac;

    let result = write_setting(&service, &ready, "ldac", &bool_json(!initial_ldac));
    assert!(
        matches!(result, ModularWriteResult::Failed { .. }),
        "a link lost after the write frame is never Applied: {result:?}"
    );
    let failed = wait_for(&service, |view| {
        matches!(view.connection, ModularConnection::Failed { .. })
    });
    let ModularConnection::Failed {
        last_confirmed: Some(retained),
        ..
    } = &failed.connection
    else {
        panic!("the failed revision retains the last confirmed snapshot");
    };
    assert_eq!(
        retained.peers.as_deref(),
        Some(initial.as_slice()),
        "the last confirmed sources stay available read-only through link loss"
    );
    assert_no_peer_identifiers(&format!("{failed:?}"));
    assert_eq!(
        retained.ldac.expect("LDAC remains reported").enabled,
        initial_ldac,
        "the interrupted request is not shown as confirmed"
    );

    assert_selection_refused(&service, &frames, &failed, ModularRejection::Closed);
    let before_action = frames.count();
    let refused = write_peer(&service, &failed, initial[0].id, ModularPeerAction::Forget);
    assert_eq!(
        refused,
        ModularWriteResult::Rejected {
            reason: ModularRejection::Closed,
        },
        "a lost session refuses source actions before a frame"
    );
    assert_eq!(frames.count(), before_action);
    assert_eq!(
        service.tracked_peer_entries(),
        initial.len(),
        "the private identities of the displayed confirmed list stay resolvable while attached"
    );
    let _ = service.close_session();
    assert_eq!(
        service.tracked_peer_entries(),
        0,
        "closing releases every private peer identity retained for the list"
    );

    // A new session reallocates process-unique tokens; the displayed old
    // token cannot be redirected to a source of the next session.
    service
        .open_with(
            RecordingProvider {
                inner: VirtualA3062,
                frames: frames.clone(),
            },
            model_target(),
        )
        .expect("the next A3062 session opens");
    let reopened = wait_for_ready(&service);
    let next_peers = snapshot_of(&reopened)
        .peers
        .clone()
        .expect("the new session confirms its source list");
    assert!(
        next_peers
            .iter()
            .all(|peer| initial.iter().all(|old| old.id != peer.id)),
        "a new session never reuses an opaque token of the previous list"
    );
    assert_eq!(
        write_peer(
            &service,
            &reopened,
            initial[0].id,
            ModularPeerAction::Forget
        ),
        ModularWriteResult::Rejected {
            reason: ModularRejection::PeerNotFound,
        }
    );
    let _ = service.close_session();
}

#[test]
fn a3062_remembered_source_tokens_shrink_with_the_list_and_clear_on_close() {
    let (service, _frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    assert_eq!(service.tracked_peer_entries(), peers.len());

    let forgotten = write_peer(&service, &ready, peers[0].id, ModularPeerAction::Forget);
    assert!(
        matches!(
            forgotten,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "forget of a connected source is confirmed by the remaining list: {forgotten:?}"
    );
    wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|listed| listed.len() == 1)
        )
    });
    assert_eq!(
        service.tracked_peer_entries(),
        1,
        "the token of a forgotten source and its private identity are pruned"
    );

    let _ = service.close_session();
    assert_eq!(
        service.tracked_peer_entries(),
        0,
        "closing clears the remaining opaque-token mapping"
    );
}

#[test]
fn a3062_other_connected_source_is_confirmed_foreign_after_a_unique_local_match() {
    let frames = SentFrames::default();
    let service = ModularSessionService::new();
    service.set_local_source_name(Some("Desktop".to_owned()));
    service
        .open_with(
            RecordingProvider {
                inner: VirtualA3062,
                frames: frames.clone(),
            },
            model_target(),
        )
        .expect("the virtual A3062 session opens");
    let ready = wait_for_ready(&service);
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    assert_eq!(peers[0].controls_this_device, Some(true));
    assert_eq!(peers[1].controls_this_device, Some(false));

    let connected = write_peer(&service, &ready, peers[1].id, ModularPeerAction::Connect);
    assert!(
        matches!(
            connected,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "connect is confirmed by the fresh source list: {connected:?}"
    );
    let both = wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|listed| {
                    listed.len() == 2 && listed.iter().all(|peer| peer.connected)
                })
        )
    });
    let both_peers = snapshot_of(&both)
        .peers
        .clone()
        .expect("the refreshed confirmed source list");
    assert_eq!(both_peers[0].controls_this_device, Some(true));
    assert_eq!(
        both_peers[1].controls_this_device,
        Some(false),
        "a second connected source that is not the unique local match is confirmed foreign"
    );
    assert_no_peer_identifiers(&format!("{both:?}"));
    let _ = service.close_session();
}

#[test]
fn a3062_colliding_renamed_local_name_misattributes_identity_as_documented() {
    let frames = SentFrames::default();
    let service = ModularSessionService::new();
    service.set_local_source_name(Some("Phone model".to_owned()));
    service
        .open_with(
            RecordingProvider {
                inner: VirtualA3062,
                frames: frames.clone(),
            },
            model_target(),
        )
        .expect("the virtual A3062 session opens");
    let ready = wait_for_ready(&service);
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    let connected = write_peer(&service, &ready, peers[1].id, ModularPeerAction::Connect);
    assert!(
        matches!(
            connected,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "connect is confirmed by the fresh source list: {connected:?}"
    );
    let both = wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|listed| {
                    listed.len() == 2 && listed.iter().all(|peer| peer.connected)
                })
        )
    });
    let both_peers = snapshot_of(&both)
        .peers
        .clone()
        .expect("the refreshed confirmed source list");
    assert_eq!(
        both_peers[1].controls_this_device,
        Some(true),
        "documented limitation: the connected saved name that now equals the renamed local name is confident but wrong attribution"
    );
    assert_eq!(
        both_peers[0].controls_this_device,
        Some(false),
        "documented limitation: the phone itself is attributed as foreign, so its Disconnect would send no warning"
    );
    let _ = service.close_session();
}

#[test]
fn a3062_source_that_disappeared_from_the_list_is_refused_before_any_frame() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");
    let selected = peers[0].clone();
    let remaining = peers[1].clone();
    let forgotten = write_peer(&service, &ready, selected.id, ModularPeerAction::Forget);
    assert!(
        matches!(
            forgotten,
            ModularWriteResult::Applied { .. } | ModularWriteResult::AlreadyInState { .. }
        ),
        "forget of the selected source is confirmed by the remaining list: {forgotten:?}"
    );
    let remaining_view = wait_settled(&service, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.peers.as_deref().is_some_and(|listed| {
                    listed.len() == 1 && listed[0].id == remaining.id
                })
        )
    });

    let before_action = frames.count();
    let stale = write_peer(&service, &ready, selected.id, ModularPeerAction::Disconnect);
    assert_eq!(
        stale,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        },
        "a dialog bound to the list from before the removal is stale and sends nothing"
    );
    assert_eq!(frames.count(), before_action);
    let missing = write_peer(
        &service,
        &remaining_view,
        selected.id,
        ModularPeerAction::Disconnect,
    );
    assert_eq!(
        missing,
        ModularWriteResult::Rejected {
            reason: ModularRejection::PeerNotFound,
        },
        "the removed source's token cannot address the surviving row"
    );
    assert_eq!(frames.count(), before_action);
    assert_eq!(frames.with_command(PEER_DISCONNECT_WRITE).len(), 0);
    let _ = service.close_session();
}

/// The selection check precedes peer lookup, catalog decoding and any store access.
fn assert_selection_refused(
    service: &ModularSessionService,
    frames: &SentFrames,
    view: &ModularSessionView,
    reason: ModularRejection,
) {
    let before = frames.count();
    let (token, revision) = (view.session_token, view.revision);
    let refused = ModularWriteResult::Rejected { reason };
    assert_eq!(service.refresh_peers(token, revision), Ok(refused.clone()));
    assert_eq!(
        service.write_peer(token, revision, 0, ModularPeerAction::Forget),
        Ok(refused.clone())
    );
    assert_eq!(
        service.write_setting(token, revision, "ldac".into(), bool_json(true)),
        Ok(refused.clone())
    );
    assert_eq!(
        service.set_equalizer_live(token, revision, String::new()),
        Ok(ModularLiveEqualizerOutcome::Rejected { reason })
    );
    assert_eq!(
        service.save_stored_quick_preset(String::new(), token, revision, "saved".into()),
        Ok(refused.clone())
    );
    let target = super::types::ModularStoredPresetTarget {
        model: "A3062".into(),
        name: "saved".into(),
        preset_revision: 1,
        generation: 1,
    };
    assert_eq!(
        service.toggle_stored_quick_preset_field(
            String::new(),
            token,
            revision,
            target.clone(),
            "ldac".into(),
            false,
        ),
        Ok(refused.clone())
    );
    assert_eq!(
        service.delete_stored_quick_preset(String::new(), token, revision, target,),
        Ok(refused.clone())
    );
    let stored = service.apply_stored_quick_preset(
        token,
        revision,
        String::new(),
        "A3062".into(),
        "saved".into(),
        1,
    );
    match reason {
        ModularRejection::StaleRevision | ModularRejection::StaleSession => assert_eq!(
            stored,
            Ok(ModularStoredPresetApply {
                result: refused,
                omitted_fields: 0,
                preset_revision: 0,
            })
        ),
        _ => assert_eq!(stored, Err(ModularServiceError::NotReady)),
    }
    assert_eq!(frames.count(), before, "a refusal must not reach the link");
}

#[test]
fn a_replaced_session_takes_precedence_over_a_stale_displayed_revision() {
    let (service, frames) = open_a3062();
    let selected = wait_for_ready(&service);
    service.close_session().expect("the old session closes");
    assert_eq!(
        service.refresh_peers(selected.session_token, selected.revision),
        Err(ModularServiceError::NotOpen)
    );
    service
        .open_with(
            RecordingProvider {
                inner: VirtualA3062,
                frames: frames.clone(),
            },
            model_target(),
        )
        .expect("the replacement opens");
    let ready = wait_for_ready(&service);
    assert_ne!(selected.session_token, ready.session_token);
    assert_selection_refused(&service, &frames, &selected, ModularRejection::StaleSession);
    let mut stale = ready;
    stale.revision += 1;
    assert_selection_refused(&service, &frames, &stale, ModularRejection::StaleRevision);
    stale.session_token = selected.session_token;
    assert_selection_refused(&service, &frames, &stale, ModularRejection::StaleSession);
    service.close_session().expect("the replacement closes");
}

#[test]
fn a_new_core_revision_refuses_the_still_displayed_selection() {
    // The initial callback holds publication of the next view until it returns.
    // The runner can still complete the real source read in the meantime.
    struct RefreshOnFirstView {
        service: std::sync::Weak<ModularSessionService>,
        frames: SentFrames,
        first: AtomicBool,
    }
    impl ModularSessionListener for RefreshOnFirstView {
        fn on_view(&self, view: ModularSessionView) -> Result<(), ModularListenerError> {
            if self.first.swap(false, Ordering::SeqCst) {
                let service = self.service.upgrade().expect("the service stays open");
                assert!(matches!(
                    service.refresh_peers(view.session_token, view.revision),
                    Ok(ModularWriteResult::Applied { .. })
                ));
                assert_eq!(service.current_view().revision, view.revision);
                assert_selection_refused(
                    &service,
                    &self.frames,
                    &view,
                    ModularRejection::StaleRevision,
                );
            }
            Ok(())
        }
    }

    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let before = frames.count();
    let subscription = service.subscribe(Arc::new(RefreshOnFirstView {
        service: Arc::downgrade(&service),
        frames: frames.clone(),
        first: AtomicBool::new(true),
    }));
    subscription.unsubscribe();
    assert_eq!(frames.count(), before + 1);
    assert_eq!(frames.frames()[before][5..7], PEERS_READ);
    wait_for(&service, |view| view.revision > ready.revision);
    service.close_session().expect("the session closes");
}

#[test]
fn a3062_manual_refresh_reads_the_source_list_and_rejects_a_stale_revision() {
    let (service, frames) = open_a3062();
    let ready = wait_for_ready(&service);
    let before_reads = frames.with_command(PEERS_READ).len();
    let peers = snapshot_of(&ready)
        .peers
        .clone()
        .expect("the A3062 publishes its confirmed source list");

    let refreshed = service
        .refresh_peers(ready.session_token, ready.revision)
        .expect("a refresh against a ready snapshot is a typed result");
    assert!(
        matches!(refreshed, ModularWriteResult::Applied { .. }),
        "the refresh is confirmed by a fresh peer list: {refreshed:?}"
    );
    wait_settled(&service, |view| {
        view.revision > ready.revision
            && matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.peers.as_deref() == Some(peers.as_slice())
            )
    });
    assert_eq!(
        frames.with_command(PEERS_READ).len(),
        before_reads + 1,
        "a manual refresh reads the remembered source list once more"
    );

    let before_stale = frames.count();
    let stale = service
        .refresh_peers(ready.session_token, ready.revision)
        .expect("a stale refresh is a typed refusal");
    assert_eq!(
        stale,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        }
    );
    assert_eq!(
        frames.count(),
        before_stale,
        "a stale refresh sends no frame"
    );
    let _ = service.close_session();
}

#[test]
fn a3062_peer_read_recovery_is_published_until_a_fresh_connection() {
    let (service, frames) = open_recorded(
        DropInboundCommand {
            inner: VirtualA3062,
            command: PEERS_READ,
        },
        model_target(),
    );
    let blocked = wait_for_ready(&service);
    assert!(blocked.peer_read_requires_reconnect);
    assert!(snapshot_of(&blocked).peers.is_none());

    assert_eq!(
        service
            .refresh_peers(blocked.session_token, blocked.revision)
            .expect("a blocked refresh returns a typed result"),
        ModularWriteResult::Failed {
            failure: ModularCommandFailure::PeerListUnavailable,
        }
    );
    assert_eq!(frames.with_command(PEERS_READ).len(), 1);

    service
        .close_session()
        .expect("close the blocked connection");
    service
        .open_with(VirtualA3062, model_target())
        .expect("open a clean connection");
    let ready = wait_for_ready(&service);
    assert_ne!(ready.session_token, blocked.session_token);
    assert!(!ready.peer_read_requires_reconnect);
    assert!(snapshot_of(&ready).peers.is_some());
    expect_applied(
        service
            .refresh_peers(ready.session_token, ready.revision)
            .expect("the fresh connection accepts source reads"),
    );
    service.close_session().expect("close the clean connection");
}

#[test]
fn d1301_targeted_timer_and_alarm_rows_arrive_on_the_confirmed_revision() {
    let (service, frames) = open_recorded(VirtualD1301, model_target());
    let ready = wait_for_ready(&service);
    let snapshot = snapshot_of(&ready);
    assert_eq!(snapshot.model, "D1301");

    let timer =
        catalog_entry(&ready, "autoStopTimer").expect("the D1301 reports the auto-stop timer");
    assert_eq!(timer.category.0.to_string(), "miscellaneous");
    assert_eq!(timer.kind, ModularSettingKind::Control);
    assert_eq!(timer.setting.0, Setting::Toggle { value: false });
    assert_eq!(timer.availability, ClientSettingAvailability::Available);

    let duration = catalog_entry(&ready, "autoStopTimerDuration")
        .expect("the D1301 reports the timer duration beside its enable flag");
    assert_eq!(duration.kind, ModularSettingKind::Control);
    assert_eq!(
        duration.setting.0,
        Setting::I32Range {
            setting: openscq30_lib::settings::Range {
                range: 1..=240,
                step: 1,
            },
            value: 30,
        },
        "the duration keeps the legacy minutes and 1..=240 bounds"
    );

    let create = catalog_entry(&ready, "createAlarm").expect("the D1301 offers createAlarm");
    assert_eq!(create.category.0.to_string(), "alarms");
    assert_eq!(create.kind, ModularSettingKind::Action);
    assert_eq!(create.setting.0, Setting::Action);
    assert_eq!(
        catalog_entry(&ready, "deleteAlarm1").map(|entry| &entry.kind),
        Some(&ModularSettingKind::Action)
    );
    assert_eq!(
        catalog_entry(&ready, "alarm1Enabled").map(|entry| &entry.setting.0),
        Some(&Setting::Toggle { value: false })
    );
    assert_eq!(
        catalog_entry(&ready, "alarm1Time").map(|entry| &entry.setting.0),
        Some(&Setting::TimeOfDay {
            minutes_after_midnight: 405,
        })
    );
    assert_eq!(
        catalog_entry(&ready, "alarm1Repeat").map(|entry| &entry.setting.0),
        Some(&Setting::MultiSelect {
            setting: openscq30_lib::settings::Select {
                options: [
                    "Sunday",
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday"
                ]
                .into_iter()
                .map(std::borrow::Cow::Borrowed)
                .collect(),
                localized_options: [
                    "Sunday",
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday"
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
            },
            values: Vec::new(),
        })
    );
    let tune = catalog_entry(&ready, "alarm1WakeUpTune").expect("the alarm reports its tune");
    let Setting::Select { setting, value } = &tune.setting.0 else {
        panic!("the wake-up tune is a select: {:?}", tune.setting.0);
    };
    assert_eq!(
        setting
            .options
            .iter()
            .map(std::borrow::Cow::as_ref)
            .collect::<Vec<_>>(),
        vec!["Nature", "Glow", "Rhythm", "Bloom"]
    );
    assert_eq!(value.as_ref(), "Bloom");
    assert_eq!(
        catalog_entry(&ready, "alarm1Volume").map(|entry| &entry.setting.0),
        Some(&Setting::I32Range {
            setting: openscq30_lib::settings::Range {
                range: 0..=100,
                step: 1,
            },
            value: 50,
        })
    );
    assert_eq!(
        catalog_entry(&ready, "alarm1SnoozeDuration").map(|entry| &entry.setting.0),
        Some(&Setting::I32Range {
            setting: openscq30_lib::settings::Range {
                range: 0..=10,
                step: 1,
            },
            value: 10,
        })
    );
    assert!(
        catalog_entry(&ready, "alarm2Time").is_some(),
        "the captured second alarm is listed"
    );
    assert!(
        catalog_entry(&ready, "alarm3Time").is_none()
            && catalog_entry(&ready, "deleteAlarm3").is_none(),
        "no rows exist for an alarm the confirmed list does not report"
    );
    assert!(
        catalog_entry(&ready, "serialNumber").is_none(),
        "the privacy-reserved identifier is not part of the catalog"
    );
    assert_eq!(
        frames.with_command([0x15, 0x03]).len(),
        1,
        "the timer report is read once beside the confirmed state"
    );
    assert_eq!(
        frames.with_command([0x14, 0x01]).len(),
        1,
        "the alarm list is read once beside the confirmed state"
    );
    let before = frames.count();
    for (id, value, reason) in [
        (
            "autoStopTimerDuration",
            i32_json(0),
            ModularRejection::InvalidValue,
        ),
        (
            "autoStopTimerDuration",
            i32_json(241),
            ModularRejection::InvalidValue,
        ),
        ("alarm1Time", i32_json(-1), ModularRejection::InvalidValue),
        ("alarm1Time", i32_json(1440), ModularRejection::InvalidValue),
        (
            "alarm1Volume",
            i32_json(101),
            ModularRejection::InvalidValue,
        ),
        (
            "alarm1SnoozeDuration",
            i32_json(11),
            ModularRejection::InvalidValue,
        ),
        (
            "alarm3Time",
            i32_json(0),
            ModularRejection::UnsupportedSetting,
        ),
        (
            "serialNumber",
            string_json("redacted"),
            ModularRejection::UnsupportedSetting,
        ),
    ] {
        assert_eq!(
            write_setting(&service, &ready, id, &value),
            ModularWriteResult::Rejected { reason },
            "{id} with {value} is refused before a frame"
        );
    }
    assert_eq!(
        frames.count(),
        before,
        "out-of-range or absent D1301 rows send no frame"
    );
    let _ = service.close_session();
}

#[test]
fn d1301_timer_writes_publish_confirmed_revisions_and_stay_reversible() {
    let (service, frames) = open_recorded(VirtualD1301, model_target());
    let ready = wait_for_ready(&service);
    assert_eq!(
        catalog_entry(&ready, "autoStopTimer").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: false })
    );

    let stopped = expect_applied(write_setting(
        &service,
        &ready,
        "autoStopTimer",
        &bool_json(true),
    ));
    assert_eq!(
        stopped
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == "autoStopTimer")
            .map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: true }),
        "the write result carries the fresh timer report"
    );
    assert_eq!(
        frames.bodies(SLEEP_CONTROL_COMMAND),
        vec![vec![1, 30, 0, 1]],
        "the timer write repeats the confirmed flag, minutes and unidentified byte"
    );
    let enabled = wait_for(&service, |view| view.revision > ready.revision);
    assert_eq!(
        enabled.session_token, ready.session_token,
        "a targeted write advances the displayed revision of the same session"
    );
    assert_eq!(
        catalog_entry(&enabled, "autoStopTimer").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: true })
    );
    assert_eq!(
        write_setting(&service, &ready, "autoStopTimer", &bool_json(false),),
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        },
        "the revision before the targeted report update is stale"
    );

    let longer = expect_applied(write_setting(
        &service,
        &enabled,
        "autoStopTimerDuration",
        &i32_json(45),
    ));
    assert_eq!(
        longer
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == "autoStopTimerDuration")
            .map(|entry| entry.setting.0.clone()),
        Some(Setting::I32Range {
            setting: openscq30_lib::settings::Range {
                range: 1..=240,
                step: 1,
            },
            value: 45,
        })
    );
    let longer_view = wait_for(&service, |view| view.revision > enabled.revision);
    assert_eq!(longer_view.session_token, ready.session_token);

    let restored = expect_applied(write_setting(
        &service,
        &longer_view,
        "autoStopTimer",
        &bool_json(false),
    ));
    assert_eq!(
        restored
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == "autoStopTimer")
            .map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: false })
    );
    assert_eq!(
        frames.bodies(SLEEP_CONTROL_COMMAND),
        vec![vec![1, 30, 0, 1], vec![1, 45, 0, 1], vec![0, 45, 0, 1]],
        "the duration write preserves the enabled flag and restoring keeps the new minutes"
    );
    let _ = service.close_session();
}

#[test]
fn d1301_state_backed_sleep_controls_are_confirmed_by_fresh_state() {
    let (service, frames) = open_recorded(VirtualD1301, model_target());
    let mut current = wait_for_ready(&service);
    for id in [
        "autoSwitchOnceAsleep",
        "noiseCanceling",
        "listeningMode",
        "defaultListeningMode",
        "listeningModePrompt",
        "noiseCancelingPrompt",
        "incomingCallsDuringBluetoothMode",
        "autoPowerOffPrompt",
        "lowBatteryPrompt",
        "buttonsEnabled",
        "leftDoublePress",
        "resetButtonsToDefault",
    ] {
        assert!(
            catalog_entry(&current, id).is_some(),
            "the D1301 catalog reports {id}"
        );
    }
    assert!(catalog_entry(&current, "noiseCanceling").is_some());
    assert_eq!(
        catalog_entry(&current, "noiseCanceling").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: false })
    );
    assert_eq!(
        catalog_entry(&current, "lowBatteryPrompt").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: false })
    );
    assert_eq!(
        catalog_entry(&current, "noiseCancelingPrompt").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: true })
    );
    assert_eq!(
        catalog_entry(&current, "buttonsEnabled").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: true })
    );
    assert_eq!(
        catalog_entry(&current, "resetButtonsToDefault").map(|entry| entry.kind),
        Some(ModularSettingKind::Action)
    );
    assert_eq!(
        catalog_entry(&current, "listeningMode").map(|entry| entry.setting.0.clone()),
        Some(Setting::Select {
            setting: openscq30_lib::settings::Select {
                options: vec![
                    std::borrow::Cow::Borrowed("Bluetooth"),
                    std::borrow::Cow::Borrowed("Local"),
                ],
                localized_options: vec!["Bluetooth".to_owned(), "Stored on the earbuds".to_owned(),],
            },
            value: std::borrow::Cow::Borrowed("Bluetooth"),
        })
    );

    // The same state-backed rows resolve the measured commands that the
    // legacy D1301 registration uses, and a fresh state read confirms each.
    let cases = [
        ("noiseCanceling", bool_json(true), [0x06, 0x87], vec![1]),
        (
            "incomingCallsDuringBluetoothMode",
            bool_json(true),
            [0x10, 0x75],
            vec![1],
        ),
        ("autoPowerOffPrompt", bool_json(true), [0x10, 0x9E], vec![1]),
        (
            "listeningModePrompt",
            bool_json(false),
            [0x10, 0x9F],
            vec![0],
        ),
        ("listeningMode", string_json("Local"), [0x01, 0xA9], vec![1]),
        (
            "defaultListeningMode",
            string_json("Local"),
            [0x10, 0x95],
            vec![1],
        ),
        ("lowBatteryPrompt", bool_json(true), [0x10, 0x82], vec![1]),
        (
            "noiseCancelingPrompt",
            bool_json(false),
            [0x10, 0x77],
            vec![0],
        ),
        (
            "leftDoublePress",
            string_json("PlayPause"),
            [0x04, 0x81],
            vec![0, 0, 0xD6],
        ),
        ("buttonsEnabled", bool_json(false), [0x10, 0x94], vec![1]),
    ];
    for (id, value, command, body) in cases {
        let previous = current.revision;
        let snapshot = expect_applied(write_setting(&service, &current, id, &value));
        assert!(
            snapshot
                .catalog
                .iter()
                .any(|entry| entry.setting_id.0.to_string() == id),
            "the fresh snapshot keeps {id}"
        );
        assert_eq!(
            frames.bodies(command),
            vec![body],
            "{id} writes its measured command body"
        );
        current = wait_for(&service, |view| view.revision > previous);
    }
    assert_eq!(
        catalog_entry(&current, "buttonsEnabled").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: false })
    );
    assert_eq!(
        catalog_entry(&current, "lowBatteryPrompt").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: true })
    );
    assert_eq!(
        catalog_entry(&current, "noiseCancelingPrompt").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: false })
    );
    for (id, expected) in [
        ("defaultListeningMode", "Local"),
        ("leftDoublePress", "PlayPause"),
    ] {
        let entry = catalog_entry(&current, id).expect("the updated select row");
        let actual = match &entry.setting.0 {
            Setting::Select { value, .. } => Some(value.as_ref()),
            Setting::OptionalSelect { value, .. } => value.as_deref(),
            other => panic!("{id} is a select: {other:?}"),
        };
        assert_eq!(actual, Some(expected), "{id} shows the confirmed option");
    }
    let reset = write_setting(
        &service,
        &current,
        "resetButtonsToDefault",
        &bool_json(true),
    );
    assert!(
        matches!(reset, ModularWriteResult::Accepted { .. }),
        "the acknowledged D1301 button reset is Accepted: {reset:?}"
    );
    assert_eq!(
        frames.bodies(BUTTON_RESET_WRITE),
        vec![Vec::<u8>::new()],
        "the D1301 reset sends one empty acknowledgement body"
    );
    let _ = service.close_session();
}

#[test]
fn d1301_alarms_are_created_edited_confirmed_and_deleted() {
    let (service, frames) = open_recorded(VirtualD1301, model_target());
    let ready = wait_for_ready(&service);

    let created = expect_applied(write_setting(
        &service,
        &ready,
        "createAlarm",
        &bool_json(true),
    ));
    assert_eq!(
        frames.bodies([0x14, 0x81]).last(),
        Some(&vec![0x02, 0x00, 0, 0, 0, 0, 50, 10]),
        "creating the third alarm sends the legacy default record for id 2"
    );
    assert_eq!(
        created
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == "alarm3Time")
            .map(|entry| entry.setting.0.clone()),
        Some(Setting::TimeOfDay {
            minutes_after_midnight: 0
        })
    );
    let mut current = wait_for(&service, |view| view.revision > ready.revision);

    for (id, value, check) in [
        ("alarm3Enabled", bool_json(true), "enabled"),
        ("alarm3Time", i32_json(450), "time"),
        (
            "alarm3Repeat",
            string_vec_json(&["Monday", "Friday"]),
            "repeat",
        ),
        ("alarm3WakeUpTune", string_json("Glow"), "tune"),
        ("alarm3Volume", i32_json(65), "volume"),
        ("alarm3SnoozeDuration", i32_json(7), "snooze"),
    ] {
        let previous = current.revision;
        let snapshot = expect_applied(write_setting(&service, &current, id, &value));
        let entry = snapshot
            .catalog
            .iter()
            .find(|entry| entry.setting_id.0.to_string() == id)
            .unwrap_or_else(|| panic!("the applied snapshot still reports {id}"));
        match check {
            "enabled" => assert_eq!(entry.setting.0, Setting::Toggle { value: true }),
            "time" => assert_eq!(
                entry.setting.0,
                Setting::TimeOfDay {
                    minutes_after_midnight: 450
                }
            ),
            "repeat" => assert!(matches!(
                &entry.setting.0,
                Setting::MultiSelect { values, .. }
                    if values.iter().map(AsRef::as_ref).collect::<Vec<_>>()
                        == vec!["Monday", "Friday"]
            )),
            "tune" => assert!(matches!(
                &entry.setting.0,
                Setting::Select { value, .. } if value.as_ref() == "Glow"
            )),
            "volume" => assert!(matches!(
                &entry.setting.0,
                Setting::I32Range { value: 65, .. }
            )),
            "snooze" => assert!(matches!(
                &entry.setting.0,
                Setting::I32Range { value: 7, .. }
            )),
            _ => unreachable!(),
        }
        assert!(frames.with_command([0x14, 0x01]).last().is_some());
        current = wait_for(&service, |view| view.revision > previous);
    }
    assert_eq!(
        frames.bodies([0x14, 0x81]).last(),
        Some(&vec![0x02, 0x01, 0xC2, 0x01, 0x44, 0x01, 0x41, 0x07]),
        "the final edit encodes the confirmed alarm fields in the measured body"
    );
    assert_ne!(
        current.revision, ready.revision,
        "every targeted write publishes its confirmed report"
    );

    // Two more creates fill the five-record legacy list. The create action
    // disappears and a submitted create is refused before a frame.
    for _ in 0..2 {
        let previous = current.revision;
        expect_applied(write_setting(
            &service,
            &current,
            "createAlarm",
            &bool_json(true),
        ));
        current = wait_for(&service, |view| view.revision > previous);
    }
    assert!(catalog_entry(&current, "alarm5Time").is_some());
    assert!(
        catalog_entry(&current, "createAlarm").is_none(),
        "a full list offers no create action that the core would refuse"
    );
    let before = frames.count();
    assert_eq!(
        write_setting(&service, &current, "createAlarm", &bool_json(true)),
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting,
        }
    );
    assert_eq!(
        frames.count(),
        before,
        "a full-list create refusal sends no frame"
    );

    let deleted = expect_applied(write_setting(
        &service,
        &current,
        "deleteAlarm5",
        &bool_json(true),
    ));
    assert_eq!(
        frames.bodies([0x14, 0x82]).last(),
        Some(&vec![4]),
        "deleting the fifth alarm carries its position id"
    );
    assert!(
        deleted
            .catalog
            .iter()
            .all(|entry| !entry.setting_id.0.to_string().starts_with("alarm5")),
        "the confirmed list no longer publishes the deleted record"
    );
    assert!(
        deleted
            .catalog
            .iter()
            .any(|entry| entry.setting_id.0.to_string() == "createAlarm"),
        "a freed slot makes the create action available again"
    );
    let _ = service.close_session();
}

#[test]
fn d1301_unknown_timer_enable_hides_timer_and_duration_before_a_frame() {
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| {
        rewrite_frame_body_byte(bytes, [0x15, 0x03], 0, 2);
    });
    let (service, frames) = open_recorded(
        RewriteProvider {
            inner: VirtualD1301,
            rewrite,
        },
        model_target(),
    );
    let ready = wait_for_ready(&service);
    assert!(
        catalog_entry(&ready, "autoStopTimer").is_none()
            && catalog_entry(&ready, "autoStopTimerDuration").is_none(),
        "an unknown timer enable byte exposes neither control nor duration"
    );
    assert!(
        catalog_entry(&ready, "createAlarm").is_some(),
        "the independent alarm report remains available"
    );
    let before = frames.count();
    for (id, value) in [
        ("autoStopTimer", bool_json(true)),
        ("autoStopTimerDuration", i32_json(45)),
    ] {
        assert_eq!(
            write_setting(&service, &ready, id, &value),
            ModularWriteResult::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            },
            "{id} has no confirmed row for an unknown timer flag"
        );
    }
    assert_eq!(
        frames.count(),
        before,
        "the missing timer rows are refused before a frame"
    );
    let _ = service.close_session();
}

#[test]
fn d1301_unanswered_targeted_report_times_out_to_absent_rows_and_a_new_session_has_no_stale_readout()
 {
    let service = ModularSessionService::new();
    service
        .open_with(VirtualD1301, model_target())
        .expect("open the first D1301 session");
    let ready = wait_for_ready(&service);
    assert_eq!(
        catalog_entry(&ready, "autoStopTimer").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: false })
    );
    expect_applied(write_setting(
        &service,
        &ready,
        "autoStopTimer",
        &bool_json(true),
    ));
    let updated = wait_for(&service, |view| view.revision > ready.revision);
    assert_eq!(
        catalog_entry(&updated, "autoStopTimer").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: true })
    );
    service
        .close_session()
        .expect("close the first D1301 session");

    // The timer reply is withheld. The read times out; no old timer value
    // from the previous session may survive, while the alarms still arrive.
    service
        .open_with(
            DropInboundCommand {
                inner: VirtualD1301,
                command: [0x15, 0x03],
            },
            model_target(),
        )
        .expect("open the D1301 session with an unanswered timer report");
    let without_timer = wait_for_ready(&service);
    assert!(
        without_timer.session_token > ready.session_token,
        "the reopened session has a fresh token"
    );
    assert!(
        catalog_entry(&without_timer, "autoStopTimer").is_none()
            && catalog_entry(&without_timer, "autoStopTimerDuration").is_none(),
        "a timed-out timer report has no value and does not inherit the previous session's readout"
    );
    assert!(catalog_entry(&without_timer, "createAlarm").is_some());
    service
        .close_session()
        .expect("close the unanswered-timer session");

    // The next fresh session resets the readout before reading its own reports.
    service
        .open_with(VirtualD1301, model_target())
        .expect("open the fresh D1301 session");
    let fresh = wait_for_ready(&service);
    assert_eq!(
        catalog_entry(&fresh, "autoStopTimer").map(|entry| entry.setting.0.clone()),
        Some(Setting::Toggle { value: false }),
        "a new session starts from its own empty readout and confirmed timer"
    );
    let _ = service.close_session();
}

#[test]
fn d1301_sleep_audio_mismatch_is_reported_by_the_service() {
    // Once the post-sleep action reports PlayLocal, corrupt the enable byte of
    // the same state frame to an unknown value. The action write itself matches
    // its own field (and therefore succeeds), but the two-field sleep choice no
    // longer matches the request: the shared orchestration must report Mismatch.
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| {
        if bytes.get(5..7) == Some([0x01, 0x01].as_slice()) && bytes.get(9 + 144) == Some(&1) {
            rewrite_frame_body_byte(bytes, [0x01, 0x01], 148, 2);
        }
    });
    let (service, frames) = open_recorded(
        RewriteProvider {
            inner: VirtualD1301,
            rewrite,
        },
        model_target(),
    );
    let ready = wait_for_ready(&service);
    let result = write_setting(
        &service,
        &ready,
        "autoSwitchOnceAsleep",
        &string_json("PlayLocalAudio"),
    );
    assert_eq!(
        result,
        ModularWriteResult::SleepAudioMismatch {
            requested: Some(ModularPostSleepAudio::PlayLocal),
            observed: Some(ModularSleepAudio {
                enabled: None,
                action: ModularPostSleepAudio::PlayLocal,
            }),
        }
    );
    assert_eq!(
        frames.bodies(SLEEP_CONTROL_COMMAND),
        vec![vec![0xFF, 0xFF, 0xFF, 1]],
        "the post-sleep action frame was sent before the contradictory report"
    );
    let _ = service.close_session();
}

#[test]
fn a3951_is_distinct_from_a3949_and_publishes_only_its_shared_catalog() {
    let (service, _frames) = open_recorded(VirtualA3951, model_target());
    let ready = wait_for_ready(&service);
    let snapshot = snapshot_of(&ready);
    assert_eq!(
        snapshot.model, "A3951",
        "the separate identity response selects A3951, not the 88-byte A3949 overlap"
    );
    for present in [
        "ambientSoundMode",
        "noiseCancelingMode",
        "transparencyMode",
        "customNoiseCanceling",
        "ldac",
        "wearingDetection",
        "touchTone",
        "resetButtonsToDefault",
        "volumeAdjustments",
    ] {
        assert!(
            catalog_entry(&ready, present).is_some(),
            "the A3951 catalog contains {present}"
        );
    }
    for absent in ["gamingMode", "noiseCanceling", "serialNumber"] {
        assert!(
            catalog_entry(&ready, absent).is_none(),
            "the A3951 must not inherit the A3949/A3954 row {absent}"
        );
    }
    let curve = catalog_entry(&ready, "volumeAdjustments").expect("the A3951 curve");
    assert!(
        matches!(
            &curve.setting.0,
            Setting::Equalizer {
                read_only: false,
                ..
            }
        ),
        "the A3951 supports a custom equalizer write"
    );
    let _ = service.close_session();
}
