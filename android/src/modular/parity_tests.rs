//! A6 (#431) parity checks at the Android/UniFFI boundary for all 40 public model codes.
//!
//! Every case opens the same `ModularSessionService` the Android client uses over the
//! model's virtual transport. The reference for the capability set, types, options and
//! ranges is the committed legacy demo snapshot (`docs/model-parity-android-legacy-demo.json`);
//! the only rows that may differ are the independently tracked shared-surface capability
//! gaps in `docs/model-parity-android.json`, rows hidden/disabled by the shared client
//! presentation rule, and the explicit state-backed shared-catalog additions listed below.
//! The outbound frame recorder checks that every typed refusal happens before a frame,
//! and that a round-trip write really reaches the transport and is confirmed by fresh state.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_models::{D1202_SERVICE_ID, D1202C_SERVICE_ID};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::{
    VirtualA3004, VirtualA3005, VirtualA3027, VirtualA3028, VirtualA3029, VirtualA3030,
    VirtualA3031, VirtualA3033, VirtualA3035, VirtualA3040, VirtualA3062, VirtualA3116,
    VirtualA3330, VirtualA3388, VirtualA3876, VirtualA3909, VirtualA3926, VirtualA3930,
    VirtualA3931, VirtualA3933, VirtualA3935, VirtualA3936, VirtualA3939, VirtualA3944,
    VirtualA3945, VirtualA3947, VirtualA3948, VirtualA3949, VirtualA3951, VirtualA3952,
    VirtualA3953, VirtualA3955, VirtualA3957, VirtualA3959, VirtualA3968, VirtualD1101,
    VirtualD1202, VirtualD1202C, VirtualD1301, VirtualSoundcoreDevice,
};
use openscq30_lib::settings::{Select, Setting};

use super::{
    catalog::{ModularCatalogEntry, ModularSettingKind},
    service::{ModularSessionService, virtual_a3954_target},
    types::{
        ModularConnection, ModularRejection, ModularSessionView, ModularSnapshot,
        ModularWriteResult,
    },
};
use crate::{
    client::{ClientSettingAvailability, ClientSettingControl, client_settings_presentation},
    serializable,
    serializable::AvailabilityReason,
};

const READY_TIMEOUT: Duration = Duration::from_secs(20);
const EXPECTED_MODELS: [&str; 40] = [
    "A3004", "A3005", "A3027", "A3028", "A3029", "A3030", "A3031", "A3033", "A3035", "A3040",
    "A3062", "A3116", "A3330", "A3388", "A3876", "A3909", "A3926", "A3930", "A3931", "A3933",
    "A3935", "A3936", "A3939", "A3944", "A3945", "A3947", "A3948", "A3949", "A3951", "A3952",
    "A3953", "A3954", "A3955", "A3957", "A3959", "A3968", "D1101", "D1202", "D1202C", "D1301",
];

/// State-backed rows of the shared catalog that were not part of the legacy Android
/// demo inventory. They are deliberately named per model so a new unexpected row
/// fails the snapshot comparison instead of slipping in silently.
const SHARED_CATALOG_ADDITIONS: &[(&str, &[&str])] = &[
    ("A3116", &["voicePrompt"]),
    ("A3909", &["twsStatus"]),
    ("A3944", &["customEqualizerProfile", "twsStatus"]),
    ("A3947", &["windNoiseDetected"]),
    ("A3954", &["manualNoiseCanceling"]),
    ("A3959", &["gamingMode"]),
    (
        "D1301",
        &[
            "alarm1Enabled",
            "alarm1Repeat",
            "alarm1SnoozeDuration",
            "alarm1Time",
            "alarm1Volume",
            "alarm1WakeUpTune",
            "alarm2Enabled",
            "alarm2Repeat",
            "alarm2SnoozeDuration",
            "alarm2Time",
            "alarm2Volume",
            "alarm2WakeUpTune",
            "deleteAlarm1",
            "deleteAlarm2",
        ],
    ),
];

#[derive(Clone, Default)]
struct SentFrames(Arc<Mutex<Vec<Vec<u8>>>>);

impl SentFrames {
    fn push(&self, data: &[u8]) {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .push(data.to_vec());
    }

    fn count(&self) -> usize {
        self.0
            .lock()
            .expect("the recorded frames are never poisoned")
            .len()
    }
}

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

type RewriteFn = dyn Fn(&mut [u8]) + Send + Sync;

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

/// Rewrites one body byte of an inbound state frame and fixes its checksum.
fn rewrite_state_body_byte(bytes: &mut [u8], body_offset: usize, value: u8) {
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
struct BoxedProvider(Box<dyn TransportProvider>);

#[async_trait]
impl TransportProvider for BoxedProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        self.0.connect(target).await
    }
}

