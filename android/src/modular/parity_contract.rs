//! Shared virtual-acceptance harness for Android A6.1 (#465).
//!
//! Model tickets #466–#470 add their own `#[cfg(test)]` test modules under
//! `android/src/modular/` and reuse these helpers: a virtual transport feeds the
//! real `ModularSessionService`/`SessionRunner`/`SessionHandle` bridge, the
//! recorder captures the frames the bridge sent, and `SnapshotVariant` states
//! explicitly which capabilities may be absent for one state variant. Nothing
//! here looks up a global "allowed missing" list: every catalog expectation
//! names the state variant it describes, and the baseline expectation is one
//! such variant, not a default for all states.

use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{D1202_SERVICE_ID, D1202C_SERVICE_ID};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::VirtualSoundcoreDevice;

use super::{
    catalog::ModularCatalogEntry,
    service::{ModularSessionService, virtual_a3954_target},
    types::{ModularConnection, ModularSessionView, ModularSnapshot, ModularWriteResult},
};

const READY_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Clone, Default)]
pub struct SentFrames(pub Arc<Mutex<Vec<Vec<u8>>>>);

impl SentFrames {
    pub fn push(&self, data: &[u8]) {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .push(data.to_vec());
    }

    pub fn count(&self) -> usize {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .len()
    }

    /// Frames whose command part (after the nine-byte header) is `command`.
    pub fn with_command(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .iter()
            .filter(|frame| frame.get(5..7) == Some(command.as_slice()))
            .cloned()
            .collect()
    }

    /// The checksummed frame body of every recorded frame with `command`.
    pub fn bodies(&self, command: [u8; 2]) -> Vec<Vec<u8>> {
        self.with_command(command)
            .iter()
            .map(|frame| {
                assert!(
                    frame.len() >= 10,
                    "a complete checksummed frame: {frame:02x?}"
                );
                frame[9..frame.len() - 1].to_vec()
            })
            .collect()
    }
}

pub struct RecordingProvider<P> {
    pub inner: P,
    pub frames: SentFrames,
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

pub type RewriteFn = dyn Fn(&mut [u8]) + Send + Sync;

pub struct RewriteProvider<P> {
    pub inner: P,
    pub rewrite: Arc<RewriteFn>,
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
    fn service_uuid(&self) -> Option<[u8; 16]> {
        self.inner.service_uuid()
    }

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

/// Rewrites one body byte of an inbound state frame and fixes its checksum.
pub fn rewrite_state_body_byte(bytes: &mut [u8], body_offset: usize, value: u8) {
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

/// Object-safe forwarding wrapper so one table can name all 40 mock providers.
pub struct BoxedProvider(pub Box<dyn TransportProvider>);

#[async_trait]
impl TransportProvider for BoxedProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        self.0.connect(target).await
    }
}

/// The connection target the baseline virtual case uses for `code`.
pub fn parity_target(code: &str) -> ConnectTarget {
    if code == "A3954" {
        return virtual_a3954_target();
    }
    let target = ConnectTarget {
        mac: RedactedMac::from_octets([0; 6]),
        service: None,
    };
    match code {
        "D1202" => target.with_service(D1202_SERVICE_ID),
        "D1202C" => target.with_service(D1202C_SERVICE_ID),
        _ => target,
    }
}

pub fn wait_for(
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

pub fn wait_for_ready(service: &ModularSessionService) -> ModularSessionView {
    wait_for(service, |view| {
        matches!(view.connection, ModularConnection::Ready { .. })
    })
}

pub fn snapshot_of(view: &ModularSessionView) -> &ModularSnapshot {
    match &view.connection {
        ModularConnection::Ready { snapshot } => snapshot,
        other => panic!("expected a ready snapshot, got {other:?}"),
    }
}

pub fn catalog_entry<'a>(
    snapshot: &'a ModularSnapshot,
    setting_id: &str,
) -> Option<&'a ModularCatalogEntry> {
    snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == setting_id)
}

pub fn bool_json(value: bool) -> String {
    format!("{{\"type\":\"bool\",\"value\":{value}}}")
}

pub fn string_json(value: &str) -> String {
    serde_json::json!({"type": "string", "value": value}).to_string()
}

pub fn i32_json(value: i32) -> String {
    format!("{{\"type\":\"i32\",\"value\":{value}}}")
}

