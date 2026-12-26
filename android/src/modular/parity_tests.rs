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
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::Arc,
};

use openscl4_transport::TransportProvider;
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
    parity_contract::{
        BoxedProvider, OpenCase, RecordingProvider, RewriteFn, RewriteProvider, SentFrames,
        SnapshotVariant, assert_catalog_absence, bool_json, catalog_entry, i32_json,
        open_a3954_with_controls, open_case_with, open_recording, parity_target,
        rewrite_state_body_byte, snapshot_of, string_json, wait_for, wait_for_ready, write_setting,
    },
    service::ModularSessionService,
    types::{ModularConnection, ModularSnapshot, ModularWriteResult},
};
use crate::{
    client::{ClientSettingAvailability, ClientSettingControl, client_settings_presentation},
    serializable,
    serializable::AvailabilityReason,
};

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
    (
        "A3951",
        &[
            "customNoiseCanceling",
            "noiseCancelingMode",
            "transparencyMode",
        ],
    ),
    ("A3954", &["manualNoiseCanceling"]),
    ("A3955", &["immersiveExperience"]),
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

/// Revision of the legacy Android behavior that `android-parity-snapshots.json`
/// was captured against (the `ROOT_SHA` of `docs/model-parity-android.md` and
/// the parity matrix's `sourceRevision`), not the revision that regenerates
/// the file.
///
/// The fixture is a characterization golden produced by the same code under
/// test, so it is not an independent oracle. The independent legacy reference
/// is `docs/model-parity-android-legacy-demo.json`, which these parity tests
/// compare against the live catalogs.
const SURFACE_FIXTURE_SOURCE_REVISION: &str = "6ffbed9c3f25a13d8ee49e5377dcf43092dd2192";

/// The A3954 sound-mode write command id, spelled as a literal protocol fact
/// rather than taken from the production command constant.
const SOUND_MODE_WRITE: [u8; 2] = [0x06, 0x81];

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

fn open_case(code: &str) -> OpenCase {
    open_case_with(BoxedProvider(provider_for(code)), parity_target(code))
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
            parity_target("A3909"),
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
            if (code, id) == ("A3955", "immersiveExperience") {
                // The owner decision of 17 December 2026 replaced the legacy
                // default-selected select with the ACK-only ActionSelect row:
                // the same choices, but no option is presented as the current
                // value because the state never reports the actual mode.
                let Setting::ActionSelect { setting } = actual else {
                    panic!(
                        "{}: expected the ACK-only ActionSelect, got {actual:?}",
                        context()
                    );
                };
                let expected_options = expected_reference_options(code, id, reference);
                assert_eq!(
                    sorted(actual_options(setting)),
                    sorted(expected_options),
                    "{}: the offered choices match the legacy reference",
                    context()
                );
                return;
            }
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

const PEER_MODELS: [&str; 17] = [
    "A3005", "A3035", "A3040", "A3062", "A3330", "A3388", "A3876", "A3936", "A3953", "A3954",
    "A3955", "A3957", "A3959", "A3968", "D1101", "D1202", "D1202C",
];

fn information_value(snapshot: &ModularSnapshot, id: &str) -> String {
    match catalog_entry(snapshot, id).map(|entry| &entry.setting.0) {
        Some(Setting::Information { value, .. }) => value.to_string(),
        other => panic!("{id} must be a confirmed information row: {other:?}"),
    }
}

/// Capabilities explicitly absent for the reviewed `baseline-legacy-demo-v1`
/// snapshot only: privacy/peer projection and the 15 remaining owner-rejected
/// baseline gaps after #469 made the three A3951 sub-modes state-backed
/// additions and #470 made A3955 `immersiveExperience` an explicit
/// `SHARED_CATALOG_ADDITIONS` entry. Alternate state variants must pass their
/// own `SnapshotVariant` to the shared helper; this lookup is never a fallback
/// for another state.
fn baseline_expected_absent(code: &str) -> BTreeSet<String> {
    let mut absent: BTreeSet<String> = ["serialNumber"].into_iter().map(str::to_owned).collect();
    if code == "A3954" {
        absent.insert("caseSerialNumber".to_owned());
    }
    if PEER_MODELS.contains(&code) {
        absent.insert("dualConnectionsDevices".to_owned());
    }
    match code {
        "A3931" | "A3935" => {
            for id in [
                "leftDoublePress",
                "leftLongPress",
                "leftSinglePress",
                "rightDoublePress",
                "rightLongPress",
                "rightSinglePress",
            ] {
                absent.insert(id.to_owned());
            }
        }
        "A3028" | "A3029" => {
            absent.insert("autoPowerOff".to_owned());
        }
        "A3909" => {
            absent.insert("batteryLevelLeft".to_owned());
        }
        _ => {}
    }
    absent
}

fn baseline_snapshot_variant(
    code: &str,
    hidden: &BTreeSet<String>,
    disabled: &BTreeSet<String>,
) -> SnapshotVariant {
    SnapshotVariant::new(
        code,
        "baseline-legacy-demo-v1",
        baseline_expected_absent(code),
    )
    .with_presentation_omitted(hidden.iter().chain(disabled.iter()).cloned())
}

fn availability_label(value: &ClientSettingAvailability) -> String {
    fn reason(reason: AvailabilityReason) -> &'static str {
        match reason {
            AvailabilityReason::RequiresBothEarbuds => "REQUIRES_BOTH_EARBUDS",
            AvailabilityReason::NoReadBack => "NO_READ_BACK",
            AvailabilityReason::NoDeviceState => "NO_DEVICE_STATE",
            AvailabilityReason::ModelWithoutWrite => "MODEL_WITHOUT_WRITE",
        }
    }
    match value {
        ClientSettingAvailability::Available => "available".to_owned(),
        ClientSettingAvailability::ReadOnly { reason: why } => {
            format!("readOnly:{}", reason(*why))
        }
        ClientSettingAvailability::Unavailable { reason: why } => {
            format!("unavailable:{}", reason(*why))
        }
    }
}