fn provider_for(code: &str) -> Box<dyn TransportProvider> {
    match code {
        "A3004" => Box::new(VirtualA3004),
        "A3005" => Box::new(VirtualA3005),
        "A3027" => Box::new(VirtualA3027),
        "A3028" => Box::new(VirtualA3028),
        "A3029" => Box::new(VirtualA3029),
        "A3030" => Box::new(VirtualA3030),
        "A3031" => Box::new(VirtualA3031),
        "A3033" => Box::new(VirtualA3033),
        "A3035" => Box::new(VirtualA3035),
        "A3040" => Box::new(VirtualA3040),
        "A3062" => Box::new(VirtualA3062),
        "A3116" => Box::new(VirtualA3116),
        "A3330" => Box::new(VirtualA3330),
        "A3388" => Box::new(VirtualA3388),
        "A3876" => Box::new(VirtualA3876),
        "A3909" => Box::new(VirtualA3909),
        "A3926" => Box::new(VirtualA3926),
        "A3930" => Box::new(VirtualA3930),
        "A3931" => Box::new(VirtualA3931),
        "A3933" => Box::new(VirtualA3933),
        "A3935" => Box::new(VirtualA3935),
        "A3936" => Box::new(VirtualA3936),
        "A3939" => Box::new(VirtualA3939),
        "A3944" => Box::new(VirtualA3944),
        "A3945" => Box::new(VirtualA3945),
        "A3947" => Box::new(VirtualA3947),
        "A3948" => Box::new(VirtualA3948),
        "A3949" => Box::new(VirtualA3949),
        "A3951" => Box::new(VirtualA3951),
        "A3952" => Box::new(VirtualA3952),
        "A3953" => Box::new(VirtualA3953),
        "A3954" => Box::new(VirtualSoundcoreDevice),
        "A3955" => Box::new(VirtualA3955),
        "A3957" => Box::new(VirtualA3957),
        "A3959" => Box::new(VirtualA3959),
        "A3968" => Box::new(VirtualA3968),
        "D1101" => Box::new(VirtualD1101),
        "D1202" => Box::new(VirtualD1202),
        "D1202C" => Box::new(VirtualD1202C),
        "D1301" => Box::new(VirtualD1301),
        other => panic!("there is no virtual provider for {other}"),
    }
}

fn target_for(code: &str) -> ConnectTarget {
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

fn snapshot_of(view: &ModularSessionView) -> &ModularSnapshot {
    match &view.connection {
        ModularConnection::Ready { snapshot } => snapshot,
        other => panic!("expected a ready snapshot, got {other:?}"),
    }
}

fn catalog_entry<'a>(
    snapshot: &'a ModularSnapshot,
    setting_id: &str,
) -> Option<&'a ModularCatalogEntry> {
    snapshot
        .catalog
        .iter()
        .find(|entry| entry.setting_id.0.to_string() == setting_id)
}

fn bool_json(value: bool) -> String {
    format!("{{\"type\":\"bool\",\"value\":{value}}}")
}

fn string_json(value: &str) -> String {
    serde_json::json!({"type": "string", "value": value}).to_string()
}

fn i32_json(value: i32) -> String {
    format!("{{\"type\":\"i32\",\"value\":{value}}}")
}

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

struct OpenCase {
    service: Arc<ModularSessionService>,
    frames: SentFrames,
    _profile_directory: tempfile::TempDir,
    ready: ModularSessionView,
}

fn open_case(code: &str) -> OpenCase {
    let frames = SentFrames::default();
    let service = ModularSessionService::new();
    let directory = tempfile::tempdir().expect("a temporary profile directory");
    service.set_profile_store(directory.path().join("profiles.json").display().to_string());
    service
        .open_with(
            RecordingProvider {
                inner: BoxedProvider(provider_for(code)),
                frames: frames.clone(),
            },
            target_for(code),
        )
        .unwrap_or_else(|error| panic!("{code} opens over its virtual transport: {error:?}"));
    let ready = wait_for_ready(&service);
    OpenCase {
        service,
        frames,
        _profile_directory: directory,
        ready,
    }
}

/// Opens the A3909 capture with the TWS status rewritten to a connected pair, the
/// only state in which the shared catalog admits its equalizer rows.
fn open_a3909_with_connected_pair() -> OpenCase {
    let frames = SentFrames::default();
    let service = ModularSessionService::new();
    let directory = tempfile::tempdir().expect("a temporary profile directory");
    service.set_profile_store(directory.path().join("profiles.json").display().to_string());
    let rewrite: Arc<RewriteFn> = Arc::new(|bytes| rewrite_state_body_byte(bytes, 1, 1));
    service
        .open_with(
            RecordingProvider {
                inner: RewriteProvider {
                    inner: BoxedProvider(provider_for("A3909")),
                    rewrite,
                },
                frames: frames.clone(),
            },
            target_for("A3909"),
        )
        .expect("the A3909 opens over its virtual transport");
    let ready = wait_for_ready(&service);
    OpenCase {
        service,
        frames,
        _profile_directory: directory,
        ready,
    }
}

fn fixture_json() -> serde_json::Value {
    serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../docs/model-parity-android-legacy-demo.json"
        ))
        .expect("the committed legacy demo snapshot is readable"),
    )
    .expect("the legacy demo snapshot is valid JSON")
}