pub fn write_setting(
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

pub struct OpenCase {
    pub service: Arc<ModularSessionService>,
    pub frames: SentFrames,
    pub _profile_directory: tempfile::TempDir,
    pub ready: ModularSessionView,
}

/// Opens a service over `provider` with a recording virtual transport.
pub fn open_case_with(
    provider: impl TransportProvider + 'static,
    target: ConnectTarget,
) -> OpenCase {
    open_recording(provider, target, SentFrames::default())
}

pub fn open_recording(
    provider: impl TransportProvider + 'static,
    target: ConnectTarget,
    frames: SentFrames,
) -> OpenCase {
    let service = ModularSessionService::new();
    let directory = tempfile::tempdir().expect("a temporary profile directory");
    service.set_profile_store(directory.path().join("profiles.json").display().to_string());
    service
        .open_with(
            RecordingProvider {
                inner: provider,
                frames: frames.clone(),
            },
            target,
        )
        .unwrap_or_else(|error| panic!("the session opens over its virtual transport: {error:?}"));
    let ready = wait_for_ready(&service);
    OpenCase {
        service,
        frames,
        _profile_directory: directory,
        ready,
    }
}

/// Opens a fixed A3954 state whose four measured sound-mode control bytes
/// (`mode`, `position`, `airplane update`, `wind bits`) are `controls`.
pub fn open_a3954_with_controls(controls: [u8; 4]) -> OpenCase {
    open_case_with(
        VirtualSoundcoreDevice::with_a3954_sound_mode_controls(controls),
        parity_target("A3954"),
    )
}

/// Explicit absence contract for one named virtual state variant.
///
/// `expected_absent` are capabilities intentionally absent for this variant.
/// `presentation_omitted` are capabilities whose reference rows are omitted by
/// the shared client presentation rule in this variant. There is deliberately
/// no global/code-only lookup: a caller testing another state variant must
/// construct its own expectation with both lists spelled out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapshotVariant {
    model: String,
    variant: String,
    expected_absent: BTreeSet<String>,
    presentation_omitted: BTreeSet<String>,
}

impl SnapshotVariant {
    pub fn new(
        model: impl Into<String>,
        variant: impl Into<String>,
        expected_absent: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            model: model.into(),
            variant: variant.into(),
            expected_absent: expected_absent.into_iter().map(Into::into).collect(),
            presentation_omitted: BTreeSet::new(),
        }
    }

    pub fn with_presentation_omitted(
        mut self,
        ids: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.presentation_omitted = ids.into_iter().map(Into::into).collect();
        self
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn variant(&self) -> &str {
        &self.variant
    }

    pub fn expected_absent(&self) -> &BTreeSet<String> {
        &self.expected_absent
    }
}