fn setting_kind_label(kind: ModularSettingKind) -> &'static str {
    match kind {
        ModularSettingKind::Control => "control",
        ModularSettingKind::Information => "information",
        ModularSettingKind::Action => "action",
    }
}

/// The baseline absence table is reviewed data, not a generic allowance:
/// 73 capability entries are absent across 40 baseline snapshots (40 serial,
/// 1 case serial, 17 opaque peer lists and the 15 remaining open seven-model
/// gaps); the three A3951 sub-modes and A3955 immersiveExperience are
/// state-backed additions in this branch.
#[test]
fn baseline_absence_table_is_exactly_the_reviewed_baseline_scope() {
    let total_entries: usize = EXPECTED_MODELS
        .iter()
        .map(|code| baseline_expected_absent(code).len())
        .sum();
    assert_eq!(73, total_entries);
    let open_entries: usize = ["A3028", "A3029", "A3909", "A3931", "A3935"]
        .iter()
        .map(|code| {
            baseline_expected_absent(code)
                .into_iter()
                .filter(|id| {
                    !matches!(
                        id.as_str(),
                        "serialNumber" | "caseSerialNumber" | "dualConnectionsDevices"
                    )
                })
                .count()
        })
        .sum();
    assert_eq!(15, open_entries, "remaining owner-rejected open gaps");
    for code in ["A3028", "A3029"] {
        assert_eq!(2, baseline_expected_absent(code).len(), "{code}");
    }
    assert_eq!(2, baseline_expected_absent("A3955").len());
    assert_eq!(1, baseline_expected_absent("A3951").len());
    assert_eq!(7, baseline_expected_absent("A3931").len());
    assert_eq!(7, baseline_expected_absent("A3935").len());
    assert_eq!(2, baseline_expected_absent("A3909").len());
}