fn matrix_json() -> serde_json::Value {
    serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../docs/model-parity-android.json"
        ))
        .expect("the committed Android matrix is readable"),
    )
    .expect("the Android matrix is valid JSON")
}

fn strings(value: &serde_json::Value, key: &str) -> Vec<String> {
    value[key]
        .as_array()
        .unwrap_or_else(|| panic!("{key} is an array"))
        .iter()
        .map(|item| item.as_str().expect("a string item").to_owned())
        .collect()
}

fn reference_options(value: &serde_json::Value) -> Vec<String> {
    value["options"]
        .as_array()
        .unwrap_or_else(|| panic!("options is an array"))
        .iter()
        .map(|item| item.as_str().expect("an option").to_owned())
        .collect()
}

fn expected_reference_options(code: &str, id: &str, reference: &serde_json::Value) -> Vec<String> {
    let mut options = reference_options(reference);
    // A3954's legacy mode list includes AirplaneMode, but `airplaneMode` is a
    // declared shared-surface gap (EXC-012); the shared catalog only offers
    // options whose Android capability is confirmed, so the option is absent.
    if code == "A3954" && id == "ambientSoundMode" {
        options.retain(|option| option != "AirplaneMode");
    }
    options
}

fn actual_options(setting: &Select) -> Vec<String> {
    setting
        .options
        .iter()
        .map(|option| option.to_string())
        .collect()
}

fn sorted(mut values: Vec<String>) -> Vec<String> {
    values.sort();
    values
}

fn reference_i16_vec(value: &serde_json::Value) -> Vec<i16> {
    value
        .as_array()
        .expect("an array of numbers")
        .iter()
        .map(|item| item.as_i64().expect("a number") as i16)
        .collect()
}

fn reference_i32(value: &serde_json::Value, key: &str) -> i32 {
    i32::try_from(
        value[key]
            .as_i64()
            .unwrap_or_else(|| panic!("{key} is an integer")),
    )
    .expect("a 32-bit value")
}