/// Validates a catalog's missing reference capabilities against one explicit
/// state-variant contract. An undeclared absence is always an error; a
/// declared absence that appears is also an error, so the contract is exact.
pub fn validate_catalog_absence(
    expectation: &SnapshotVariant,
    reference_ids: &BTreeSet<String>,
    actual_ids: &BTreeSet<String>,
) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let model = expectation.model.trim();
    let variant = expectation.variant.trim();
    if model.is_empty() {
        errors.push("snapshot variant needs a model code".to_owned());
    }
    if variant.is_empty() {
        errors.push(format!(
            "{}/<unnamed>: snapshot variant needs a non-empty state-variant name",
            if model.is_empty() { "<model>" } else { model }
        ));
    }
    for id in &expectation.expected_absent {
        if !reference_ids.contains(id) {
            errors.push(format!(
                "{model}/{variant}: expected absent capability {id} is not in the reference snapshot"
            ));
        }
    }
    for id in &expectation.presentation_omitted {
        if !reference_ids.contains(id) {
            errors.push(format!(
                "{model}/{variant}: presentation omission {id} is not in the reference snapshot"
            ));
        }
        if expectation.expected_absent.contains(id) {
            errors.push(format!(
                "{model}/{variant}: {id} is declared both expected absent and presentation omitted; name one reason"
            ));
        }
    }
    for id in reference_ids {
        if actual_ids.contains(id) {
            continue;
        }
        if expectation.expected_absent.contains(id) || expectation.presentation_omitted.contains(id)
        {
            continue;
        }
        errors.push(format!(
            "{model}/{variant}: {id} is missing from the catalog without an explicit expected-absent or presentation entry for this state variant"
        ));
    }
    for id in &expectation.expected_absent {
        if actual_ids.contains(id) {
            errors.push(format!(
                "{model}/{variant}: {id} is declared explicitly absent but appears in the catalog"
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

pub fn assert_catalog_absence(
    expectation: &SnapshotVariant,
    reference_ids: &BTreeSet<String>,
    actual_ids: &BTreeSet<String>,
) {
    if let Err(errors) = validate_catalog_absence(expectation, reference_ids, actual_ids) {
        panic!("catalog absence contract failed:\n{}", errors.join("\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::{SnapshotVariant, validate_catalog_absence};
    use std::collections::BTreeSet;

    fn ids(values: &[&str]) -> BTreeSet<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn a_variant_allows_only_its_explicit_expected_absences() {
        let reference = ids(&["autoPowerOff", "ambientSoundMode", "touchTone"]);
        let actual = ids(&["ambientSoundMode", "touchTone"]);
        let variant = SnapshotVariant::new("A3028", "67-byte-auto-power-off", ["autoPowerOff"]);
        assert_eq!("A3028", variant.model());
        assert_eq!("67-byte-auto-power-off", variant.variant());
        assert_eq!(&ids(&["autoPowerOff"]), variant.expected_absent());
        assert_eq!(
            Ok(()),
            validate_catalog_absence(&variant, &reference, &actual)
        );
    }

    #[test]
    fn an_undeclared_missing_capability_is_rejected() {
        let reference = ids(&["autoPowerOff", "ambientSoundMode", "touchTone"]);
        let actual = ids(&["ambientSoundMode"]);
        let variant = SnapshotVariant::new("A3028", "67-byte-auto-power-off", ["autoPowerOff"]);
        let errors = validate_catalog_absence(&variant, &reference, &actual)
            .expect_err("touchTone is missing without an explicit expectation");
        assert!(
            errors.iter().any(|error| error.contains("touchTone")),
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .any(|error| error.contains("67-byte-auto-power-off")),
            "{errors:?}"
        );
    }

    #[test]
    fn a_declared_absent_capability_that_appears_is_rejected() {
        let reference = ids(&["autoPowerOff", "ambientSoundMode"]);
        let actual = ids(&["autoPowerOff", "ambientSoundMode"]);
        let variant =
            SnapshotVariant::new("A3028", "60-byte-without-extra-fields", ["autoPowerOff"]);
        let errors = validate_catalog_absence(&variant, &reference, &actual)
            .expect_err("a present capability contradicts the declared absence");
        assert!(
            errors
                .iter()
                .any(|error| error.contains("declared") && error.contains("autoPowerOff")),
            "{errors:?}"
        );
    }

    #[test]
    fn a_declared_absence_must_name_a_reference_capability() {
        let reference = ids(&["ambientSoundMode"]);
        let actual = ids(&["ambientSoundMode"]);
        let variant = SnapshotVariant::new("A3028", "bad-absence", ["autoPowerOff"]);
        let errors = validate_catalog_absence(&variant, &reference, &actual)
            .expect_err("autoPowerOff is not in the reference snapshot");
        assert!(
            errors
                .iter()
                .any(|error| error.contains("not in the reference")),
            "{errors:?}"
        );
    }

    #[test]
    fn a_variant_needs_a_name_and_model() {
        let reference = ids(&["ambientSoundMode"]);
        let actual = ids(&["ambientSoundMode"]);
        let variant = SnapshotVariant::new(" ", "", Vec::<String>::new());
        let errors = validate_catalog_absence(&variant, &reference, &actual)
            .expect_err("the variant must be identified");
        assert!(
            errors.iter().any(|error| error.contains("model")),
            "{errors:?}"
        );
        assert!(
            errors.iter().any(|error| error.contains("variant")),
            "{errors:?}"
        );
    }

    #[test]
    fn a_presentation_omission_is_explicit_and_not_a_global_allowance() {
        let reference = ids(&["leftSinglePress", "rightSinglePress", "ambientSoundMode"]);
        let actual = ids(&["ambientSoundMode"]);
        let variant =
            SnapshotVariant::new("A3931", "buttons-disabled-baseline", Vec::<String>::new())
                .with_presentation_omitted(["leftSinglePress", "rightSinglePress"]);
        assert_eq!(
            Ok(()),
            validate_catalog_absence(&variant, &reference, &actual)
        );

        let unexplained = SnapshotVariant::new("A3931", "buttons-enabled", Vec::<String>::new());
        assert!(validate_catalog_absence(&unexplained, &reference, &actual).is_err());
    }

    #[test]
    fn identical_absence_and_presentation_omission_is_ambiguous() {
        let reference = ids(&["leftSinglePress", "ambientSoundMode"]);
        let actual = ids(&["ambientSoundMode"]);
        let variant = SnapshotVariant::new("A3931", "ambiguous", ["leftSinglePress"])
            .with_presentation_omitted(["leftSinglePress"]);
        let errors = validate_catalog_absence(&variant, &reference, &actual)
            .expect_err("one absence needs one explicit reason");
        assert!(
            errors.iter().any(|error| error.contains("both")),
            "{errors:?}"
        );
    }
}