#[test]
fn all_forty_models_match_the_reference_snapshot_availability_and_publish_the_surface_fixture() {
    let fixture = fixture_json();
    let additions: HashMap<&str, &[&str]> = SHARED_CATALOG_ADDITIONS.iter().copied().collect();
    let mut surface_models: BTreeMap<String, serde_json::Value> = BTreeMap::new();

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
        let absent = baseline_expected_absent(code);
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
        let actual_ids: BTreeSet<String> = actual.keys().cloned().collect();
        assert_eq!(
            actual.len(),
            snapshot.catalog.len(),
            "{code}: catalog setting ids are unique"
        );
        let expectation = baseline_snapshot_variant(code, &hidden, &disabled);
        assert_catalog_absence(&expectation, &reference_ids, &actual_ids);

        for entry in &snapshot.catalog {
            let id = entry.setting_id.0.to_string();
            assert_eq!(
                entry.kind,
                match &entry.setting.0 {
                    Setting::Information { .. } => ModularSettingKind::Information,
                    Setting::Action
                    | Setting::ActionSelect { .. }
                    | Setting::ImportString { .. } => ModularSettingKind::Action,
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

        // The catalog is the legacy reference minus the explicit reviewed
        // absences and hidden/disabled rows, plus the explicit state-backed
        // additions.
        for id in &reference_ids {
            let Some(entry) = actual.get(id) else {
                assert!(
                    absent.contains(id) || hidden.contains(id) || disabled.contains(id),
                    "{code}/{id}: missing from the catalog without a reviewed absence or presentation rule"
                );
                continue;
            };
            let reference_setting = reference_settings
                .iter()
                .find(|setting| setting["id"].as_str() == Some(id.as_str()))
                .expect("the reference row exists");
            assert_reference_setting(code, id, &entry.setting.0, reference_setting);
        }
        for id in &absent {
            assert!(
                !actual.contains_key(id),
                "{code}/{id}: reviewed absence must not appear in the boundary catalog"
            );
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

        let entries: Vec<serde_json::Value> = snapshot
            .catalog
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "settingId": entry.setting_id.0.to_string(),
                    "category": entry.category.0.to_string(),
                    "kind": setting_kind_label(entry.kind),
                    "setting": serde_json::to_value(&entry.setting.0)
                        .expect("the confirmed setting serializes to JSON"),
                    "availability": availability_label(&entry.availability),
                })
            })
            .collect();
        surface_models.insert(code.to_owned(), serde_json::json!({ "catalog": entries }));
        let _ = open.service.close_session();
    }

    // The fixture records the legacy behavior revision of the documented
    // parity matrix, not the revision that happens to run this generator.
    let matrix: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../docs/model-parity-android.json"
        ))
        .expect("the parity matrix is readable"),
    )
    .expect("the parity matrix is valid JSON");
    assert_eq!(
        matrix["sourceRevision"].as_str(),
        Some(SURFACE_FIXTURE_SOURCE_REVISION),
        "the surface fixture records the legacy behavior revision of the parity matrix"
    );

    // The JVM/Robolectric per-model notification and widget tests read exactly
    // these 40 real confirmed catalogs. Keeping the fixture in sync here means
    // they cannot silently fall back to one synthetic model.
    let fixture_value = serde_json::json!({
        "sourceRevision": SURFACE_FIXTURE_SOURCE_REVISION,
        "models": surface_models,
    });
    let expected = serde_json::to_string_pretty(&fixture_value).expect("fixture JSON") + "\n";
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/app/src/test/resources/android-parity-snapshots.json"
    );
    if std::env::var_os("A6_WRITE_SURFACE_FIXTURE").is_some() {
        if let Some(parent) = std::path::Path::new(path).parent() {
            std::fs::create_dir_all(parent).expect("the test resource directory");
        }
        std::fs::write(path, &expected).expect("write the surface parity fixture");
    }
    let committed = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "the JVM surface fixture is missing ({error}); run once with A6_WRITE_SURFACE_FIXTURE=1"
        )
    });
    assert_eq!(
        committed, expected,
        "the JVM per-model surface fixture must match the confirmed catalogs of all 40 models"
    );
}