/// Compares one boundary row with the independent legacy demo snapshot: type,
/// options, ranges, bands and the few values the snapshot records.
fn assert_reference_setting(code: &str, id: &str, actual: &Setting, reference: &serde_json::Value) {
    let kind = reference["type"].as_str().expect("a setting type");
    let context = || format!("{code}/{id} ({kind})");
    match kind {
        "toggle" => {
            assert!(
                matches!(actual, Setting::Toggle { .. }),
                "{}: expected Toggle, got {actual:?}",
                context()
            );
        }
        "i32Range" => {
            let Setting::I32Range { setting, .. } = actual else {
                panic!("{}: expected I32Range, got {actual:?}", context());
            };
            let start = reference_i32(reference, "start");
            let end = reference_i32(reference, "end");
            let step = reference_i32(reference, "step");
            assert_eq!(*setting.range.start(), start, "{}: range start", context());
            assert_eq!(*setting.range.end(), end, "{}: range end", context());
            assert_eq!(setting.step, step, "{}: range step", context());
        }
        "select" => {
            // The shared catalog normalizes every button action to an optional
            // select (so an unassigned/disabled button is None). Where the legacy
            // fixture recorded a mandatory Select, the current reference state
            // still carries one of the offered values.
            let (setting, value) = match actual {
                Setting::Select { setting, value } => (setting, Some(value.as_ref())),
                Setting::OptionalSelect { setting, value } => {
                    (setting, value.as_ref().map(|value| value.as_ref()))
                }
                other => panic!("{}: expected Select, got {other:?}", context()),
            };
            let expected_options = expected_reference_options(code, id, reference);
            assert_eq!(
                sorted(actual_options(setting)),
                sorted(expected_options.clone()),
                "{}: options",
                context()
            );
            match value {
                Some(value) => assert!(
                    expected_options.contains(&value.to_string()),
                    "{}: selected value {value} is one of the reference options",
                    context()
                ),
                // The A3945 reference state reports its double/long press
                // buttons disabled; the shared catalog represents that as an
                // absent action (OptionalSelect None) instead of the stale
                // legacy placeholder value.
                None => assert!(
                    matches!(
                        (code, id),
                        (
                            "A3945",
                            "leftDoublePress"
                                | "leftLongPress"
                                | "rightDoublePress"
                                | "rightLongPress"
                        )
                    ),
                    "{}: an unassigned button is a declared A3945 disabled-button state",
                    context()
                ),
            }
        }
        "optionalSelect" => {
            let Setting::OptionalSelect { setting, value } = actual else {
                panic!("{}: expected OptionalSelect, got {actual:?}", context());
            };
            let expected_options = expected_reference_options(code, id, reference);
            assert_eq!(
                sorted(actual_options(setting)),
                sorted(expected_options.clone()),
                "{}: options",
                context()
            );
            if let Some(current) = value {
                assert!(
                    expected_options.contains(&current.to_string()),
                    "{}: {current} is not one of the reference options",
                    context()
                );
            }
        }
        "modifiableSelect" => {
            assert!(
                matches!(actual, Setting::ModifiableSelect { .. }),
                "{}: expected ModifiableSelect, got {actual:?}",
                context()
            );
        }
        "multiSelect" => {
            assert!(
                matches!(actual, Setting::MultiSelect { .. }),
                "{}: expected MultiSelect, got {actual:?}",
                context()
            );
        }
        "multiSelectWithRemove" => {
            assert!(
                matches!(actual, Setting::MultiSelectWithRemove { .. }),
                "{}: expected MultiSelectWithRemove, got {actual:?}",
                context()
            );
        }
        "equalizer" => {
            let Setting::Equalizer { setting, .. } = actual else {
                panic!("{}: expected Equalizer, got {actual:?}", context());
            };
            assert_eq!(
                setting.band_hz.as_ref(),
                reference_i16_vec(&reference["bandHz"])
                    .iter()
                    .map(|value| *value as u16)
                    .collect::<Vec<_>>()
                    .as_slice(),
                "{}: bands",
                context()
            );
            assert_eq!(
                setting.fraction_digits,
                reference_i32(reference, "fractionDigits") as i16,
                "{}: fraction digits",
                context()
            );
            assert_eq!(
                setting.min,
                reference_i32(reference, "min") as i16,
                "{}: min",
                context()
            );
            assert_eq!(
                setting.max,
                reference_i32(reference, "max") as i16,
                "{}: max",
                context()
            );
        }
        "presetEqualizerProfileSelect" => {
            let Setting::PresetEqualizerProfileSelect {
                equalizer,
                select,
                presets,
                ..
            } = actual
            else {
                panic!(
                    "{}: expected PresetEqualizerProfileSelect, got {actual:?}",
                    context()
                );
            };
            assert_eq!(
                equalizer.band_hz.as_ref(),
                reference_i16_vec(&reference["bandHz"])
                    .iter()
                    .map(|value| *value as u16)
                    .collect::<Vec<_>>()
                    .as_slice(),
                "{}: bands",
                context()
            );
            // The shared catalog reports the preset selector on the model's full
            // equalizer scale (-120..134 tenths for most models), while the older
            // legacy demo dump recorded a narrower preset-only range. The shared
            // invariant checked below is that the preset selector and the curve
            // row expose the same model scale; the remaining reference fields are
            // compared here.
            let preset_count = reference["presetCount"].as_u64().expect("presetCount") as usize;
            assert_eq!(presets.len(), preset_count, "{}: preset count", context());
            assert_eq!(
                select.options.len(),
                preset_count,
                "{}: select options",
                context()
            );
        }
        "importString" => assert!(
            matches!(actual, Setting::ImportString { .. }),
            "{}: expected ImportString, got {actual:?}",
            context()
        ),
        "information" => assert!(
            matches!(actual, Setting::Information { .. }),
            "{}: expected Information, got {actual:?}",
            context()
        ),
        "action" => assert!(
            matches!(actual, Setting::Action),
            "{}: expected Action, got {actual:?}",
            context()
        ),
        "hueColorPicker" => assert!(
            matches!(actual, Setting::HueColorPicker { .. }),
            "{}: expected HueColorPicker, got {actual:?}",
            context()
        ),
        other => panic!("{}: unknown reference setting type {other}", context()),
    }
}

fn tws_status(snapshot: &ModularSnapshot) -> Option<String> {
    catalog_entry(snapshot, "twsStatus").and_then(|entry| match &entry.setting.0 {
        Setting::Information { value, .. } => Some(value.clone()),
        _ => None,
    })
}

/// Independent statement of the shared availability rule on the confirmed reference
/// state: the demo state is the one the virtual device reports, not production
/// constants. `TwsStatus=Disconnected` is the one-earbud rule; a read-only
/// equalizer is the model-without-write rule.
fn expected_availability(
    snapshot: &ModularSnapshot,
    id: &str,
    setting: &Setting,
) -> ClientSettingAvailability {
    let one_earbud = tws_status(snapshot).as_deref() == Some("Disconnected");
    if one_earbud
        && matches!(
            id,
            "presetEqualizerProfile" | "customEqualizerProfile" | "volumeAdjustments"
        )
    {
        return ClientSettingAvailability::Unavailable {
            reason: AvailabilityReason::RequiresBothEarbuds,
        };
    }
    if one_earbud && id == "ldac" {
        return ClientSettingAvailability::ReadOnly {
            reason: AvailabilityReason::RequiresBothEarbuds,
        };
    }
    if id == "volumeAdjustments"
        && matches!(
            setting,
            Setting::Equalizer {
                read_only: true,
                ..
            }
        )
    {
        return ClientSettingAvailability::ReadOnly {
            reason: AvailabilityReason::ModelWithoutWrite,
        };
    }
    ClientSettingAvailability::Available
}

