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
    SharedVirtualSoundcoreDevice, VirtualA3062, VirtualA3876, VirtualA3909, VirtualA3949,
    VirtualA3951, VirtualD1301, VirtualSoundcoreDevice, VirtualUnknownIdentity,
};
use openscq30_lib::settings::Setting;

use super::{
    catalog::{ModularCatalogEntry, ModularSettingKind},
    service::{ModularSessionService, virtual_a3954_target},
    types::{
        ModularCommandFailure, ModularConnection, ModularPeerAction, ModularPostSleepAudio,
        ModularRejection, ModularSessionFailure, ModularSessionView, ModularSleepAudio,
        ModularSnapshot, ModularTransportFailure, ModularWriteResult,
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
        !lower.contains("synthetic") && !lower.contains("peer one") && !lower.contains("peer two"),
        "peer names must not cross the boundary: {rendered}"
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
            .expect("the pilot LDAC projection reports the flag")
            .enabled,
        "the catalog row and the pilot projection read the same confirmed state"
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
    let first = initial[0];
    let second = initial[1];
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
                        && peers[0] == super::types::ModularPeer { id: second.id, connected: true }
                        && peers[1] == super::types::ModularPeer { id: first.id, connected: true }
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

    // The first source now sits second. Forgetting it by its unchanged token
    // removes that source, not the source which now occupies its old position.
    let forgotten = write_peer(&service, &reordered, first.id, ModularPeerAction::Forget);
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
                    peers == [super::types::ModularPeer { id: second.id, connected: true }]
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
    let selected = peers[1];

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
                failure: ModularCommandFailure::Unconfirmed,
            }
        ),
        "the pre-read no longer holds the selected identity, so the action is unconfirmed: {replaced:?}"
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
    let active = peers[0];
    let remembered = peers[1];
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
                            },
                            super::types::ModularPeer {
                                id: remembered.id,
                                connected: false,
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
                            },
                            super::types::ModularPeer {
                                id: remembered.id,
                                connected: false,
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
        "forget is confirmed by the remaining list: {forgotten:?}"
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