/// One explicit reversible control per model (A3909 has its own ACK/preset
/// scenario below). The map is chosen per model from the confirmed catalog, not
/// by silently retrying a list until something is Applied.
const ROUND_TRIP_CONTROLS: &[(&str, &str)] = &[
    ("A3004", "ambientSoundMode"),
    ("A3005", "autoPowerOff"),
    ("A3027", "ambientSoundMode"),
    ("A3028", "ambientSoundMode"),
    ("A3029", "ambientSoundMode"),
    ("A3030", "ambientSoundMode"),
    ("A3031", "ambientSoundMode"),
    ("A3033", "wearingDetection"),
    ("A3035", "ambientSoundMode"),
    ("A3040", "ambientSoundMode"),
    ("A3062", "ambientSoundMode"),
    ("A3116", "voicePrompt"),
    ("A3330", "touchTone"),
    ("A3388", "touchTone"),
    ("A3876", "gamingMode"),
    ("A3926", "volumeAdjustments"),
    ("A3930", "ambientSoundMode"),
    ("A3931", "ambientSoundMode"),
    ("A3933", "ambientSoundMode"),
    ("A3935", "ambientSoundMode"),
    ("A3936", "ambientSoundMode"),
    ("A3939", "ambientSoundMode"),
    ("A3944", "volumeAdjustments"),
    ("A3945", "gamingMode"),
    ("A3947", "ambientSoundMode"),
    ("A3948", "volumeAdjustments"),
    ("A3949", "gamingMode"),
    ("A3951", "ambientSoundMode"),
    ("A3952", "ambientSoundMode"),
    ("A3953", "ambientSoundMode"),
    ("A3954", "ambientSoundMode"),
    ("A3955", "ambientSoundMode"),
    ("A3957", "ambientSoundMode"),
    ("A3959", "ambientSoundMode"),
    ("A3968", "ambientSoundMode"),
    ("D1101", "lowBatteryPrompt"),
    ("D1202", "ambientSoundMode"),
    ("D1202C", "ambientSoundMode"),
    ("D1301", "listeningMode"),
];

#[test]
fn every_other_model_round_trips_its_declared_control_without_retrying() {
    assert_eq!(39, ROUND_TRIP_CONTROLS.len());
    assert!(
        !ROUND_TRIP_CONTROLS.iter().any(|(code, _)| *code == "A3909"),
        "A3909 has the dedicated connected-pair preset/ACK scenario"
    );
    for &(code, expected_id) in ROUND_TRIP_CONTROLS {
        let open = open_case(code);
        let ready = &open.ready;
        let snapshot = snapshot_of(ready);
        let entry = catalog_entry(snapshot, expected_id).unwrap_or_else(|| {
            panic!("{code}/{expected_id}: the declared control is in the catalog")
        });
        let original = entry.setting.0.clone();
        let (change, value_json) = alternative(&original).unwrap_or_else(|| {
            panic!("{code}/{expected_id}: the declared control has a reversible alternative")
        });
        let before_frames = open.frames.count();
        let previous_revision = ready.revision;

        let applied = write_setting(&open.service, ready, expected_id, &value_json);
        let changed_snapshot = match applied {
            ModularWriteResult::Applied { snapshot } => snapshot,
            other => panic!(
                "{code}/{expected_id}: the declared reversible control must be confirmed by fresh state, got {other:?}"
            ),
        };
        let changed_entry = catalog_entry(&changed_snapshot, expected_id).unwrap_or_else(|| {
            panic!("{code}/{expected_id}: the confirmed row remains in the catalog")
        });
        assert!(
            change.matches(&changed_entry.setting.0),
            "{code}/{expected_id}: the fresh snapshot carries the requested change ({:?})",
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
            other => panic!("{code}/{expected_id}: unexpected restored setting {other:?}"),
        };
        let restored = write_setting(&open.service, &changed_view, expected_id, &restore_json);
        let restored_snapshot = match restored {
            ModularWriteResult::Applied { snapshot } => snapshot,
            other => panic!(
                "{code}/{expected_id}: restoring the original value must be confirmed, got {other:?}"
            ),
        };
        let restored_entry = catalog_entry(&restored_snapshot, expected_id).unwrap_or_else(|| {
            panic!("{code}/{expected_id}: the restored row remains in the catalog")
        });
        assert_eq!(
            restored_entry.setting.0, original,
            "{code}/{expected_id}: the original confirmed value is restored"
        );
        assert!(
            open.frames.count() >= before_frames + 2,
            "{code}/{expected_id}: both explicit writes traverse the transport ({} frames)",
            open.frames.count()
        );
        let _ = open.service.close_session();
    }
}