/// The shared presentation dependency rule, stated independently over the
/// confirmed reference snapshot (the same rule the legacy facts script applies).
fn expected_control(snapshot: &ModularSnapshot, id: &str) -> Option<ClientSettingControl> {
    if id == "spatialAudioMusicMode"
        && let Some(entry) = catalog_entry(snapshot, "spatialAudioMode")
        && let Setting::Select { value, .. } = &entry.setting.0
        && value.as_ref() != "Music"
    {
        return Some(ClientSettingControl::Hidden);
    }
    let parent = match id {
        "easyChatWaitTime" => "easyChat",
        "limitHighVolumeDbLimit" | "limitHighVolumeRefreshRate" => "limitHighVolume",
        "spatialAudioMode" | "spatialAudioMusicMode" => "spatialAudio",
        _ => return None,
    };
    match catalog_entry(snapshot, parent).map(|entry| &entry.setting.0) {
        Some(Setting::Toggle { value: true }) => None,
        _ => Some(ClientSettingControl::Disabled),
    }
}

fn value_json_for(setting: &Setting) -> String {
    match setting {
        Setting::Toggle { value } => bool_json(!value),
        Setting::Select { setting, value } => {
            let chosen = setting
                .options
                .iter()
                .find(|option| *option != value)
                .unwrap_or_else(|| setting.options.first().expect("a select offers an option"));
            string_json(chosen)
        }
        Setting::OptionalSelect { setting, value } => {
            let chosen = setting
                .options
                .iter()
                .find(|option| Some(option.as_ref()) != value.as_deref())
                .unwrap_or_else(|| {
                    setting
                        .options
                        .first()
                        .expect("an optional select offers an option")
                });
            string_json(chosen)
        }
        Setting::I32Range { setting, value } => {
            let start = *setting.range.start();
            i32_json(if *value == start {
                start.saturating_add(setting.step)
            } else {
                start
            })
        }
        Setting::Equalizer { value, .. } => {
            serde_json::json!({"type": "i16Vec", "value": value}).to_string()
        }
        Setting::PresetEqualizerProfileSelect { select, value, .. } => {
            let chosen = select
                .options
                .iter()
                .find(|option| Some(option.as_ref()) != value.as_deref())
                .unwrap_or_else(|| {
                    select
                        .options
                        .first()
                        .expect("a preset select offers an option")
                });
            string_json(chosen)
        }
        Setting::ModifiableSelect { .. }
        | Setting::MultiSelect { .. }
        | Setting::MultiSelectWithRemove { .. }
        | Setting::Information { .. }
        | Setting::ImportString { .. }
        | Setting::HueColorPicker { .. }
        | Setting::Action
        | Setting::TimeOfDay { .. } => bool_json(true),
    }
}

#[derive(Clone, Debug)]
enum Change {
    Toggle(bool),
    Select(String),
    Optional(Option<String>),
    I32(i32),
    Curve(Vec<i16>),
}

impl Change {
    fn matches(&self, setting: &Setting) -> bool {
        match (self, setting) {
            (Self::Toggle(value), Setting::Toggle { value: actual }) => value == actual,
            (Self::Select(value), Setting::Select { value: actual, .. }) => {
                actual.as_ref() == value
            }
            (Self::Optional(value), Setting::OptionalSelect { value: actual, .. }) => {
                actual.as_deref() == value.as_deref()
            }
            (
                Self::Optional(value),
                Setting::PresetEqualizerProfileSelect { value: actual, .. },
            ) => actual.as_deref() == value.as_deref(),
            (Self::I32(value), Setting::I32Range { value: actual, .. }) => value == actual,
            (Self::Curve(value), Setting::Equalizer { value: actual, .. }) => value == actual,
            _ => false,
        }
    }
}

fn alternative(setting: &Setting) -> Option<(Change, String)> {
    match setting {
        Setting::Toggle { value } => Some((Change::Toggle(!value), bool_json(!value))),
        Setting::Select { setting, value } => setting
            .options
            .iter()
            .find(|option| option.as_ref() != value.as_ref())
            .map(|option| {
                let chosen = option.to_string();
                (Change::Select(chosen.clone()), string_json(&chosen))
            }),
        Setting::OptionalSelect { setting, value } => setting
            .options
            .iter()
            .find(|option| Some(option.as_ref()) != value.as_deref())
            .map(|option| {
                let chosen = option.to_string();
                (Change::Optional(Some(chosen.clone())), string_json(&chosen))
            }),
        Setting::I32Range { setting, value } => {
            let start = *setting.range.start();
            let end = *setting.range.end();
            let candidate = if *value != start {
                start
            } else {
                start.saturating_add(setting.step)
            };
            (candidate != *value && candidate >= start && candidate <= end)
                .then(|| (Change::I32(candidate), i32_json(candidate)))
        }
        Setting::Equalizer {
            setting,
            read_only: false,
            value,
        } if !value.is_empty() => {
            let mut changed = value.clone();
            let delta = if value[0] < setting.max {
                1
            } else if value[0] > setting.min {
                -1
            } else {
                return None;
            };
            changed[0] = value[0].saturating_add(delta);
            let json = serde_json::json!({"type": "i16Vec", "value": changed}).to_string();
            Some((Change::Curve(changed), json))
        }
        _ => None,
    }
}