/// A3909's captured state reports a custom curve (`presetEqualizerProfile` has
/// no selected factory preset). Writing a factory preset is confirmed from
/// fresh state; the custom equalizer curve is the documented acknowledgement-only
/// path (#425), so the test checks its real `Accepted` result and sent frame
/// without pretending the fresh snapshot confirms it.
#[test]
fn a3909_connected_pair_confirms_a_factory_preset_and_acknowledges_the_custom_curve() {
    let open = open_a3909_with_connected_pair();
    let ready = &open.ready;
    let snapshot = snapshot_of(ready);
    let preset = catalog_entry(snapshot, "presetEqualizerProfile")
        .expect("the connected A3909 publishes its preset selector");
    assert_eq!(preset.availability, ClientSettingAvailability::Available);

    let initial_preset_value = match &preset.setting.0 {
        Setting::PresetEqualizerProfileSelect { value, .. } => value.clone(),
        other => panic!("presetEqualizerProfile is a preset selector: {other:?}"),
    };
    let Setting::PresetEqualizerProfileSelect { select, value, .. } = &preset.setting.0 else {
        panic!("presetEqualizerProfile is a preset selector");
    };
    let first_choice = select
        .options
        .iter()
        .find(|option| Some(option.as_ref()) != value.as_deref())
        .expect("the preset selector has another factory preset")
        .to_string();
    let first_change = Change::Optional(Some(first_choice.clone()));
    let first_json = string_json(&first_choice);
    let applied = write_setting(&open.service, ready, "presetEqualizerProfile", &first_json);
    let first_snapshot = match applied {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("A3909 factory preset must be confirmed by fresh state: {other:?}"),
    };
    let first_entry = catalog_entry(&first_snapshot, "presetEqualizerProfile")
        .expect("the preset row remains after a factory preset");
    assert!(first_change.matches(&first_entry.setting.0));
    let first_view = wait_for(&open.service, |view| {
        view.revision > ready.revision && matches!(view.connection, ModularConnection::Ready { .. })
    });

    let curve = catalog_entry(snapshot, "volumeAdjustments").expect("the connected A3909 curve");
    let original_curve = match &curve.setting.0 {
        Setting::Equalizer { value, .. } => value.clone(),
        other => panic!("volumeAdjustments is an equalizer: {other:?}"),
    };
    let mut custom = original_curve.clone();
    if let Some(first) = custom.first_mut() {
        *first = if *first < 12 { *first + 1 } else { *first - 1 };
    }
    let curve_json = serde_json::json!({"type": "i16Vec", "value": custom}).to_string();
    let before = open.frames.count();
    let ack = write_setting(&open.service, &first_view, "volumeAdjustments", &curve_json);
    match ack {
        ModularWriteResult::Accepted { snapshot } => {
            let entry = catalog_entry(&snapshot, "volumeAdjustments").expect("the curve remains");
            assert!(
                !matches!(&entry.setting.0, Setting::Equalizer { value, .. } if *value == custom),
                "an ACK-only curve write is not reported as confirmed from state"
            );
        }
        other => panic!("A3909 custom equalizer write must be Accepted (ACK only), got {other:?}"),
    }
    assert!(
        open.frames.count() > before,
        "the acknowledged custom curve reached the transport"
    );
    assert!(
        open.frames
            .0
            .lock()
            .expect("frames")
            .iter()
            .any(|frame| frame.get(5..7) == Some([0x02, 0x81].as_slice())),
        "the custom curve used the A3909 equalizer command"
    );

    let restore = match &initial_preset_value {
        Some(value) => string_json(value),
        None => "{\"type\":\"optionalString\",\"value\":null}".to_owned(),
    };
    let restored = write_setting(
        &open.service,
        &first_view,
        "presetEqualizerProfile",
        &restore,
    );
    let restored_snapshot = match restored {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!(
            "A3909 previous preset selection (including None) must be restorable by fresh state: {other:?}"
        ),
    };
    let restored_entry = catalog_entry(&restored_snapshot, "presetEqualizerProfile")
        .expect("the preset row remains after the restore");
    assert_eq!(
        restored_entry.setting.0, preset.setting.0,
        "A3909 preset round trip restores the exact previous selection (None when custom)"
    );
    let _ = open.service.close_session();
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

/// Asserts the four measured A3954 sound-mode controls a snapshot confirms:
/// NoiseCanceling, `position`, the airplane select value, wind-suppression
/// toggle and the wind-detection information bit.
fn assert_a3954_sound_controls(
    snapshot: &ModularSnapshot,
    (position, airplane, wind, detected): (i32, &str, bool, &str),
    context: &str,
) {
    assert_eq!(
        snapshot.mode_position,
        Some(position),
        "{context}: mode position"
    );
    match &catalog_entry(snapshot, "ambientSoundMode")
        .unwrap_or_else(|| panic!("{context}: ambientSoundMode is published"))
        .setting
        .0
    {
        Setting::Select { value, .. } => {
            assert_eq!(value.as_ref(), "NoiseCanceling", "{context}: mode");
        }
        other => panic!("{context}: ambientSoundMode is a select: {other:?}"),
    }
    match &catalog_entry(snapshot, "airplaneMode")
        .unwrap_or_else(|| panic!("{context}: airplaneMode is published"))
        .setting
        .0
    {
        Setting::Select { value, .. } => {
            assert_eq!(value.as_ref(), airplane, "{context}: airplaneMode");
        }
        other => panic!("{context}: airplaneMode is a select: {other:?}"),
    }
    match &catalog_entry(snapshot, "windNoiseSuppression")
        .unwrap_or_else(|| panic!("{context}: windNoiseSuppression is published"))
        .setting
        .0
    {
        Setting::Toggle { value } => assert_eq!(*value, wind, "{context}: windNoiseSuppression"),
        other => panic!("{context}: windNoiseSuppression is a toggle: {other:?}"),
    }
    assert_eq!(
        information_value(snapshot, "windNoiseDetected"),
        detected,
        "{context}: windNoiseDetected"
    );
}

#[test]
fn a3954_restored_airplane_and_wind_controls_are_confirmed_and_reversible() {
    // Fixed initial state with nonzero neighbouring fields: NoiseCanceling at
    // position 8, automatic airplane updates, wind suppression on AND wind
    // detection set: control bytes [mode=00, position=08, airplane=01, wind=03].
    //
    // The expected bodies below are independent literals of the measured
    // four-byte layout (mode, position, airplane, wind suppression), not the
    // production `bytes()` encoder or the virtual responder:
    //   wind off           [00 08 01 00]
    //   wind restore       [00 08 01 01]
    //   airplane manual    [00 08 00 01]
    //   airplane automatic [00 08 01 01]
    // The wind detection bit (2) is not a write byte; the state read-back keeps it.
    // Replay the captured 01 01 independently of the mutable responder.
    // Pre-reads repeat the last reply. Only the write count advances the
    // script, never the bytes produced by the encoder being tested.
    const REPLIES: [[u8; 4]; 5] = [
        [0x00, 0x08, 0x01, 0x03],
        [0x00, 0x08, 0x01, 0x02],
        [0x00, 0x08, 0x01, 0x03],
        [0x00, 0x08, 0x00, 0x03],
        [0x00, 0x08, 0x01, 0x03],
    ];
    let frames = SentFrames::default();
    let recorded = frames.clone();
    let open = open_recording(
        RewriteProvider {
            inner: VirtualSoundcoreDevice::with_a3954_sound_mode_controls(REPLIES[0]),
            rewrite: Arc::new(move |bytes| {
                if bytes.get(5..7) == Some(&[0x01, 0x01]) {
                    bytes.copy_from_slice(include_bytes!(
                        "../../../core/data/a3954-pilot-state.bin"
                    ));
                    let reply = REPLIES[recorded.with_command(SOUND_MODE_WRITE).len()];
                    for (offset, value) in reply.into_iter().enumerate() {
                        rewrite_state_body_byte(bytes, 125 + offset, value);
                    }
                }
            }),
        },
        parity_target("A3954"),
        frames,
    );
    let first = open.ready.clone();
    assert_a3954_sound_controls(
        snapshot_of(&first),
        (8, "AutomaticUpdate", true, "true"),
        "fixed initial controls",
    );

    let wind_off = match write_setting(
        &open.service,
        &first,
        "windNoiseSuppression",
        &bool_json(false),
    ) {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("A3954 wind-noise suppression must be confirmed: {other:?}"),
    };
    assert_eq!(
        open.frames.bodies(SOUND_MODE_WRITE),
        vec![vec![0x00, 0x08, 0x01, 0x00]],
        "wind write: all four bytes, keeping mode, position and the airplane byte"
    );
    assert_a3954_sound_controls(
        &wind_off,
        (8, "AutomaticUpdate", false, "true"),
        "wind-off snapshot",
    );
    let second = wait_for(&open.service, |view| {
        view.revision > first.revision && matches!(view.connection, ModularConnection::Ready { .. })
    });
    assert_a3954_sound_controls(
        snapshot_of(&second),
        (8, "AutomaticUpdate", false, "true"),
        "wind-off view",
    );

    let wind_restore = write_setting(
        &open.service,
        &second,
        "windNoiseSuppression",
        &bool_json(true),
    );
    let wind_restored = match wind_restore {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("A3954 wind-noise restore must be confirmed: {other:?}"),
    };
    assert_eq!(
        open.frames.bodies(SOUND_MODE_WRITE),
        vec![vec![0x00, 0x08, 0x01, 0x00], vec![0x00, 0x08, 0x01, 0x01],],
        "wind restore keeps all four bytes of the initial state"
    );
    assert_a3954_sound_controls(
        &wind_restored,
        (8, "AutomaticUpdate", true, "true"),
        "wind-restored snapshot",
    );
    let third = wait_for(&open.service, |view| {
        view.revision > second.revision
            && matches!(view.connection, ModularConnection::Ready { .. })
    });
    assert_a3954_sound_controls(
        snapshot_of(&third),
        (8, "AutomaticUpdate", true, "true"),
        "wind-restored view",
    );

    let airplane_manual = match write_setting(
        &open.service,
        &third,
        "airplaneMode",
        &string_json("ManualUpdate"),
    ) {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("A3954 airplane mode must be confirmed: {other:?}"),
    };
    assert_eq!(
        open.frames.bodies(SOUND_MODE_WRITE),
        vec![
            vec![0x00, 0x08, 0x01, 0x00],
            vec![0x00, 0x08, 0x01, 0x01],
            vec![0x00, 0x08, 0x00, 0x01],
        ],
        "airplane write: all four bytes, keeping mode, position and wind suppression"
    );
    assert_a3954_sound_controls(
        &airplane_manual,
        (8, "ManualUpdate", true, "true"),
        "airplane-manual snapshot",
    );
    let fourth = wait_for(&open.service, |view| {
        view.revision > third.revision && matches!(view.connection, ModularConnection::Ready { .. })
    });
    assert_a3954_sound_controls(
        snapshot_of(&fourth),
        (8, "ManualUpdate", true, "true"),
        "airplane-manual view",
    );

    let airplane_automatic = match write_setting(
        &open.service,
        &fourth,
        "airplaneMode",
        &string_json("AutomaticUpdate"),
    ) {
        ModularWriteResult::Applied { snapshot } => snapshot,
        other => panic!("A3954 airplane-mode restore must be confirmed: {other:?}"),
    };
    assert_eq!(
        open.frames.bodies(SOUND_MODE_WRITE),
        vec![
            vec![0x00, 0x08, 0x01, 0x00],
            vec![0x00, 0x08, 0x01, 0x01],
            vec![0x00, 0x08, 0x00, 0x01],
            vec![0x00, 0x08, 0x01, 0x01],
        ],
        "airplane restore returns to the exact initial four-byte body"
    );
    assert_a3954_sound_controls(
        &airplane_automatic,
        (8, "AutomaticUpdate", true, "true"),
        "airplane-restored snapshot",
    );
    let fifth = wait_for(&open.service, |view| {
        view.revision > fourth.revision
            && matches!(view.connection, ModularConnection::Ready { .. })
    });
    assert_a3954_sound_controls(
        snapshot_of(&fifth),
        (8, "AutomaticUpdate", true, "true"),
        "airplane-restored view",
    );
    let _ = open.service.close_session();

    for code in ["D1202", "D1202C"] {
        let open = open_case(code);
        let snapshot = snapshot_of(&open.ready);
        assert!(
            matches!(
                catalog_entry(snapshot, "windNoiseDetected").map(|entry| &entry.setting.0),
                Some(Setting::Information { .. })
            ),
            "{code}: the restored wind-noise detection information row is published"
        );
        let _ = open.service.close_session();
    }
}

#[test]
fn a3954_four_byte_golden_detects_every_neighbour_and_expected_body_mutation() {
    // A golden body is only meaningful if every neighbouring control byte is
    // load-bearing. The wind write must retain mode, position and airplane; the
    // airplane write must retain mode, position and wind suppression.
    let initial = [0x00u8, 0x08, 0x01, 0x03];
    let golden_wind = [0x00u8, 0x08, 0x01, 0x00];
    // Normal requires position 6. Changing mode alone at position 8 would
    // cause a pre-write refusal and an empty frame list.
    for (controls, setting, value, expected) in [
        (
            [2, 6, 1, 3],
            "windNoiseSuppression",
            bool_json(false),
            [2, 6, 1, 0],
        ),
        (
            [0, 9, 1, 3],
            "windNoiseSuppression",
            bool_json(false),
            [0, 9, 1, 0],
        ),
        (
            [0, 8, 0, 3],
            "windNoiseSuppression",
            bool_json(false),
            [0, 8, 0, 0],
        ),
        (
            [2, 6, 1, 3],
            "airplaneMode",
            string_json("ManualUpdate"),
            [2, 6, 0, 1],
        ),
        (
            [0, 9, 1, 3],
            "airplaneMode",
            string_json("ManualUpdate"),
            [0, 9, 0, 1],
        ),
        (
            [0, 8, 1, 2],
            "airplaneMode",
            string_json("ManualUpdate"),
            [0, 8, 0, 0],
        ),
    ] {
        let open = open_a3954_with_controls(controls);
        let result = write_setting(&open.service, &open.ready, setting, &value);
        assert!(
            matches!(result, ModularWriteResult::Applied { .. }),
            "{setting} {controls:?}: {result:?}"
        );
        assert_eq!(
            open.frames.bodies(SOUND_MODE_WRITE),
            vec![expected.to_vec()]
        );
        let _ = open.service.close_session();
    }

    // Changing the expected body at any byte also makes it differ from the
    // captured frame: the comparison is exact four-byte equality, not a
    // substring/target-field check.
    let open = open_a3954_with_controls(initial);
    let _ = write_setting(
        &open.service,
        &open.ready,
        "windNoiseSuppression",
        &bool_json(false),
    );
    let actual = open
        .frames
        .bodies(SOUND_MODE_WRITE)
        .pop()
        .expect("the wind write frame was recorded");
    assert_eq!(actual, golden_wind);
    for mutated_index in 0..4 {
        let mut expected = golden_wind;
        expected[mutated_index] ^= 0x01;
        assert_ne!(
            actual, expected,
            "an expected body changed at byte {mutated_index} must differ from the captured frame"
        );
    }
    let _ = open.service.close_session();
}

#[test]
fn all_dual_connections_models_expose_a_confirmed_opaque_peer_projection() {
    for code in PEER_MODELS {
        let open = open_case(code);
        let initial = snapshot_of(&open.ready);
        let dual = catalog_entry(initial, "dualConnections")
            .unwrap_or_else(|| panic!("{code}: the dualConnections control is published"));
        let initially_enabled = match &dual.setting.0 {
            Setting::Toggle { value } => *value,
            other => panic!("{code}: dualConnections is a toggle: {other:?}"),
        };
        if !initially_enabled {
            let toggled = write_setting(
                &open.service,
                &open.ready,
                "dualConnections",
                &bool_json(true),
            );
            assert!(
                matches!(toggled, ModularWriteResult::Applied { .. }),
                "{code}: enabling multipoint must be confirmed by fresh state, got {toggled:?}"
            );
        }
        let view = wait_for(&open.service, |view| {
            matches!(
                &view.connection,
                ModularConnection::Ready { snapshot }
                    if snapshot.peers.as_ref().is_some_and(|peers| !peers.is_empty())
            )
        });
        let snapshot = snapshot_of(&view);
        let peers = snapshot.peers.as_deref().unwrap_or_else(|| {
            panic!("{code}: the confirmed multipoint peer projection is present")
        });
        assert!(
            peers.iter().any(|peer| peer.connected),
            "{code}: the peer projection carries the active remembered source"
        );
        assert!(
            peers
                .iter()
                .map(|peer| peer.id)
                .collect::<BTreeSet<_>>()
                .len()
                == peers.len(),
            "{code}: the opaque peer tokens are distinct"
        );
        let rendered = format!("{snapshot:?}");
        assert!(
            !rendered.contains("Synthetic Peer") && !rendered.contains("AA:BB:CC"),
            "{code}: the peers expose only opaque tokens and active flags"
        );
        let _ = open.service.close_session();
    }
}

#[test]
fn a3116_local_profile_gap_row_is_writable_and_reversible() {
    let open = open_case("A3116");
    local_profile_round_trip(&open, "A3116", "A6Probe");
    let _ = open.service.close_session();
}