const PREFERRED_ROUND_TRIP_IDS: &[&str] = &[
    "ambientSoundMode",
    "gamingMode",
    "touchTone",
    "wearingDetection",
    "voicePrompt",
    "listeningMode",
    "noiseCanceling",
    "sideTone",
    "lowBatteryPrompt",
    "autoPowerOff",
    "limitHighVolume",
    "windNoiseSuppression",
    "autoSwitchOnceAsleep",
    "easyChat",
    "dualConnections",
    "buttonsEnabled",
    "ldac",
    "touchLock",
    "autoPlayPause",
    "pressSensitivity",
    "spatialAudio",
    "wearingTone",
    "autoStopTimer",
    "volume",
];

fn round_trip_candidates(snapshot: &ModularSnapshot) -> Vec<(String, Change, String, Setting)> {
    let candidate = |entry: &ModularCatalogEntry| {
        if entry.kind != ModularSettingKind::Control
            || entry.availability != ClientSettingAvailability::Available
        {
            return None;
        }
        let (change, json) = alternative(&entry.setting.0)?;
        Some((
            entry.setting_id.0.to_string(),
            change,
            json,
            entry.setting.0.clone(),
        ))
    };
    let mut candidates = Vec::new();
    let mut seen = HashSet::new();
    for id in PREFERRED_ROUND_TRIP_IDS {
        if seen.insert((*id).to_owned())
            && let Some(entry) = catalog_entry(snapshot, id)
            && let Some(found) = candidate(entry)
        {
            candidates.push(found);
        }
    }
    for entry in &snapshot.catalog {
        if seen.insert(entry.setting_id.0.to_string())
            && let Some(found) = candidate(entry)
        {
            candidates.push(found);
        }
    }
    candidates
}

#[test]
fn all_forty_models_match_the_reference_snapshot_availability_and_refuse_gap_rows() {
    let fixture = fixture_json();
    let matrix = matrix_json();
    let gap_map: HashMap<String, BTreeSet<String>> = matrix["models"]
        .as_array()
        .expect("matrix models")
        .iter()
        .map(|model| {
            let code = model["code"].as_str().expect("a model code").to_owned();
            let gaps = model["capabilityGaps"]
                .as_array()
                .expect("capabilityGaps")
                .iter()
                .map(|gap| gap["capability"].as_str().expect("a capability").to_owned())
                .collect();
            (code, gaps)
        })
        .collect();
    let additions: HashMap<&str, &[&str]> = SHARED_CATALOG_ADDITIONS.iter().copied().collect();

    assert_eq!(EXPECTED_MODELS.len(), 40);
    for code in EXPECTED_MODELS {
        let reference = &fixture["models"][code];
        let reference_settings = reference["settings"]
            .as_array()
            .expect("reference settings");
        let reference_ids: BTreeSet<String> = reference_settings
            .iter()
            .map(|setting| setting["id"].as_str().expect("a reference id").to_owned())
            .collect();
        let hidden: BTreeSet<String> = strings(reference, "hidden").into_iter().collect();
        let disabled: BTreeSet<String> = strings(reference, "disabled").into_iter().collect();
        let gaps = gap_map
            .get(code)
            .unwrap_or_else(|| panic!("{code} is in the matrix"));
        let allowed_additions: BTreeSet<String> = additions
            .get(code)
            .copied()
            .unwrap_or(&[])
            .iter()
            .map(|id| (*id).to_owned())
            .collect();

        let open = open_case(code);
        let snapshot = snapshot_of(&open.ready);
        assert_eq!(snapshot.model, code, "{code}: snapshot model");
        let actual: HashMap<String, &ModularCatalogEntry> = snapshot
            .catalog
            .iter()
            .map(|entry| (entry.setting_id.0.to_string(), entry))
            .collect();
        assert_eq!(
            actual.len(),
            snapshot.catalog.len(),
            "{code}: catalog setting ids are unique"
        );

        for entry in &snapshot.catalog {
            let id = entry.setting_id.0.to_string();
            assert_eq!(
                entry.kind,
                match &entry.setting.0 {
                    Setting::Information { .. } => ModularSettingKind::Information,
                    Setting::Action | Setting::ImportString { .. } => ModularSettingKind::Action,
                    _ => ModularSettingKind::Control,
                },
                "{code}/{id}: boundary kind follows the shared setting variant"
            );
            assert_eq!(
                entry.availability,
                expected_availability(snapshot, &id, &entry.setting.0),
                "{code}/{id}: availability follows the shared rule on the confirmed state"
            );
        }

        // The catalog is exactly the legacy reference minus the declared shared-surface
        // gaps and hidden/disabled rows, plus the explicit state-backed additions.
        for id in &reference_ids {
            let Some(entry) = actual.get(id) else {
                assert!(
                    gaps.contains(id) || hidden.contains(id) || disabled.contains(id),
                    "{code}/{id}: missing from the catalog without a declared shared gap or presentation rule"
                );
                continue;
            };
            let reference_setting = reference_settings
                .iter()
                .find(|setting| setting["id"].as_str() == Some(id.as_str()))
                .expect("the reference row exists");
            assert_reference_setting(code, id, &entry.setting.0, reference_setting);
        }
        for (id, entry) in &actual {
            if !reference_ids.contains(id) {
                assert!(
                    allowed_additions.contains(id),
                    "{code}/{id}: unexpected shared-catalog addition ({:?})",
                    entry.setting.0
                );
            }
        }
        for id in &allowed_additions {
            assert!(
                actual.contains_key(id),
                "{code}/{id}: the state-backed addition is published"
            );
        }
        if let (Some(preset), Some(curve)) = (
            actual.get("presetEqualizerProfile"),
            actual.get("volumeAdjustments"),
        ) && let (
            Setting::PresetEqualizerProfileSelect { equalizer, .. },
            Setting::Equalizer { setting, .. },
        ) = (&preset.setting.0, &curve.setting.0)
        {
            assert_eq!(
                equalizer, setting,
                "{code}: the preset selector and the curve row expose one model equalizer scale"
            );
        }

        // Hidden/Disabled are part of the client-boundary presentation contract.
        // The reference rule is evaluated on this confirmed snapshot's values;
        // the legacy demo dump's disabled list reflects its own demo values and
        // is not a valid expectation for the virtual state used here.
        let values: HashMap<String, serializable::Setting> = snapshot
            .catalog
            .iter()
            .map(|entry| (entry.setting_id.0.to_string(), entry.setting.clone()))
            .collect();
        let presentation = client_settings_presentation(values, Vec::new());
        for id in actual.keys() {
            match expected_control(snapshot, id) {
                Some(ClientSettingControl::Hidden) => assert!(
                    matches!(
                        presentation.controls.get(id),
                        Some(ClientSettingControl::Hidden)
                    ),
                    "{code}/{id}: the shared presentation rule marks the row Hidden"
                ),
                Some(ClientSettingControl::Disabled) => assert!(
                    matches!(
                        presentation.controls.get(id),
                        Some(ClientSettingControl::Disabled)
                    ),
                    "{code}/{id}: the shared presentation rule marks the row Disabled"
                ),
                None => assert!(
                    !presentation.controls.contains_key(id),
                    "{code}/{id}: the shared presentation rule keeps the row enabled"
                ),
            }
        }

        // Every shared-surface capability gap is either absent (typed refusal before a
        // frame) or present read-only/unavailable (typed refusal before a frame). Only
        // the three capabilities with an explicit Android confirmation below are present
        // and available.
        let before_gap_checks = open.frames.count();
        for capability in gaps {
            let Some(entry) = actual.get(capability) else {
                let result =
                    write_setting(&open.service, &open.ready, capability, &bool_json(true));
                assert_eq!(
                    result,
                    ModularWriteResult::Rejected {
                        reason: ModularRejection::UnsupportedSetting,
                    },
                    "{code}/{capability}: an absent shared gap is refused as an unsupported setting"
                );
                continue;
            };
            if entry.availability == ClientSettingAvailability::Available {
                assert!(
                    matches!(
                        (code, capability.as_str()),
                        ("A3116", "customEqualizerProfile" | "volumeAdjustments")
                            | ("D1301", "noiseCanceling")
                    ),
                    "{code}/{capability}: a gap row became available without a dedicated Android confirmation"
                );
                continue;
            }
            let result = write_setting(
                &open.service,
                &open.ready,
                capability,
                &value_json_for(&entry.setting.0),
            );
            assert_eq!(
                result,
                ModularWriteResult::Rejected {
                    reason: ModularRejection::UnavailableSetting,
                },
                "{code}/{capability}: a non-available gap row is refused before a frame"
            );
        }
        assert_eq!(
            open.frames.count(),
            before_gap_checks,
            "{code}: typed gap refusals send no frame"
        );
        let _ = open.service.close_session();
    }
}

#[test]
fn all_forty_models_round_trip_a_writable_control_and_restore_it() {
    for code in EXPECTED_MODELS {
        if code == "A3909" {
            let open = open_a3909_with_connected_pair();
            local_profile_round_trip(&open, code, "A6Probe");
            let _ = open.service.close_session();
            continue;
        }
        let mut open = open_case(code);
        let snapshot = snapshot_of(&open.ready);
        let candidates = round_trip_candidates(snapshot);
        assert!(
            !candidates.is_empty(),
            "{code}: the reference snapshot offers at least one writable control"
        );
        let mut attempts = Vec::new();
        let mut chosen = None;
        for (id, change, value_json, original) in candidates {
            let before_frames = open.frames.count();
            let previous_revision = open.ready.revision;
            let result = write_setting(&open.service, &open.ready, &id, &value_json);
            match result {
                ModularWriteResult::Applied { snapshot } => {
                    chosen = Some((
                        id,
                        change,
                        original,
                        snapshot,
                        before_frames,
                        previous_revision,
                    ));
                    break;
                }
                other => {
                    attempts.push(format!("{id}: {other:?}"));
                    let _ = open.service.close_session();
                    open = open_case(code);
                }
            }
        }
        let Some((id, change, original, changed_snapshot, before_frames, previous_revision)) =
            chosen
        else {
            panic!(
                "{code}: no writable control was confirmed by fresh state; attempts: {attempts:?}"
            );
        };
        let changed_entry = catalog_entry(&changed_snapshot, &id)
            .unwrap_or_else(|| panic!("{code}/{id}: the confirmed row remains in the catalog"));
        assert!(
            change.matches(&changed_entry.setting.0),
            "{code}/{id}: the fresh snapshot carries the requested change ({:?})",
            changed_entry.setting.0
        );
        let changed_view = wait_for(&open.service, |view| {
            view.revision > previous_revision
                && matches!(view.connection, ModularConnection::Ready { .. })
        });
        let restore_json = match &original {
            Setting::Toggle { value } => bool_json(*value),
            Setting::Select { value, .. } => string_json(value),
            Setting::OptionalSelect { value, .. }
            | Setting::PresetEqualizerProfileSelect { value, .. } => match value {
                Some(value) => string_json(value),
                None => "{\"type\":\"optionalString\",\"value\":null}".to_owned(),
            },
            Setting::I32Range { value, .. } => i32_json(*value),
            Setting::Equalizer { value, .. } => {
                serde_json::json!({"type": "i16Vec", "value": value}).to_string()
            }
            other => panic!("{code}/{id}: unexpected restored setting {other:?}"),
        };
        let restored = write_setting(&open.service, &changed_view, &id, &restore_json);
        let restored_snapshot = match restored {
            ModularWriteResult::Applied { snapshot } => snapshot,
            other => {
                panic!("{code}/{id}: restoring the original value must be confirmed, got {other:?}")
            }
        };
        let restored_entry = catalog_entry(&restored_snapshot, &id)
            .unwrap_or_else(|| panic!("{code}/{id}: the restored row remains in the catalog"));
        assert_eq!(
            restored_entry.setting.0, original,
            "{code}/{id}: the original confirmed value is restored"
        );
        assert!(
            open.frames.count() >= before_frames + 2,
            "{code}/{id}: both explicit writes traverse the transport ({} frames)",
            open.frames.count()
        );
        let _ = open.service.close_session();
    }
}

fn local_profile_round_trip(open: &OpenCase, code: &str, name: &str) {
    let entry =
        catalog_entry(snapshot_of(&open.ready), "customEqualizerProfile").unwrap_or_else(|| {
            panic!("{code} publishes the local profile row with a configured store")
        });
    assert_eq!(
        entry.availability,
        ClientSettingAvailability::Available,
        "{code}: the local profile row is available for the round trip"
    );
    let before = open.frames.count();
    let add = serde_json::json!({
        "type": "modifiableSelectCommand",
        "value": {"type": "add", "name": name},
    })
    .to_string();
    let added = match write_setting(&open.service, &open.ready, "customEqualizerProfile", &add) {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("{code}: adding the local profile must be applied: {other:?}"),
    };
    let entry = catalog_entry(&added, "customEqualizerProfile").expect("the profile row remains");
    let Setting::ModifiableSelect { setting, .. } = &entry.setting.0 else {
        panic!(
            "the local profile row is a modifiable select: {:?}",
            entry.setting.0
        );
    };
    assert!(
        setting.options.iter().any(|option| option.as_ref() == name),
        "{code}: the fresh snapshot carries the stored profile name"
    );
    let changed = wait_for(&open.service, |view| {
        view.revision > open.ready.revision
            && matches!(view.connection, ModularConnection::Ready { .. })
    });
    let remove = serde_json::json!({
        "type": "modifiableSelectCommand",
        "value": {"type": "remove", "name": name},
    })
    .to_string();
    let removed = match write_setting(&open.service, &changed, "customEqualizerProfile", &remove) {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("{code}: removing the local profile must be applied: {other:?}"),
    };
    let entry = catalog_entry(&removed, "customEqualizerProfile").expect("the profile row remains");
    let Setting::ModifiableSelect { setting, .. } = &entry.setting.0 else {
        panic!(
            "the local profile row is a modifiable select: {:?}",
            entry.setting.0
        );
    };
    assert!(
        setting.options.iter().all(|option| option.as_ref() != name),
        "{code}: the removed profile is gone from the confirmed catalog"
    );
    assert_eq!(
        open.frames.count(),
        before,
        "{code}: local profile mutations stay local and send no link frame"
    );
}

#[test]
fn a3116_local_profile_gap_row_is_writable_and_reversible() {
    let open = open_case("A3116");
    local_profile_round_trip(&open, "A3116", "A6Probe");
    let _ = open.service.close_session();
}
