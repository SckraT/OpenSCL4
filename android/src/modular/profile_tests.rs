//! Bridge-level tests of the 1.x profile migration and the stored preset library.
//!
//! The tests build the test 1.x database (never user data), run the exported
//! migration exactly like Kotlin does, read the versioned store and drive the
//! virtual A3954 through the exported session service. They cover the source
//! retention, atomic activation and marker, corruption and interruption retries,
//! the Room slot resolution by model and name and the end-to-end application of
//! a migrated preset.

use std::{
    fs,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use bytes::Bytes;
use openscl4_profiles::ProfileLibrary;
use openscl4_profiles::{EqualizerProfile, PresetValue, ProfileKey, ProfileSnapshot, ProfileStore};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink, TransportProvider,
};
use openscl4_transport_mock::VirtualSoundcoreDevice;
use openscq30_lib::settings::Setting;
use rusqlite::Connection;

use super::{
    parity_contract::{RecordingProvider, SentFrames},
    profiles::{
        ModularLegacyMergeOutcome, ModularLegacyMigrationError, ModularProfileStoreError,
        merge_legacy_profile_store, stored_profile_store_summary, stored_quick_preset_identities,
        stored_quick_preset_names, stored_quick_presets_json,
    },
    service::{ModularSessionService, virtual_a3954_target},
    types::{
        ModularCommandFailure, ModularConnection, ModularListenerError, ModularRejection,
        ModularServiceError, ModularSessionView, ModularWriteResult,
    },
};

const READY_TIMEOUT: Duration = Duration::from_secs(15);
const MODEL: &str = "SoundcoreA3954";
const PRESET: &str = "В дороге";

/// A 1.x quick preset whose enabled fields the session can project.
const PRESET_FIELDS: &str = r#"[
    {"settingId":"ambientSoundMode","value":{"type":"string","value":"Normal"},"isEnabled":true},
    {"settingId":"wearingDetection","value":{"type":"bool","value":true},"isEnabled":true},
    {"settingId":"ambientSoundMode","value":{"type":"string","value":"Transparency"},"isEnabled":false}
]"#;

/// The curve a migrated preset writes, in tenths of a decibel.
const PRESET_GAINS: [i16; 10] = [-120, 0, 30, -30, 0, 0, 0, 0, 0, 0];

struct Recorder {
    updates: Mutex<Vec<ModularSessionView>>,
    sender: mpsc::Sender<ModularSessionView>,
}

impl Recorder {
    fn new() -> (Arc<Self>, mpsc::Receiver<ModularSessionView>) {
        let (sender, receiver) = mpsc::channel();
        (
            Arc::new(Self {
                updates: Mutex::new(Vec::new()),
                sender,
            }),
            receiver,
        )
    }
}

impl super::service::ModularSessionListener for Recorder {
    fn on_view(&self, view: ModularSessionView) -> Result<(), ModularListenerError> {
        self.updates
            .lock()
            .expect("the recorder is never poisoned")
            .push(view.clone());
        let _ = self.sender.send(view);
        Ok(())
    }
}

fn wait_for(
    updates: &mpsc::Receiver<ModularSessionView>,
    predicate: impl Fn(&ModularSessionView) -> bool,
) -> ModularSessionView {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let view = updates
            .recv_timeout(remaining)
            .expect("the session should publish the expected revision before the timeout");
        if predicate(&view) {
            return view;
        }
    }
}

fn wait_for_ready(updates: &mpsc::Receiver<ModularSessionView>) -> ModularSessionView {
    wait_for(updates, |view| {
        matches!(view.connection, ModularConnection::Ready { .. })
    })
}

fn ready_snapshot(view: &ModularSessionView) -> super::types::ModularSnapshot {
    match &view.connection {
        ModularConnection::Ready { snapshot } => snapshot.clone(),
        other => panic!("expected a ready connection, got {other:?}"),
    }
}

/// Paths of one migration attempt in a temporary directory.
struct Paths {
    directory: tempfile::TempDir,
    source: std::path::PathBuf,
    backup: std::path::PathBuf,
    destination: std::path::PathBuf,
}

impl Paths {
    fn new() -> Self {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let source = directory.path().join("openscq30_lib.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        Self {
            directory,
            source,
            backup,
            destination,
        }
    }

    fn migrate(&self) -> Result<ModularLegacyMergeOutcome, ModularLegacyMigrationError> {
        merge_legacy_profile_store(
            self.source.display().to_string(),
            self.backup.display().to_string(),
            self.destination.display().to_string(),
        )
    }
}

/// Builds the test 1.x database the Android client stores in its data directory.
fn legacy_fixture(path: &Path) -> Connection {
    let connection = Connection::open(path).expect("the fixture database opens");
    connection
        .execute_batch(include_str!("../../../lib/src/storage/migrations/0.sql"))
        .expect("the 1.x schema applies");
    connection
        .execute(
            "INSERT INTO paired_device (mac_address, model, is_demo) VALUES (?1, ?2, 0)",
            ("12:34:56:78:9A:BC", MODEL),
        )
        .expect("the saved device is stored");
    connection
        .execute(
            "INSERT INTO equalizer_profile (device_model, name, volume_adjustments)
             VALUES (?1, ?2, ?3)",
            (MODEL, PRESET, "[-120,0,30,-30,0,0,0,0,0]"),
        )
        .expect("the 1.x profile is stored");
    connection
        .execute(
            "INSERT INTO equalizer_profile (device_model, name, volume_adjustments)
             VALUES (?1, ?2, ?3)",
            ("SoundcoreA3062", PRESET, "[0,25]"),
        )
        .expect("a profile of another model is stored");
    connection
        .execute(
            "INSERT INTO quick_preset (device_model, name, fields) VALUES (?1, ?2, jsonb(?3))",
            (MODEL, PRESET, preset_fields_with_curve()),
        )
        .expect("the 1.x quick preset is stored");
    connection
        .execute(
            "INSERT INTO quick_preset (device_model, name, fields) VALUES (?1, ?2, jsonb(?3))",
            ("SoundcoreA3062", PRESET, PRESET_FIELDS),
        )
        .expect("a quick preset of another model is stored");
    connection
}

/// The preset fixture with the equalizer field that the session projects.
fn preset_fields_with_curve() -> String {
    let fields: serde_json::Value = serde_json::from_str(PRESET_FIELDS).expect("valid fixture");
    let mut fields = fields.as_array().expect("the fixture is a list").clone();
    fields.push(serde_json::json!({
        "settingId": "volumeAdjustments",
        "value": {"type": "i16Vec", "value": PRESET_GAINS},
        "isEnabled": true,
    }));
    serde_json::to_string(&fields).expect("the fixture serializes")
}

fn source_bytes(paths: &Paths) -> Vec<u8> {
    std::fs::read(&paths.source).expect("the source database is readable")
}

/// The stored profile of a public model code.
///
/// The shared contract after #273 normalizes a known `ProfileKey.model` to the
/// public code; the base revision copies the 1.x name verbatim. The assertion
/// goes through the same model mapping the resolver uses instead of pinning
/// either spelling, so it holds before and after the #273 merge.
fn profile_of<'a>(
    snapshot: &'a ProfileSnapshot,
    public_code: &str,
    name: &str,
) -> &'a openscl4_profiles::EqualizerProfile {
    snapshot
        .equalizer_profiles
        .iter()
        .find(|profile| {
            profile.key.name == name
                && super::profiles::stored_model_code(&profile.key.model) == public_code
        })
        .unwrap_or_else(|| panic!("the store holds the {public_code} profile {name}: {snapshot:?}"))
}

/// The stored quick preset of a public model code.
fn preset_of<'a>(
    snapshot: &'a ProfileSnapshot,
    public_code: &str,
    name: &str,
) -> &'a openscl4_profiles::QuickPreset {
    snapshot
        .quick_presets
        .iter()
        .find(|preset| {
            preset.key.name == name
                && super::profiles::stored_model_code(&preset.key.model) == public_code
        })
        .unwrap_or_else(|| panic!("the store holds the {public_code} preset {name}: {snapshot:?}"))
}

#[test]
fn the_migration_imports_models_names_and_values_and_keeps_the_source() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    let original = source_bytes(&paths);

    assert_eq!(
        paths.migrate().expect("the 1.x data migrates"),
        ModularLegacyMergeOutcome { imported: 4 },
        "both legacy profiles and both legacy presets are carried over"
    );

    assert_eq!(
        source_bytes(&paths),
        original,
        "the migration must not modify the source database"
    );
    assert!(paths.backup.exists(), "the retained 1.x snapshot is kept");
    let snapshot = ProfileStore::new(&paths.destination)
        .load()
        .expect("the migrated store is readable")
        .expect("the migrated store exists");
    assert_eq!(
        profile_of(&snapshot, "A3954", PRESET).volume_adjustments,
        [-120, 0, 30, -30, 0, 0, 0, 0, 0],
    );
    assert_eq!(
        profile_of(&snapshot, "A3062", PRESET).volume_adjustments,
        [0, 25],
    );
    let preset = preset_of(&snapshot, "A3954", PRESET);
    assert_eq!(preset.fields.len(), 4, "the field order and values stay");
    assert_eq!(
        preset.fields[0].value,
        PresetValue::String("Normal".to_owned())
    );
    assert_eq!(
        preset.fields[2].value,
        PresetValue::String("Transparency".to_owned())
    );
    assert_eq!(
        preset.fields[3].value,
        PresetValue::I16Vec(PRESET_GAINS.to_vec())
    );
    let backup = Connection::open(&paths.backup).expect("the retained snapshot opens");
    let retained: i64 = backup
        .query_row("SELECT count(*) FROM quick_preset", [], |row| row.get(0))
        .expect("the retained snapshot carries the presets");
    assert_eq!(retained, 2);

    // A retry after success adds nothing: the store already has every record, so
    // later edits of the 1.x database can neither replace nor duplicate them.
    drop(backup);
    let connection = Connection::open(&paths.source).expect("the source opens");
    connection
        .execute("DELETE FROM equalizer_profile", [])
        .expect("the source can be edited after the migration");
    drop(connection);
    assert_eq!(
        paths.migrate().expect("the second migration succeeds"),
        ModularLegacyMergeOutcome { imported: 0 },
        "a repeated merge is idempotent"
    );
    assert_eq!(
        ProfileStore::new(&paths.destination)
            .load()
            .expect("the migrated store is readable")
            .expect("the migrated store exists")
            .equalizer_profiles
            .len(),
        2,
        "a retry after success keeps the active store"
    );
}

/// A store an earlier 2.0 build wrote before the import existed is not replaced:
/// the 1.x records whose model and name are missing are added, while the store's
/// own records win a conflict.
#[test]
fn a_partial_store_keeps_its_records_and_merges_the_missing_ones() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: vec![EqualizerProfile {
                key: ProfileKey {
                    model: "A3954".to_owned(),
                    name: PRESET.to_owned(),
                },
                volume_adjustments: vec![9],
            }],
            quick_presets: vec![quick_preset("A3954", "Мой пресет")],
        })
        .expect("the session store is published");

    assert_eq!(
        paths.migrate().expect("the merge succeeds"),
        ModularLegacyMergeOutcome { imported: 3 },
        "the missing records are the other model's profile and preset and the A3954 preset"
    );

    let merged = ProfileStore::new(&paths.destination)
        .load()
        .expect("the merged store is readable")
        .expect("the merged store exists");
    assert_eq!(
        profile_of(&merged, "A3954", PRESET).volume_adjustments,
        [9],
        "the 2.0 record wins the same model and name"
    );
    assert_eq!(
        profile_of(&merged, "A3062", PRESET).volume_adjustments,
        [0, 25],
        "a missing 1.x record is added"
    );
    assert!(
        preset_of(&merged, "A3062", PRESET).key.model == "A3062",
        "the missing 1.x quick preset of another model is added"
    );
    assert!(
        preset_of(&merged, "A3954", PRESET).key.name == PRESET,
        "the missing 1.x quick preset is added"
    );
    assert!(
        preset_of(&merged, "A3954", "Мой пресет").key.name == "Мой пресет",
        "the session's own preset is preserved"
    );
    assert_eq!(merged.equalizer_profiles.len(), 2);
    assert_eq!(
        merged.quick_presets.len(),
        3,
        "the session's own preset and the two missing 1.x presets"
    );
}

/// A repeated merge finds every key in the store, adds nothing and does not rewrite
/// the active file.
#[test]
fn a_repeated_merge_does_not_duplicate_or_rewrite_the_store() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    assert_eq!(
        paths.migrate().expect("the 1.x data migrates"),
        ModularLegacyMergeOutcome { imported: 4 }
    );
    let active = std::fs::read(&paths.destination).expect("the active store is readable");

    assert_eq!(
        paths.migrate().expect("the repeated merge succeeds"),
        ModularLegacyMergeOutcome { imported: 0 }
    );
    assert_eq!(
        std::fs::read(&paths.destination).expect("the active store is readable"),
        active,
        "a merge that adds nothing leaves the active store untouched"
    );
    let snapshot = ProfileStore::new(&paths.destination)
        .load()
        .expect("the merged store is readable")
        .expect("the merged store exists");
    assert_eq!(snapshot.equalizer_profiles.len(), 2, "no duplicate profile");
    assert_eq!(snapshot.quick_presets.len(), 2, "no duplicate preset");
}

/// A store an earlier 2.0 build wrote before the import existed is not replaced:
/// the 1.x records whose model and name are missing are added, while the store's
/// own records win a conflict.
#[test]
fn a_corrupt_legacy_record_keeps_the_source_and_can_be_retried() {
    let paths = Paths::new();
    let connection = legacy_fixture(&paths.source);
    connection
        .execute("UPDATE quick_preset SET fields = jsonb('{}')", [])
        .expect("the fixture becomes invalid");
    let original = source_bytes(&paths);

    assert!(matches!(
        paths.migrate(),
        Err(ModularLegacyMigrationError::InvalidLegacyRecord)
    ));
    assert_eq!(
        source_bytes(&paths),
        original,
        "a corrupt row must not change or remove the source"
    );
    assert!(
        !paths.backup.exists(),
        "an unreadable snapshot is not published"
    );
    assert!(
        !paths.destination.exists(),
        "a failed migration does not publish a partial store"
    );

    connection
        .execute(
            "UPDATE quick_preset SET fields = jsonb(?1)",
            [preset_fields_with_curve()],
        )
        .expect("the invalid rows are repaired");
    assert_eq!(
        paths.migrate().expect("the retry after a repair succeeds"),
        ModularLegacyMergeOutcome { imported: 4 }
    );
    assert!(
        !paths.backup.exists() || paths.destination.exists(),
        "the repaired migration publishes its store"
    );
    assert!(
        ProfileStore::new(&paths.destination)
            .load()
            .unwrap()
            .is_some()
    );
}

#[test]
fn a_corrupt_active_store_is_reported_and_the_source_is_retained() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    std::fs::write(&paths.destination, b"{not a profile store}").expect("the store is corrupt");
    let original = source_bytes(&paths);

    assert!(matches!(
        paths.migrate(),
        Err(ModularLegacyMigrationError::StoreUnreadable)
    ));
    assert_eq!(source_bytes(&paths), original);
    assert!(
        !paths.backup.exists(),
        "the unreadable destination is reported before a snapshot is retained"
    );

    // The user or the client fixes the damaged destination; the next attempt
    // starts from the untouched source and publishes a complete store.
    std::fs::remove_file(&paths.destination).expect("the damaged store is removed");
    assert_eq!(
        paths.migrate().expect("the retry after a repair succeeds"),
        ModularLegacyMergeOutcome { imported: 4 }
    );
    assert!(paths.backup.exists());
}

#[test]
fn an_interrupted_destination_write_is_retried_from_the_retained_snapshot() {
    let paths = Paths::new();
    let connection = legacy_fixture(&paths.source);
    // The destination directory does not exist yet: the atomic write cannot be
    // staged after the 1.x snapshot was already retained.
    let missing_parent = paths.directory.path().join("not-created");
    let destination = missing_parent.join("profiles.json");
    let result = merge_legacy_profile_store(
        paths.source.display().to_string(),
        paths.backup.display().to_string(),
        destination.display().to_string(),
    );
    assert!(matches!(
        result,
        Err(ModularLegacyMigrationError::Io | ModularLegacyMigrationError::StoreIo)
    ));
    assert!(
        paths.backup.exists(),
        "the snapshot survives the interruption"
    );
    assert!(!destination.exists(), "no partial store is published");
    let retained = std::fs::read(&paths.backup).expect("the snapshot is readable");

    // Later 1.x edits do not leak into the retry: the retained snapshot supplies
    // the exact data the interrupted attempt prepared.
    connection
        .execute("DELETE FROM equalizer_profile", [])
        .expect("the source can be edited after the interrupted attempt");
    drop(connection);
    std::fs::create_dir(&missing_parent).expect("the destination directory is created");
    assert_eq!(
        merge_legacy_profile_store(
            paths.source.display().to_string(),
            paths.backup.display().to_string(),
            destination.display().to_string(),
        )
        .expect("the retry publishes the retained snapshot"),
        ModularLegacyMergeOutcome { imported: 4 }
    );
    assert_eq!(
        std::fs::read(&paths.backup).expect("the snapshot is readable after the retry"),
        retained,
        "the retained snapshot is reused unchanged"
    );
    let snapshot = ProfileStore::new(&destination)
        .load()
        .expect("the retried store is readable")
        .expect("the retried store exists");
    assert_eq!(
        snapshot.equalizer_profiles.len(),
        2,
        "the retry publishes the snapshot retained before the interruption"
    );
}

#[test]
fn a_retained_snapshot_is_retried_after_the_source_disappears() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    // The destination directory is missing, so the first attempt retains the
    // snapshot and stops before activation.
    let missing_parent = paths.directory.path().join("not-created");
    let destination = missing_parent.join("profiles.json");
    merge_legacy_profile_store(
        paths.source.display().to_string(),
        paths.backup.display().to_string(),
        destination.display().to_string(),
    )
    .expect_err("the missing destination directory stops the activation");
    assert!(paths.backup.exists(), "the snapshot is retained");
    // The user or the OS removed the 1.x database before the retry; the retained
    // snapshot still supplies the exact data and the migration completes.
    std::fs::remove_file(&paths.source).expect("the source is removed");
    std::fs::create_dir(&missing_parent).expect("the destination directory is created");
    assert_eq!(
        merge_legacy_profile_store(
            paths.source.display().to_string(),
            paths.backup.display().to_string(),
            destination.display().to_string(),
        )
        .expect("the retained snapshot activates without the source"),
        ModularLegacyMergeOutcome { imported: 4 }
    );
    let snapshot = ProfileStore::new(&destination)
        .load()
        .expect("the retried store is readable")
        .expect("the retried store exists");
    assert_eq!(snapshot.equalizer_profiles.len(), 2);
    assert_eq!(snapshot.quick_presets.len(), 2);
}

#[test]
fn a_slot_resolves_by_model_and_name_across_both_model_spellings() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![
                quick_preset("A3954", "В дороге"),
                quick_preset("A3954", "Тихий"),
                quick_preset("A3062", "В дороге"),
            ],
        })
        .expect("the store is published");

    assert_eq!(
        stored_quick_preset_names(
            paths.destination.display().to_string(),
            "SoundcoreA3954".to_owned()
        )
        .expect("the public store is readable"),
        ["В дороге", "Тихий"],
        "a 1.x slot model resolves to the public model code",
    );
    assert_eq!(
        stored_quick_preset_names(paths.destination.display().to_string(), "A3954".to_owned())
            .expect("the store is readable"),
        ["В дороге", "Тихий"],
    );
    assert_eq!(
        stored_quick_preset_names(
            paths.destination.display().to_string(),
            "SoundcoreA3062".to_owned()
        )
        .expect("the store is readable"),
        ["В дороге"],
        "the same preset name belongs to each model separately",
    );
    assert!(
        stored_quick_preset_names(
            paths.destination.display().to_string(),
            "SoundcoreA3949".to_owned()
        )
        .expect("the store is readable")
        .is_empty(),
        "a model without migrated presets resolves to an empty library"
    );
}

#[test]
fn a_store_written_with_the_raw_1_x_model_keys_still_resolves() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    // On the base revision the shared migration copies the 1.x model name\n    // verbatim; the known-only contract after #273 writes the public code. This\n    // compatibility test pins the raw spelling the base revision produces.
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![quick_preset(MODEL, PRESET)],
        })
        .expect("the raw-key store is published");

    assert_eq!(
        stored_quick_preset_names(paths.destination.display().to_string(), "A3954".to_owned())
            .expect("the compatibility store is readable"),
        [PRESET],
        "a public model request resolves a raw 1.x store key",
    );
    assert_eq!(
        stored_quick_preset_names(paths.destination.display().to_string(), MODEL.to_owned())
            .expect("the compatibility store is readable"),
        [PRESET],
    );
}

#[test]
fn a_missing_store_is_an_empty_library_and_a_damaged_one_is_typed() {
    let paths = Paths::new();
    assert!(
        stored_quick_preset_names(paths.destination.display().to_string(), MODEL.to_owned())
            .expect("a store that does not exist yet is empty")
            .is_empty()
    );

    std::fs::write(&paths.destination, b"{not a profile store}").expect("the store is corrupt");
    assert!(matches!(
        stored_quick_preset_names(paths.destination.display().to_string(), MODEL.to_owned()),
        Err(ModularProfileStoreError::Unreadable)
    ));
}

#[test]
fn a_migrated_quick_preset_applies_to_the_virtual_a3954() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    paths.migrate().expect("the 1.x data migrates");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);

    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    assert_eq!(
        ready_snapshot(&ready).mode,
        Some(super::types::ModularSoundMode::NoiseCanceling),
        "the virtual device starts in noise canceling mode",
    );

    let applied = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            paths.destination.display().to_string(),
            "SoundcoreA3954".to_owned(),
            PRESET.to_owned(),
            stored_revision(
                &paths.destination.display().to_string(),
                "SoundcoreA3954",
                PRESET,
            ),
        )
        .expect("the migrated slot applies");
    assert_eq!(
        applied.omitted_fields, 1,
        "only the sound mode and equalizer are part of the session projection"
    );
    let ModularWriteResult::Applied { snapshot } = applied.result else {
        panic!(
            "the migrated preset should be confirmed: {:?}",
            applied.result
        );
    };
    assert_eq!(snapshot.mode, Some(super::types::ModularSoundMode::Normal));
    assert_eq!(snapshot.mode_position, Some(6));
    let equalizer = snapshot
        .equalizer
        .expect("the A3954 reports its confirmed curve");
    assert_eq!(
        equalizer.gains_tenths,
        PRESET_GAINS.map(i32::from).to_vec(),
        "the migrated curve is confirmed by a fresh state response"
    );

    // The 1.x database keeps the saved devices the update must not lose.
    let source = Connection::open(&paths.source).expect("the source is still readable");
    let saved: (String, String) = source
        .query_row("SELECT mac_address, model FROM paired_device", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .expect("the saved device survives the migration");
    assert_eq!(saved, ("12:34:56:78:9A:BC".to_owned(), MODEL.to_owned()));

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_slot_resolves_after_the_shared_model_normalization() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![quick_preset("A3954", PRESET)],
        })
        .expect("the store is published");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    assert_eq!(
        ready_snapshot(&ready).mode,
        Some(super::types::ModularSoundMode::NoiseCanceling)
    );

    // After #273 the store carries the public model code; a Room slot still\n    // stores the 1.x model name, and the base-revision store keeps that name too.
    let applied = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            paths.destination.display().to_string(),
            MODEL.to_owned(),
            PRESET.to_owned(),
            stored_revision(&paths.destination.display().to_string(), MODEL, PRESET),
        )
        .expect("the slot resolves to the public model code");
    let ModularWriteResult::Applied { snapshot } = applied.result else {
        panic!("the preset should be confirmed: {:?}", applied.result);
    };
    assert_eq!(snapshot.mode, Some(super::types::ModularSoundMode::Normal));

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_stale_revision_stored_preset_is_rejected_before_any_frame() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![quick_preset("A3954", PRESET)],
        })
        .expect("the store is published");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let store_path = paths.destination.display().to_string();

    // The surface action was accepted against this revision.
    let applied = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            store_path.clone(),
            "A3954".to_owned(),
            PRESET.to_owned(),
            stored_revision(&store_path.clone(), "A3954", PRESET),
        )
        .expect("the preset applies at the displayed revision");
    let ModularWriteResult::Applied {
        snapshot: applied_snapshot,
    } = &applied.result
    else {
        panic!("the preset should be confirmed: {:?}", applied.result);
    };
    // The result returns at the final confirmation; wait for the mirrored view to settle on it
    // before treating its revision as the one the stale requests must not change.
    let after_apply = wait_for(&updates, |view| {
        matches!(
            &view.connection,
            ModularConnection::Ready { snapshot }
                if snapshot.mode == applied_snapshot.mode
                    && snapshot.mode_position == applied_snapshot.mode_position
                    && snapshot.equalizer == applied_snapshot.equalizer
        )
    });
    assert!(after_apply.revision > ready.revision);

    // The revision changes before the queued preset action reaches the service.
    let stale = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            store_path.clone(),
            "A3954".to_owned(),
            PRESET.to_owned(),
            stored_revision(&store_path, "A3954", PRESET),
        )
        .expect("a stale revision is a typed result");
    assert_eq!(stale.omitted_fields, 0);
    assert!(matches!(
        stale.result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        }
    ));
    assert_eq!(
        service.current_view().revision,
        after_apply.revision,
        "a stale stored preset action sends no frame and publishes no revision"
    );

    let wrong_token = service
        .apply_stored_quick_preset(
            after_apply.session_token + 1,
            after_apply.revision,
            paths.destination.display().to_string(),
            "A3954".to_owned(),
            PRESET.to_owned(),
            stored_revision(&paths.destination.display().to_string(), "A3954", PRESET),
        )
        .expect("a stale token is a typed result");
    assert!(matches!(
        wrong_token.result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleSession,
        }
    ));
    assert_eq!(
        service.current_view().revision,
        after_apply.revision,
        "a stale session token sends no frame and publishes no revision"
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_stored_strength_sets_the_shared_scale_position() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![
                super::profiles::test_quick_preset(
                    "A3954",
                    "Ночной",
                    vec![
                        super::profiles::test_preset_field(
                            "ambientSoundMode",
                            PresetValue::String("NoiseCanceling".to_owned()),
                            true,
                        ),
                        super::profiles::test_preset_field(
                            "manualNoiseCanceling",
                            PresetValue::I32(3),
                            true,
                        ),
                    ],
                ),
                super::profiles::test_quick_preset(
                    "A3954",
                    "Разговор",
                    vec![
                        super::profiles::test_preset_field(
                            "ambientSoundMode",
                            PresetValue::String("Transparency".to_owned()),
                            true,
                        ),
                        super::profiles::test_preset_field(
                            "manualTransparency",
                            PresetValue::I32(3),
                            true,
                        ),
                    ],
                ),
            ],
        })
        .expect("the store is published");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let mut current = wait_for_ready(&updates);

    // The shared client scale owns the position: noise canceling at strength 3
    // is 6 + 3, transparency at strength 3 is 6 - 3.
    for (index, (name, mode, position)) in [
        (
            "Ночной",
            super::types::ModularSoundMode::NoiseCanceling,
            9_i32,
        ),
        (
            "Разговор",
            super::types::ModularSoundMode::Transparency,
            3_i32,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let applied = service
            .apply_stored_quick_preset(
                current.session_token,
                current.revision,
                paths.destination.display().to_string(),
                "A3954".to_owned(),
                name.to_owned(),
                stored_revision(&paths.destination.display().to_string(), "A3954", name),
            )
            .expect("the stored preset applies");
        let ModularWriteResult::Applied { snapshot } = applied.result else {
            panic!(
                "the shared scale write should be confirmed: {:?}",
                applied.result
            );
        };
        assert_eq!(snapshot.mode, Some(mode));
        assert_eq!(snapshot.mode_position, Some(position));
        assert_eq!(applied.omitted_fields, 0);
        if index == 0 {
            // The next write binds to the mirrored view, so wait until it settles on this confirmation.
            current = wait_for(&updates, |view| {
                matches!(
                    &view.connection,
                    ModularConnection::Ready { snapshot }
                        if snapshot.mode.as_ref() == Some(&mode)
                            && snapshot.mode_position == Some(position)
                )
            });
        }
    }

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_slot_of_another_model_or_a_missing_slot_is_refused_before_a_frame() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    paths.migrate().expect("the 1.x data migrates");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let before = ready_snapshot(&ready);

    let mismatch = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            paths.destination.display().to_string(),
            "SoundcoreA3062".to_owned(),
            PRESET.to_owned(),
            stored_revision(
                &paths.destination.display().to_string(),
                "SoundcoreA3062",
                PRESET,
            ),
        )
        .expect_err("another model's slot is refused");
    assert!(matches!(
        mismatch,
        ModularServiceError::StoredPresetModelMismatch
    ));
    let missing = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            paths.destination.display().to_string(),
            MODEL.to_owned(),
            "missing".to_owned(),
            stored_revision(&paths.destination.display().to_string(), MODEL, "missing"),
        )
        .expect_err("a missing slot is refused");
    assert!(matches!(missing, ModularServiceError::StoredPresetNotFound));
    let missing_store = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            paths
                .directory
                .path()
                .join("missing.json")
                .display()
                .to_string(),
            MODEL.to_owned(),
            PRESET.to_owned(),
            stored_revision(
                &paths
                    .directory
                    .path()
                    .join("missing.json")
                    .display()
                    .to_string(),
                MODEL,
                PRESET,
            ),
        )
        .expect_err("a store that does not exist yet has no slot");
    assert!(matches!(
        missing_store,
        ModularServiceError::StoredPresetNotFound
    ));
    let corrupt_store = paths.directory.path().join("corrupt.json");
    std::fs::write(&corrupt_store, b"{not a profile store}").expect("the store is corrupt");
    let unreadable = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            corrupt_store.display().to_string(),
            MODEL.to_owned(),
            PRESET.to_owned(),
            stored_revision(&corrupt_store.display().to_string(), MODEL, PRESET),
        )
        .expect_err("a corrupt store is refused");
    assert!(matches!(
        unreadable,
        ModularServiceError::ProfileStoreUnavailable
    ));

    // The refusals happen before transmission: the confirmed state is unchanged.
    let current = service.current_view();
    assert_eq!(ready_snapshot(&current), before);

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_preset_outside_the_projection_is_a_typed_refusal() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![super::profiles::test_quick_preset(
                "A3954",
                "Только детекция",
                vec![super::profiles::test_preset_field(
                    "wearingDetection",
                    PresetValue::Bool(true),
                    true,
                )],
            )],
        })
        .expect("the store is published");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);

    let refused = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            paths.destination.display().to_string(),
            MODEL.to_owned(),
            "Только детекция".to_owned(),
            stored_revision(
                &paths.destination.display().to_string(),
                MODEL,
                "Только детекция",
            ),
        )
        .expect("the refusal is a typed result");
    assert_eq!(refused.omitted_fields, 1);
    assert_eq!(
        refused.preset_revision, 0,
        "a refusal that applied no field reports no applied record version"
    );
    assert!(matches!(
        refused.result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting,
        } | ModularWriteResult::Failed {
            failure: ModularCommandFailure::Rejected {
                reason: ModularRejection::UnsupportedSetting,
            },
        }
    ));

    subscription.unsubscribe();
    let _ = service.close_session();
}

/// The version of a stored record, read the way a client reads it before it
/// forms an action. A record the store does not hold reports `0`; the service
/// refuses such a request because the record itself is missing. A store that
/// cannot be read forms no version at all and reports `0` as well: the service
/// refuses that request with its own typed cause instead.
fn displayed_preset(
    store: &str,
    model: &str,
    name: &str,
    view: &ModularSessionView,
) -> super::types::ModularStoredPresetTarget {
    super::types::ModularStoredPresetTarget {
        model: model.to_owned(),
        name: name.to_owned(),
        generation: view.generation,
        preset_revision: stored_revision(store, model, name),
    }
}

fn stored_revision(store: &str, model: &str, name: &str) -> u64 {
    let identities = match stored_quick_preset_identities(store.to_owned(), model.to_owned()) {
        Ok(identities) => identities,
        Err(ModularProfileStoreError::Unreadable) => return 0,
        Err(other) => panic!("the stored presets are readable: {other}"),
    };
    identities
        .into_iter()
        .find(|identity| identity.name == name)
        .map(|identity| identity.revision)
        .unwrap_or_default()
}

fn quick_preset(model: &str, name: &str) -> openscl4_profiles::QuickPreset {
    super::profiles::test_quick_preset(
        model,
        name,
        vec![
            super::profiles::test_preset_field(
                "ambientSoundMode",
                PresetValue::String("Normal".to_owned()),
                true,
            ),
            super::profiles::test_preset_field(
                "volumeAdjustments",
                PresetValue::I16Vec(PRESET_GAINS.to_vec()),
                true,
            ),
        ],
    )
}

/// The shared migration never changes a source it cannot read; a missing source
/// is reported as a typed legacy database failure so the client can skip a fresh
/// install before it calls the migration.
#[test]
fn a_missing_source_is_a_typed_failure_that_publishes_nothing() {
    let paths = Paths::new();
    assert!(matches!(
        paths.migrate(),
        Err(ModularLegacyMigrationError::LegacyDatabase)
    ));
    assert!(!paths.backup.exists());
    assert!(!paths.destination.exists());
}

/// The shared migration rejects a destination that is the source file.
#[test]
fn overlapping_paths_are_refused_without_touching_the_source() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    let original = source_bytes(&paths);
    let result = merge_legacy_profile_store(
        paths.source.display().to_string(),
        paths.backup.display().to_string(),
        paths.source.display().to_string(),
    );
    assert!(matches!(
        result,
        Err(ModularLegacyMigrationError::PathsOverlap)
    ));
    assert_eq!(source_bytes(&paths), original);
}

/// The retained snapshot is the complete 1.x database, including a committed WAL.
#[test]
fn the_retained_snapshot_includes_committed_wal_updates() {
    let paths = Paths::new();
    let connection = legacy_fixture(&paths.source);
    connection
        .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;")
        .expect("the source uses WAL");
    connection
        .execute(
            "UPDATE equalizer_profile SET volume_adjustments = '[22]' WHERE device_model = ?1 AND name = ?2",
            (MODEL, PRESET),
        )
        .expect("a committed WAL update exists");
    assert!(paths.source.with_extension("sqlite-wal").exists());
    drop(connection);

    paths
        .migrate()
        .expect("the migration reads the committed WAL");
    let retained = Connection::open(&paths.backup).expect("the retained snapshot opens");
    let gains: String = retained
        .query_row(
            "SELECT volume_adjustments FROM equalizer_profile WHERE device_model = ?1 AND name = ?2",
            (MODEL, PRESET),
            |row| row.get(0),
        )
        .expect("the retained snapshot has the committed update");
    assert_eq!(gains, "[22]");
}

/// The completed-migration marker check reads the store it claims was published.
#[test]
fn the_store_summary_distinguishes_a_missing_store_from_a_readable_one() {
    let paths = Paths::new();
    assert!(matches!(
        stored_profile_store_summary(paths.destination.display().to_string()),
        Err(ModularProfileStoreError::Missing)
    ));

    drop(legacy_fixture(&paths.source));
    paths.migrate().expect("the 1.x data migrates");
    let summary = stored_profile_store_summary(paths.destination.display().to_string())
        .expect("the published store is readable");
    assert_eq!(summary.equalizer_profiles, 2);
    assert_eq!(summary.quick_presets, 2);

    std::fs::write(&paths.destination, b"{not a profile store}").expect("the store is corrupt");
    assert!(matches!(
        stored_profile_store_summary(paths.destination.display().to_string()),
        Err(ModularProfileStoreError::Unreadable)
    ));
}

/// A strength whose mode is disabled cannot be expressed as a measured write.
#[test]
fn a_strength_without_its_mode_is_a_typed_refusal() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![super::profiles::test_quick_preset(
                "A3954",
                "Только сила",
                vec![super::profiles::test_preset_field(
                    "manualNoiseCanceling",
                    PresetValue::I32(3),
                    true,
                )],
            )],
        })
        .expect("the store is published");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let before = ready_snapshot(&ready);

    let refused = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            paths.destination.display().to_string(),
            "A3954".to_owned(),
            "Только сила".to_owned(),
            stored_revision(
                &paths.destination.display().to_string(),
                "A3954",
                "Только сила",
            ),
        )
        .expect("the refusal is a typed result");
    assert_eq!(
        refused.omitted_fields, 1,
        "the unapplied strength is counted as omitted"
    );
    assert!(matches!(
        refused.result,
        ModularWriteResult::Rejected {
            reason: ModularRejection::UnsupportedSetting,
        }
    ));
    assert_eq!(
        ready_snapshot(&service.current_view()),
        before,
        "the refusal must not confirm the current state as applied"
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

/// A strength that belongs to another mode is stored data outside the applied mode.
#[test]
fn a_strength_of_another_mode_is_counted_as_omitted() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![super::profiles::test_quick_preset(
                "A3954",
                "Нормальный с чужой силой",
                vec![
                    super::profiles::test_preset_field(
                        "ambientSoundMode",
                        PresetValue::String("Normal".to_owned()),
                        true,
                    ),
                    super::profiles::test_preset_field(
                        "manualNoiseCanceling",
                        PresetValue::I32(3),
                        true,
                    ),
                ],
            )],
        })
        .expect("the store is published");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);

    let applied = service
        .apply_stored_quick_preset(
            ready.session_token,
            ready.revision,
            paths.destination.display().to_string(),
            "A3954".to_owned(),
            "Нормальный с чужой силой".to_owned(),
            stored_revision(
                &paths.destination.display().to_string(),
                "A3954",
                "Нормальный с чужой силой",
            ),
        )
        .expect("the stored mode applies");
    assert_eq!(applied.omitted_fields, 1);
    let ModularWriteResult::Applied { snapshot } = applied.result else {
        panic!("the normal mode should be confirmed: {:?}", applied.result);
    };
    assert_eq!(snapshot.mode, Some(super::types::ModularSoundMode::Normal));
    assert_eq!(snapshot.mode_position, Some(6));

    subscription.unsubscribe();
    let _ = service.close_session();
}

/// An unknown or legacy-only model keeps its stored spelling verbatim.
#[test]
fn an_unknown_model_key_resolves_only_with_its_own_spelling() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![
                quick_preset("SoundcoreDevelopment", PRESET),
                quick_preset("SoundcoreUnknownModel", "Другой"),
            ],
        })
        .expect("the store is published");

    assert_eq!(
        stored_quick_preset_names(
            paths.destination.display().to_string(),
            "SoundcoreDevelopment".to_owned()
        )
        .expect("the store is readable"),
        [PRESET],
    );
    assert!(
        stored_quick_preset_names(
            paths.destination.display().to_string(),
            "Development".to_owned()
        )
        .expect("the store is readable")
        .is_empty(),
        "a stripped spelling of an unknown model is a different key",
    );
    assert_eq!(
        stored_quick_preset_names(
            paths.destination.display().to_string(),
            "SoundcoreUnknownModel".to_owned()
        )
        .expect("the store is readable"),
        ["Другой"],
    );
}

fn latest_ready_view(
    updates: &mpsc::Receiver<ModularSessionView>,
    after_revision: u64,
) -> ModularSessionView {
    wait_for(updates, |view| {
        view.revision > after_revision && matches!(view.connection, ModularConnection::Ready { .. })
    })
}

fn settled_view(service: &ModularSessionService, after_revision: u64) -> ModularSessionView {
    let deadline = Instant::now() + READY_TIMEOUT;
    loop {
        let view = service.current_view();
        if view.revision > after_revision
            && matches!(view.connection, ModularConnection::Ready { .. })
        {
            std::thread::sleep(Duration::from_millis(100));
            let settled = service.current_view();
            assert!(matches!(
                settled.connection,
                ModularConnection::Ready { .. }
            ));
            return settled;
        }
        assert!(
            Instant::now() < deadline,
            "the session did not become ready"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn local_profiles_save_apply_export_delete_and_keep_revision_consistency() {
    let paths = Paths::new();
    let store = paths.destination.display().to_string();
    let service = ModularSessionService::new();
    service.set_profile_store(store.clone());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let initial_snapshot = ready_snapshot(&ready);
    let original_curve = initial_snapshot
        .equalizer
        .expect("the confirmed state reports a curve")
        .gains_tenths;
    assert!(
        initial_snapshot
            .catalog
            .iter()
            .any(|entry| entry.setting_id.0.to_string() == "customEqualizerProfile"),
        "a configured profile store publishes the local profile row"
    );

    let add_profile = r#"{"type":"modifiableSelectCommand","value":{"type":"add","name":"Дом"}}"#;
    let saved = service
        .write_setting(
            ready.session_token,
            ready.revision,
            "customEqualizerProfile".to_owned(),
            add_profile.to_owned(),
        )
        .expect("the local profile save is a typed result");
    let ModularWriteResult::Applied {
        snapshot: saved_snapshot,
    } = saved
    else {
        panic!("saving a local profile should be applied: {saved:?}");
    };
    assert!(
        saved_snapshot.catalog.iter().any(|entry| {
            entry.setting_id.0.to_string() == "customEqualizerProfile"
                && format!("{:?}", entry.setting.0).contains("Дом")
        }),
        "the applied result snapshot carries the saved profile"
    );
    let saved_view = latest_ready_view(&updates, ready.revision);
    assert_eq!(saved_view.revision, ready.revision + 1);
    let saved_snapshot = ready_snapshot(&saved_view);
    assert!(
        saved_snapshot.catalog.iter().any(|entry| {
            matches!(
                &entry.setting.0,
                Setting::ModifiableSelect { setting, .. } if setting.options.iter().any(|option| option == "Дом")
            )
        }),
        "the published local revision lists the saved profile"
    );
    assert_eq!(
        service
            .write_setting(
                ready.session_token,
                ready.revision,
                "ambientSoundMode".to_owned(),
                r#"{"type":"string","value":"Normal"}"#.to_owned(),
            )
            .expect("the stale write is a typed result"),
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        },
        "a write decided before the local revision is stale"
    );
    let curve = serde_json::json!({"type":"i16Vec","value":[0,0,0,0,0,0,0,0]}).to_string();
    let changed = service
        .write_setting(
            saved_view.session_token,
            saved_view.revision,
            "volumeAdjustments".to_owned(),
            curve,
        )
        .expect("the equalizer write runs through the session");
    let ModularWriteResult::Applied {
        snapshot: changed_snapshot,
    } = changed
    else {
        panic!("the equalizer write should be confirmed: {changed:?}");
    };
    assert_eq!(
        changed_snapshot.equalizer.expect("curve").gains_tenths,
        vec![0; 10]
    );
    let changed_view = latest_ready_view(&updates, saved_view.revision);
    assert!(
        changed_view.revision > saved_view.revision,
        "a device revision stays newer than the local profile revision"
    );
    let applied = service
        .write_setting(
            changed_view.session_token,
            changed_view.revision,
            "customEqualizerProfile".to_owned(),
            r#"{"type":"string","value":"Дом"}"#.to_owned(),
        )
        .expect("applying the saved profile is a session write");
    let ModularWriteResult::Applied {
        snapshot: applied_snapshot,
    } = applied
    else {
        panic!("applying the saved profile should be confirmed: {applied:?}");
    };
    assert_eq!(
        applied_snapshot
            .equalizer
            .expect("the applied profile reports its curve")
            .gains_tenths,
        original_curve
    );
    let applied_view = latest_ready_view(&updates, changed_view.revision);

    let selection = service
        .write_setting(
            applied_view.session_token,
            applied_view.revision,
            "exportCustomEqualizerProfiles".to_owned(),
            r#"{"type":"stringVec","value":["Дом"]}"#.to_owned(),
        )
        .expect("selecting export profiles is a typed local write");
    assert!(
        matches!(selection, ModularWriteResult::Applied { .. }),
        "export selection should be applied: {selection:?}"
    );
    let exported_view = latest_ready_view(&updates, applied_view.revision);
    let exported_snapshot = ready_snapshot(&exported_view);
    let exported_json = exported_snapshot
        .catalog
        .iter()
        .find_map(|entry| match &entry.setting.0 {
            Setting::Information { value, .. }
                if entry.setting_id.0.to_string() == "exportCustomEqualizerProfilesOutput" =>
            {
                Some(value.clone())
            }
            _ => None,
        })
        .expect("the export output row carries the selected profile document");
    assert!(
        exported_json.contains("Дом"),
        "the export output lists the selected profile: {exported_json}"
    );
    let invalid_selection = service
        .write_setting(
            exported_view.session_token,
            exported_view.revision,
            "exportCustomEqualizerProfiles".to_owned(),
            r#"{"type":"stringVec","value":["Нет такого"]}"#.to_owned(),
        )
        .expect("an unknown export name is a typed rejection");
    assert_eq!(
        invalid_selection,
        ModularWriteResult::Rejected {
            reason: ModularRejection::InvalidValue,
        }
    );

    let delete_profile =
        r#"{"type":"modifiableSelectCommand","value":{"type":"remove","name":"Дом"}}"#;
    let deleted = service
        .write_setting(
            exported_view.session_token,
            exported_view.revision,
            "customEqualizerProfile".to_owned(),
            delete_profile.to_owned(),
        )
        .expect("deleting a local profile is a typed local write");
    assert!(
        matches!(deleted, ModularWriteResult::Applied { .. }),
        "profile deletion should be applied: {deleted:?}"
    );
    let deleted_view = latest_ready_view(&updates, exported_view.revision);
    let deleted_snapshot = ready_snapshot(&deleted_view);
    assert!(
        !deleted_snapshot.catalog.iter().any(|entry| {
            matches!(
                &entry.setting.0,
                Setting::ModifiableSelect { setting, .. } if setting.options.iter().any(|option| option == "Дом")
            )
        }),
        "the deleted profile disappears from the published catalog"
    );
    let library = ProfileStore::new(&paths.destination)
        .load_library()
        .expect("the store is readable")
        .expect("the store exists");
    assert!(library.snapshot.equalizer_profile("A3954", "Дом").is_none());
    assert!(
        library
            .deleted_equalizer_profiles
            .iter()
            .any(|key| { key.model == "A3954" && key.name == "Дом" })
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn local_profile_import_validates_the_whole_document_before_writing() {
    let paths = Paths::new();
    let store = paths.destination.display().to_string();
    let service = ModularSessionService::new();
    service.set_profile_store(store.clone());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);

    let bad = serde_json::json!({
        "type": "string",
        "value": "not a profiles document"
    })
    .to_string();
    let rejected = service
        .write_setting(
            ready.session_token,
            ready.revision,
            "importCustomEqualizerProfiles".to_owned(),
            bad,
        )
        .expect("an invalid import is a typed rejection");
    assert_eq!(
        rejected,
        ModularWriteResult::Rejected {
            reason: ModularRejection::InvalidValue,
        }
    );
    assert!(
        !paths.destination.exists(),
        "a rejected import publishes no store"
    );

    let imported = serde_json::json!({
        "name": "Импорт",
        "volumeAdjustments": [-12.0, 0.0, 3.0, -3.0, 0.0, 0.0, 0.0, 0.0]
    });
    let document = serde_json::json!({
        "type": "string",
        "value": serde_json::to_string(&vec![imported]).expect("document JSON"),
    })
    .to_string();
    let applied = service
        .write_setting(
            ready.session_token,
            ready.revision,
            "importCustomEqualizerProfiles".to_owned(),
            document,
        )
        .expect("a valid import is a typed local write");
    assert!(
        matches!(applied, ModularWriteResult::Applied { .. }),
        "the valid import should be applied: {applied:?}"
    );
    let imported_view = latest_ready_view(&updates, ready.revision);
    let imported_snapshot = ready_snapshot(&imported_view);
    assert!(imported_snapshot.catalog.iter().any(|entry| {
        matches!(
            &entry.setting.0,
            Setting::ModifiableSelect { setting, .. }
                if setting.options.iter().any(|option| option == "Импорт")
        )
    }));
    let library = ProfileStore::new(&paths.destination)
        .load_library()
        .expect("the store is readable")
        .expect("the store exists");
    assert_eq!(
        library
            .snapshot
            .equalizer_profile("A3954", "Импорт")
            .expect("the imported profile is stored")
            .volume_adjustments,
        vec![-120, 0, 30, -30, 0, 0, 0, 0]
    );

    let wrong_band_count = serde_json::json!({
        "type": "string",
        "value": serde_json::to_string(&vec![serde_json::json!({
            "name": "Импорт",
            "volumeAdjustments": [0.0, 0.0],
        })])
        .expect("document JSON"),
    })
    .to_string();
    let rejected = service
        .write_setting(
            imported_view.session_token,
            imported_view.revision,
            "importCustomEqualizerProfiles".to_owned(),
            wrong_band_count,
        )
        .expect("a wrong band count is a typed rejection");
    assert_eq!(
        rejected,
        ModularWriteResult::Rejected {
            reason: ModularRejection::InvalidValue,
        }
    );
    let unchanged = ProfileStore::new(&paths.destination)
        .load()
        .expect("the store is readable")
        .expect("the store exists");
    assert_eq!(
        unchanged
            .equalizer_profile("A3954", "Импорт")
            .expect("the valid profile stays")
            .volume_adjustments,
        vec![-120, 0, 30, -30, 0, 0, 0, 0]
    );

    // The same profile document format used by the desktop window and generated
    // Kotlin bridge imports Cyrillic names without changing the document format.
    let replacement = serde_json::json!({
        "type": "string",
        "value": include_str!("../../../lib/tests/fixtures/profile_exchange.json").trim(),
    })
    .to_string();
    let applied = service
        .write_setting(
            imported_view.session_token,
            imported_view.revision,
            "importCustomEqualizerProfiles".to_owned(),
            replacement,
        )
        .expect("the shared desktop document imports through the Android service");
    assert!(matches!(applied, ModularWriteResult::Applied { .. }));
    let replaced_view = latest_ready_view(&updates, imported_view.revision);
    let replaced = ProfileStore::new(&paths.destination)
        .load()
        .expect("store")
        .expect("saved profiles");
    assert_eq!(
        replaced
            .equalizer_profile("A3954", "В дороге")
            .expect("shared profile")
            .volume_adjustments,
        vec![-120, 0, 134, 0, 0, 0, 0, 0],
    );
    let changed = serde_json::json!({
        "type": "string",
        "value": r#"[{"name":"В дороге","volumeAdjustments":[1.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]}]"#,
    })
    .to_string();
    let applied = service
        .write_setting(
            replaced_view.session_token,
            replaced_view.revision,
            "importCustomEqualizerProfiles".to_owned(),
            changed,
        )
        .expect("same-name imports replace instead of duplicating");
    assert!(matches!(applied, ModularWriteResult::Applied { .. }));
    let duplicate_view = latest_ready_view(&updates, replaced_view.revision);
    let replaced = ProfileStore::new(&paths.destination)
        .load()
        .unwrap()
        .unwrap();
    assert_eq!(3, replaced.equalizer_profiles.len());
    assert_eq!(
        replaced
            .equalizer_profile("A3954", "В дороге")
            .expect("replaced profile")
            .volume_adjustments,
        vec![10, 0, 0, 0, 0, 0, 0, 0],
    );

    // A mixed document cannot update a previously valid entry before an
    // invalid second entry is noticed.
    let invalid_mixed = serde_json::json!({
        "type": "string",
        "value": r#"[{"name":"В дороге","volumeAdjustments":[2.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]},{"name":"Неверный","volumeAdjustments":[1.0]}]"#,
    })
    .to_string();
    let rejected = service
        .write_setting(
            duplicate_view.session_token,
            duplicate_view.revision,
            "importCustomEqualizerProfiles".to_owned(),
            invalid_mixed,
        )
        .expect("mixed document is rejected");
    assert_eq!(
        rejected,
        ModularWriteResult::Rejected {
            reason: ModularRejection::InvalidValue
        }
    );
    assert_eq!(
        replaced,
        ProfileStore::new(&paths.destination)
            .load()
            .unwrap()
            .unwrap()
    );
    subscription.unsubscribe();
    let _ = service.close_session();
}

const SAVE_HOME: &str = r#"{"type":"modifiableSelectCommand","value":{"type":"add","name":"Дом"}}"#;

fn import_home() -> String {
    serde_json::json!({
        "type": "string",
        "value": r#"[{"name":"Офис","volumeAdjustments":[1,0,0,0,0,0,0,0]},
                     {"name":"Дом","volumeAdjustments":[2,0,0,0,0,0,0,0]}]"#
    })
    .to_string()
}

/// The legacy migration and other store users do not have to publish a device revision.
/// A choice made against the old catalog must refresh it without partially committing the edit.
fn assert_stale_profile_edit(
    paths: &Paths,
    setting: &str,
    input: &str,
    current_name: &str,
    after_preview: impl FnOnce(),
) {
    let service = ModularSessionService::new();
    service.set_profile_store(paths.destination.display().to_string());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service.open_demo().unwrap();
    let shown = wait_for_ready(&updates);
    after_preview();
    let before = fs::read(&paths.destination).unwrap();
    let submit = |view: &ModularSessionView| {
        service
            .write_setting(
                view.session_token,
                view.revision,
                setting.into(),
                input.into(),
            )
            .unwrap()
    };
    assert_eq!(
        submit(&shown),
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision
        },
    );
    assert_eq!(fs::read(&paths.destination).unwrap(), before);
    let refreshed = latest_ready_view(&updates, shown.revision);
    assert_eq!(refreshed.revision, shown.revision + 1);
    assert!(ready_snapshot(&refreshed).catalog.iter().any(|entry| {
        matches!(&entry.setting.0, Setting::ModifiableSelect { setting, .. }
            if setting.options.iter().any(|option| option == current_name))
    }));
    // A new decision based on the refreshed record can proceed.
    assert!(matches!(
        submit(&refreshed),
        ModularWriteResult::Applied { .. }
    ));
    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn local_profile_save_rechecks_a_late_migration() {
    let paths = Paths::new();
    legacy_fixture(&paths.source)
        .execute(
            "UPDATE equalizer_profile SET name=' Дом ' WHERE device_model=?1",
            [MODEL],
        )
        .unwrap();
    assert_stale_profile_edit(
        &paths,
        "customEqualizerProfile",
        SAVE_HOME,
        " Дом ",
        || {
            paths.migrate().unwrap();
        },
    );
}

#[test]
fn local_profile_import_rejects_the_whole_batch_after_a_late_migration() {
    let paths = Paths::new();
    legacy_fixture(&paths.source)
        .execute(
            "UPDATE equalizer_profile SET name='Дом' WHERE device_model=?1",
            [MODEL],
        )
        .unwrap();
    assert_stale_profile_edit(
        &paths,
        "importCustomEqualizerProfiles",
        &import_home(),
        "Дом",
        || {
            paths.migrate().unwrap();
        },
    );
}

#[test]
fn local_profile_delete_cannot_remove_a_profile_missing_from_the_displayed_catalog() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    let remove = serde_json::json!({
        "type": "modifiableSelectCommand", "value": {"type": "remove", "name": PRESET}
    });
    assert_stale_profile_edit(
        &paths,
        "customEqualizerProfile",
        &remove.to_string(),
        PRESET,
        || {
            paths.migrate().unwrap();
        },
    );
}

#[test]
fn local_profile_save_import_and_delete_reject_a_changed_curve() {
    let remove = r#"{"type":"modifiableSelectCommand","value":{"type":"remove","name":"Дом"}}"#;
    for (setting, input) in [
        ("customEqualizerProfile", remove),
        ("customEqualizerProfile", SAVE_HOME),
        ("importCustomEqualizerProfiles", import_home().as_str()),
    ] {
        let paths = Paths::new();
        let store = ProfileStore::new(&paths.destination);
        let key = |name: &str| ProfileKey {
            model: "A3954".into(),
            name: name.into(),
        };
        let mut library = ProfileLibrary::default();
        library.snapshot.equalizer_profiles.push(EqualizerProfile {
            key: key("Дом"),
            volume_adjustments: vec![0; 8],
        });
        library.deleted_equalizer_profiles.push(key("Офис"));
        store.replace_library(&library).unwrap();
        assert_stale_profile_edit(&paths, setting, input, "Дом", || {
            library.snapshot.equalizer_profiles[0].volume_adjustments = vec![40; 8];
            store.replace_library(&library).unwrap();
        });
    }
}

#[test]
fn local_profile_import_keeps_unrelated_edits_from_a_late_migration() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    let store = ProfileStore::new(&paths.destination);
    let service = ModularSessionService::new();
    service.set_profile_store(paths.destination.display().to_string());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service.open_demo().unwrap();
    let shown = wait_for_ready(&updates);
    paths.migrate().unwrap();
    let mut expected = store.load_versioned_library().unwrap().unwrap();
    for (name, gain) in [("Офис", 10), ("Дом", 20)] {
        expected
            .library
            .snapshot
            .equalizer_profiles
            .push(EqualizerProfile {
                key: ProfileKey {
                    model: "A3954".into(),
                    name: name.into(),
                },
                volume_adjustments: vec![gain, 0, 0, 0, 0, 0, 0, 0],
            });
    }
    let result = service
        .write_setting(
            shown.session_token,
            shown.revision,
            "importCustomEqualizerProfiles".into(),
            import_home(),
        )
        .unwrap();
    assert!(matches!(result, ModularWriteResult::Applied { .. }));
    assert_eq!(store.load_versioned_library().unwrap().unwrap(), expected);
    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_unique_legacy_key_is_reused_by_android_save_and_import() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: vec![EqualizerProfile {
                key: ProfileKey {
                    model: "A3954".into(),
                    name: " Дом ".into(),
                },
                volume_adjustments: vec![0; 8],
            }],
            quick_presets: Vec::new(),
        })
        .unwrap();
    let service = ModularSessionService::new();
    service.set_profile_store(paths.destination.display().to_string());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service.open_demo().unwrap();
    let mut view = wait_for_ready(&updates);
    for (setting, input) in [
        (
            "importCustomEqualizerProfiles",
            serde_json::json!({
                "type": "string",
                "value": r#"[{"name":"Дом","volumeAdjustments":[1,0,0,0,0,0,0,0]}]"#
            }),
        ),
        (
            "customEqualizerProfile",
            serde_json::json!({
                "type": "modifiableSelectCommand", "value": {"type":"add", "name":"  Дом  "}
            }),
        ),
    ] {
        let outcome = service
            .write_setting(
                view.session_token,
                view.revision,
                setting.into(),
                input.to_string(),
            )
            .unwrap();
        assert!(matches!(outcome, ModularWriteResult::Applied { .. }));
        view = latest_ready_view(&updates, view.revision);
        let profiles = store.load().unwrap().unwrap().equalizer_profiles;
        assert_eq!(profiles.len(), 1, "{setting}");
        assert_eq!(profiles[0].key.name, " Дом ");
        if setting == "importCustomEqualizerProfiles" {
            assert_eq!(profiles[0].volume_adjustments[0], 10);
        }
    }
    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn profile_import_and_delete_respect_normalized_and_legacy_keys() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    let initial = ProfileSnapshot {
        equalizer_profiles: ["Дом", " Дом ", "  "]
            .into_iter()
            .map(|name| EqualizerProfile {
                key: ProfileKey {
                    model: "A3954".into(),
                    name: name.into(),
                },
                volume_adjustments: vec![0; 8],
            })
            .collect(),
        quick_presets: Vec::new(),
    };
    store.replace(&initial).unwrap();
    let service = ModularSessionService::new();
    service.set_profile_store(paths.destination.display().to_string());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service.open_demo().unwrap();
    let ready = wait_for_ready(&updates);
    let import = |names: &[&str]| {
        let profiles: Vec<_> = names
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name, "volumeAdjustments": [1.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]
                })
            })
            .collect();
        service.write_setting(
            ready.session_token,
            ready.revision,
            "importCustomEqualizerProfiles".into(),
            serde_json::json!({"type": "string", "value": serde_json::to_string(&profiles).unwrap()}).to_string(),
        ).unwrap()
    };
    for bad in [
        &["Дом", " Дом "][..],
        &["Дом", "  "],
        &["Дом", "Дом"],
        &["Новый", "  Дом  "],
        &[],
    ] {
        assert_eq!(
            import(bad),
            ModularWriteResult::Rejected {
                reason: ModularRejection::InvalidValue
            },
            "{bad:?}"
        );
        assert_eq!(store.load().unwrap().unwrap(), initial);
    }
    let refused = service
        .write_setting(
            ready.session_token,
            ready.revision,
            "customEqualizerProfile".into(),
            r#"{"type":"modifiableSelectCommand","value":{"type":"add","name":"  Дом  "}}"#.into(),
        )
        .unwrap();
    assert_eq!(
        refused,
        ModularWriteResult::Rejected {
            reason: ModularRejection::InvalidValue
        }
    );
    assert_eq!(store.load().unwrap().unwrap(), initial);
    assert!(matches!(
        import(&[" Дом ", " Другой "]),
        ModularWriteResult::Applied { .. }
    ));
    let view = latest_ready_view(&updates, ready.revision);
    let saved = store.load().unwrap().unwrap();
    assert_eq!(saved.equalizer_profiles.len(), 4);
    for (name, gain) in [("Дом", 0), (" Дом ", 10), ("Другой", 10)] {
        assert_eq!(
            saved
                .equalizer_profile("A3954", name)
                .unwrap()
                .volume_adjustments[0],
            gain
        );
    }
    let removed = service
        .write_setting(
            view.session_token,
            view.revision,
            "customEqualizerProfile".into(),
            r#"{"type":"modifiableSelectCommand","value":{"type":"remove","name":"  "}}"#.into(),
        )
        .unwrap();
    assert!(matches!(removed, ModularWriteResult::Applied { .. }));
    let kept = store.load().unwrap().unwrap();
    assert!(kept.equalizer_profile("A3954", "  ").is_none());
    assert!(kept.equalizer_profile("A3954", " Дом ").is_some());
    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_live_equalizer_uses_the_displayed_revision_after_a_local_profile_publication() {
    let paths = Paths::new();
    let store = paths.destination.display().to_string();
    let service = ModularSessionService::new();
    service.set_profile_store(store);
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);

    let add_profile = r#"{"type":"modifiableSelectCommand","value":{"type":"add","name":"Дом"}}"#;
    let saved = service
        .write_setting(
            ready.session_token,
            ready.revision,
            "customEqualizerProfile".to_owned(),
            add_profile.to_owned(),
        )
        .expect("saving a local profile is a typed result");
    assert!(matches!(saved, ModularWriteResult::Applied { .. }));
    let saved_view = latest_ready_view(&updates, ready.revision);
    assert_eq!(saved_view.revision, ready.revision + 1);

    let curve = r#"{"type":"i16Vec","value":[0,0,0,0,0,0,0,0]}"#;
    assert_eq!(
        service
            .set_equalizer_live(ready.session_token, ready.revision, curve.to_owned())
            .expect("a stale live equalizer publication is a typed outcome"),
        super::types::ModularLiveEqualizerOutcome::Rejected {
            reason: ModularRejection::StaleRevision,
        },
        "the revision before the local profile publication is stale for live equalizer too"
    );
    assert_eq!(
        service
            .set_equalizer_live(
                saved_view.session_token,
                saved_view.revision,
                curve.to_owned()
            )
            .expect("the current displayed live equalizer publication is admitted"),
        super::types::ModularLiveEqualizerOutcome::Queued,
        "the displayed revision of the local publication is admitted"
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn stored_quick_presets_are_saved_edited_applied_and_deleted_with_typed_lifecycle() {
    let paths = Paths::new();
    let store = paths.destination.display().to_string();
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);

    let saved = service
        .save_stored_quick_preset(
            store.clone(),
            ready.session_token,
            ready.revision,
            "Новый".to_owned(),
        )
        .expect("saving a stored quick preset is a typed result");
    assert!(
        matches!(saved, ModularWriteResult::Applied { .. }),
        "saving should be applied: {saved:?}"
    );
    let json = stored_quick_presets_json(store.clone(), MODEL.to_owned())
        .expect("the stored presets are readable");
    let presets: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    let fields = presets[0]["fields"].as_array().expect("fields array");
    assert!(
        fields
            .iter()
            .any(|field| field["settingId"] == "ambientSoundMode")
    );
    assert!(
        fields
            .iter()
            .any(|field| field["settingId"] == "volumeAdjustments")
    );
    assert!(
        fields.iter().all(|field| field["isEnabled"] == false),
        "a newly saved preset starts with every field disabled"
    );
    assert!(
        !fields.iter().any(|field| {
            matches!(
                field["settingId"].as_str(),
                Some(
                    "importCustomEqualizerProfiles"
                        | "exportCustomEqualizerProfiles"
                        | "resetButtonsToDefault"
                )
            )
        }),
        "actions and local import/export rows are not preset values"
    );

    let stale = service
        .toggle_stored_quick_preset_field(
            store.clone(),
            ready.session_token,
            ready.revision - 1,
            displayed_preset(&store, MODEL, "Новый", &ready),
            "ambientSoundMode".to_owned(),
            true,
        )
        .expect("a stale toggle is a typed result");
    assert_eq!(
        stale,
        ModularWriteResult::Rejected {
            reason: ModularRejection::StaleRevision,
        }
    );
    let toggled = service
        .toggle_stored_quick_preset_field(
            store.clone(),
            ready.session_token,
            ready.revision,
            displayed_preset(&store, MODEL, "Новый", &ready),
            "ambientSoundMode".to_owned(),
            true,
        )
        .expect("toggling a field is a typed result");
    assert!(matches!(toggled, ModularWriteResult::Applied { .. }));
    let _ = service
        .toggle_stored_quick_preset_field(
            store.clone(),
            ready.session_token,
            ready.revision,
            displayed_preset(&store, MODEL, "Новый", &ready),
            "volumeAdjustments".to_owned(),
            true,
        )
        .expect("enabling the curve is a typed result");
    let _ = service
        .toggle_stored_quick_preset_field(
            store.clone(),
            ready.session_token,
            ready.revision,
            displayed_preset(&store, MODEL, "Новый", &ready),
            "presetEqualizerProfile".to_owned(),
            true,
        )
        .expect("enabling a factory profile is a typed result");
    let json = stored_quick_presets_json(store.clone(), MODEL.to_owned()).expect("readable");
    let presets: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    let fields = presets[0]["fields"].as_array().expect("fields array");
    let enabled = |id: &str| {
        fields
            .iter()
            .find(|field| field["settingId"] == id)
            .and_then(|field| field["isEnabled"].as_bool())
    };
    assert_eq!(enabled("ambientSoundMode"), Some(true));
    assert_eq!(
        enabled("volumeAdjustments"),
        Some(false),
        "enabling the factory profile disables the custom curve, as the shared toggle rule does"
    );
    assert_eq!(enabled("presetEqualizerProfile"), Some(true));
    let _ = service
        .toggle_stored_quick_preset_field(
            store.clone(),
            ready.session_token,
            ready.revision,
            displayed_preset(&store, MODEL, "Новый", &ready),
            "volumeAdjustments".to_owned(),
            true,
        )
        .expect("re-enabling the curve disables the other equalizer field");
    let _ = service
        .toggle_stored_quick_preset_field(
            store.clone(),
            ready.session_token,
            ready.revision,
            displayed_preset(&store, MODEL, "Новый", &ready),
            "presetEqualizerProfile".to_owned(),
            false,
        )
        .expect("disabling the factory profile leaves the curve alone");

    // The confirmed mode is NoiseCanceling; change it to Normal, then apply the
    // stored preset and observe the fresh read-back.
    let normal = service
        .write_setting(
            ready.session_token,
            ready.revision,
            "ambientSoundMode".to_owned(),
            r#"{"type":"string","value":"Normal"}"#.to_owned(),
        )
        .expect("the mode change runs through the session");
    assert!(
        matches!(normal, ModularWriteResult::Applied { .. }),
        "changing to Normal should confirm: {normal:?}"
    );
    let after_normal = settled_view(&service, ready.revision);
    let applied = service
        .apply_stored_quick_preset(
            after_normal.session_token,
            after_normal.revision,
            store.clone(),
            MODEL.to_owned(),
            "Новый".to_owned(),
            stored_revision(&store.clone(), MODEL, "Новый"),
        )
        .expect("the stored preset applies");
    let ModularWriteResult::Applied { snapshot } = applied.result else {
        panic!(
            "the stored preset should be confirmed: {:?}",
            applied.result
        );
    };
    assert_eq!(
        snapshot.mode,
        Some(super::types::ModularSoundMode::NoiseCanceling)
    );
    let after_apply = settled_view(&service, after_normal.revision);

    let saved_again = service
        .save_stored_quick_preset(
            store.clone(),
            after_apply.session_token,
            after_apply.revision,
            "Новый".to_owned(),
        )
        .expect("saving over the stored preset is a typed result");
    assert!(
        matches!(saved_again, ModularWriteResult::Applied { .. }),
        "saving over an existing preset should be applied: {saved_again:?}"
    );
    let json = stored_quick_presets_json(store.clone(), MODEL.to_owned()).expect("readable");
    let presets: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    let fields = presets[0]["fields"].as_array().expect("fields array");
    let enabled = |id: &str| {
        fields
            .iter()
            .find(|field| field["settingId"] == id)
            .and_then(|field| field["isEnabled"].as_bool())
    };
    assert_eq!(
        enabled("ambientSoundMode"),
        Some(true),
        "saving over a preset keeps its enabled flags"
    );
    assert_eq!(enabled("volumeAdjustments"), Some(true));
    assert_eq!(
        fields
            .iter()
            .find(|field| field["settingId"] == "ambientSoundMode")
            .map(|field| field["value"].clone()),
        Some(serde_json::json!({"type": "string", "value": "NoiseCanceling"}))
    );

    let deleted = service
        .delete_stored_quick_preset(
            store.clone(),
            after_apply.session_token,
            after_apply.revision,
            displayed_preset(&store, MODEL, "Новый", &after_apply),
        )
        .expect("deleting a stored preset is a typed result");
    assert!(matches!(deleted, ModularWriteResult::Applied { .. }));
    assert_eq!(
        stored_quick_presets_json(store.clone(), MODEL.to_owned()).expect("readable"),
        "[]"
    );
    let library = ProfileStore::new(&paths.destination)
        .load_library()
        .expect("readable")
        .expect("exists");
    assert!(
        library
            .deleted_quick_presets
            .iter()
            .any(|key| { key.model == "A3954" && key.name == "Новый" })
    );
    let missing = service
        .toggle_stored_quick_preset_field(
            store.clone(),
            after_apply.session_token,
            after_apply.revision,
            displayed_preset(&store, MODEL, "Новый", &after_apply),
            "ambientSoundMode".to_owned(),
            true,
        )
        .expect_err("toggling a deleted preset is a typed error");
    assert!(matches!(missing, ModularServiceError::StoredPresetNotFound));
    let mismatch = service
        .delete_stored_quick_preset(
            store.clone(),
            after_apply.session_token,
            after_apply.revision,
            displayed_preset(&store, "SoundcoreA3062", "Новый", &after_apply),
        )
        .expect_err("another model cannot delete the preset");
    assert!(matches!(
        mismatch,
        ModularServiceError::StoredPresetModelMismatch
    ));

    subscription.unsubscribe();
    let _ = service.close_session();
}

struct CutAfterWrite<P> {
    inner: P,
    command: [u8; 2],
    cut: Arc<AtomicBool>,
    error: TransportError,
}

#[async_trait]
impl<P: TransportProvider> TransportProvider for CutAfterWrite<P> {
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

#[test]
fn a_partial_preset_reports_confirmed_fields_and_its_stop_reason() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![super::profiles::test_quick_preset(
                "A3954",
                "Стоп",
                vec![
                    super::profiles::test_preset_field(
                        "ambientSoundMode",
                        PresetValue::String("Normal".to_owned()),
                        true,
                    ),
                    super::profiles::test_preset_field(
                        "volumeAdjustments",
                        PresetValue::I16Vec(PRESET_GAINS.to_vec()),
                        true,
                    ),
                ],
            )],
        })
        .expect("the stored preset fixture is written");
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_with(
            CutAfterWrite {
                inner: VirtualSoundcoreDevice,
                command: [0x03, 0x87],
                cut: Arc::new(AtomicBool::new(false)),
                error: TransportError::Disconnected,
            },
            virtual_a3954_target(),
        )
        .expect("the virtual session opens");
    let _ready = wait_for_ready(&updates);
    let applied = service
        .apply_stored_quick_preset(
            _ready.session_token,
            _ready.revision,
            paths.destination.display().to_string(),
            MODEL.to_owned(),
            "Стоп".to_owned(),
            stored_revision(&paths.destination.display().to_string(), MODEL, "Стоп"),
        )
        .expect("the interrupted preset returns its typed result");
    assert_eq!(
        applied.preset_revision, 0,
        "an interrupted application reports no applied record version"
    );
    let ModularWriteResult::Failed {
        failure: ModularCommandFailure::PresetStopped { confirmed, reason },
    } = applied.result
    else {
        panic!(
            "the partial preset must keep its confirmed fields and stop reason: {:?}",
            applied.result
        );
    };
    assert_eq!(
        confirmed.mode,
        Some(super::types::ModularSoundMode::Normal),
        "the fields confirmed before the interruption are reported"
    );
    assert!(
        matches!(
            reason,
            super::types::ModularPresetStopReason::ConfirmationInterrupted { .. }
        ),
        "the stop reason is the interrupted confirmation: {reason:?}"
    );
    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn a_preset_read_back_mismatch_keeps_the_confirmed_snapshot_and_stop_reason() {
    let active = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&active);
    let rewrite: Arc<RewriteFn> = Arc::new(move |bytes| {
        if flag.load(Ordering::SeqCst) {
            // The read-back reports NoiseCanceling while Normal was requested.
            rewrite_a3954_state_frame(bytes, 125, 0);
        }
    });
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_with(
            RewriteProvider {
                inner: VirtualSoundcoreDevice,
                rewrite,
            },
            virtual_a3954_target(),
        )
        .expect("the virtual session opens");
    let _ready = wait_for_ready(&updates);
    active.store(true, Ordering::SeqCst);
    let result = service
        .apply_quick_preset(super::types::ModularQuickPreset {
            sound_mode: Some(super::types::ModularSoundModeSetting {
                mode: super::types::ModularSoundMode::Normal,
                position: 6,
            }),
            // A multi-field quick preset: single equalizer catalog writes no
            // longer use the stopped-preset failure.
            equalizer: Some(super::types::ModularEqualizerWrite {
                preset_id: 0xfefe,
                gains_tenths: vec![0; 10],
            }),
        })
        .expect("the mismatching preset returns its typed result");
    let ModularWriteResult::Failed {
        failure: ModularCommandFailure::PresetStopped { confirmed, reason },
    } = result
    else {
        panic!("the mismatching preset must be typed with its confirmed state: {result:?}");
    };
    assert!(
        matches!(
            reason,
            super::types::ModularPresetStopReason::ReadBackMismatch
        ),
        "a mismatched read-back is its own stop reason: {reason:?}"
    );
    assert!(confirmed.mode.is_some());
    assert!(
        confirmed
            .catalog
            .iter()
            .any(|entry| { entry.setting_id.0.to_string() == "customEqualizerProfile" })
            || !confirmed.catalog.is_empty()
    );
    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn an_unreadable_profile_store_publishes_a_typed_failure_instead_of_an_empty_library() {
    let paths = Paths::new();
    std::fs::write(&paths.destination, b"{").expect("the damaged store is written");
    let service = ModularSessionService::new();
    service.set_profile_store(paths.destination.display().to_string());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let snapshot = ready_snapshot(&ready);
    assert_eq!(
        snapshot.profile_store_failure,
        Some(super::types::ModularProfileStoreFailure::Unreadable),
        "a damaged store is a typed read-out failure, not an empty library"
    );
    assert!(
        snapshot
            .catalog
            .iter()
            .all(
                |entry| entry.setting_id.0.to_string() != "customEqualizerProfile"
                    && entry.setting_id.0.to_string() != "exportCustomEqualizerProfiles"
            ),
        "the failed read-out does not publish rows as if the library were readable"
    );
    let import = r#"[{"name":"Профиль","volumeAdjustments":[0.0,0.0,0.0,0.0,0.0,0.0,0.0,0.0]}]"#;
    let result = service
        .write_setting(
            ready.session_token,
            ready.revision,
            "importCustomEqualizerProfiles".to_owned(),
            serde_json::json!({"type": "string", "value": import}).to_string(),
        )
        .expect_err("writing through an unreadable store is refused");
    assert!(matches!(
        result,
        ModularServiceError::ProfileStoreUnavailable
    ));
    assert_eq!(
        std::fs::read(&paths.destination).expect("the damaged store is readable"),
        b"{",
        "the damaged store is never overwritten"
    );
    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn deleting_raw_1_x_key_records_blocks_the_normalized_merge() {
    let paths = Paths::new();
    drop(legacy_fixture(&paths.source));
    let raw_key = ProfileKey {
        model: MODEL.to_owned(),
        name: PRESET.to_owned(),
    };
    let store = ProfileStore::new(&paths.destination);
    store
        .replace_library(&ProfileLibrary {
            snapshot: ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: raw_key.clone(),
                    volume_adjustments: vec![9, 9, 9, 9],
                }],
                quick_presets: vec![super::profiles::test_quick_preset(
                    MODEL,
                    PRESET,
                    vec![super::profiles::test_preset_field(
                        "ambientSoundMode",
                        PresetValue::String("Normal".to_owned()),
                        true,
                    )],
                )],
            },
            deleted_equalizer_profiles: Vec::new(),
            deleted_quick_presets: Vec::new(),
        })
        .expect("the raw-key store is written");

    let service = ModularSessionService::new();
    service.set_profile_store(paths.destination.display().to_string());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let deleted_preset = service
        .delete_stored_quick_preset(
            paths.destination.display().to_string(),
            ready.session_token,
            ready.revision,
            displayed_preset(
                &paths.destination.display().to_string(),
                "A3954",
                PRESET,
                &ready,
            ),
        )
        .expect("the raw-key preset is deleted through its model alias");
    assert!(matches!(deleted_preset, ModularWriteResult::Applied { .. }));
    let delete_profile =
        r#"{"type":"modifiableSelectCommand","value":{"type":"remove","name":"В дороге"}}"#;
    let deleted_profile = service
        .write_setting(
            ready.session_token,
            ready.revision,
            "customEqualizerProfile".to_owned(),
            delete_profile.to_owned(),
        )
        .expect("the raw-key profile is deleted through its model alias");
    assert!(
        matches!(deleted_profile, ModularWriteResult::Applied { .. }),
        "profile deletion should be applied: {deleted_profile:?}"
    );
    let library = store.load_library().expect("readable").expect("exists");
    assert_eq!(library.deleted_equalizer_profiles, vec![raw_key.clone()]);
    assert_eq!(library.deleted_quick_presets, vec![raw_key]);

    assert_eq!(
        paths.migrate().expect("the merge runs"),
        ModularLegacyMergeOutcome { imported: 2 },
        "only the A3062 records are new; deleted raw-key A3954 records are not resurrected"
    );
    let merged = store.load_library().expect("readable").expect("exists");
    assert!(
        merged
            .snapshot
            .equalizer_profiles
            .iter()
            .all(|profile| super::profiles::stored_model_code(&profile.key.model) != "A3954"),
        "the deleted raw-key profile is not resurrected under either spelling"
    );
    assert!(
        merged
            .snapshot
            .quick_presets
            .iter()
            .all(|preset| super::profiles::stored_model_code(&preset.key.model) != "A3954"),
        "the deleted raw-key preset is not resurrected under either spelling"
    );
    assert_eq!(
        merged
            .snapshot
            .equalizer_profiles
            .iter()
            .filter(|profile| super::profiles::stored_model_code(&profile.key.model) == "A3062")
            .count(),
        1
    );
    subscription.unsubscribe();
    let _ = service.close_session();
}

#[test]
fn local_edit_rechecks_the_connection_inside_the_store_update() {
    use super::{
        profiles::{ProfileWriteError, delete_quick_preset, toggle_quick_preset_field},
        types::ModularStoredPresetTarget,
    };

    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let path = paths.destination.display().to_string();
    let target = ModularStoredPresetTarget {
        model: MODEL.to_owned(),
        name: PRESET.to_owned(),
        generation: 1,
        preset_revision: stored_revision(&path, MODEL, PRESET),
    };
    let before = fs::read(&paths.destination).unwrap();
    for result in [
        delete_quick_preset(&path, &target, || false),
        toggle_quick_preset_field(&path, &target, "ambientSoundMode", false, || false),
    ] {
        assert!(matches!(result, Err(ProfileWriteError::StaleSession)));
        assert_eq!(fs::read(&paths.destination).unwrap(), before);
    }
}

#[test]
fn stale_local_delete_cannot_remove_a_recreated_preset() {
    check_stale_local_preset_action(true);
}

#[test]
fn stale_local_toggle_cannot_change_a_recreated_preset() {
    check_stale_local_preset_action(false);
}

fn check_stale_local_preset_action(delete: bool) {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let path = paths.destination.display().to_string();
    with_recording_session(
        virtual_a3954_target(),
        SentFrames::default(),
        |service, frames, updates| {
            let view = wait_for_ready(updates);
            let held_target = displayed_preset(&path, MODEL, PRESET, &view);
            let held = held_target.preset_revision;
            store.replace(&ProfileSnapshot::default()).unwrap();
            store_with_one_record(&store);
            assert_ne!(held, stored_revision(&path, MODEL, PRESET));
            let before = std::fs::read(&paths.destination).unwrap();
            let sent = frames.count();
            let result = if delete {
                service.delete_stored_quick_preset(
                    path.clone(),
                    view.session_token,
                    view.revision,
                    held_target.clone(),
                )
            } else {
                service.toggle_stored_quick_preset_field(
                    path.clone(),
                    view.session_token,
                    view.revision,
                    held_target.clone(),
                    "ambientSoundMode".to_owned(),
                    false,
                )
            }
            .unwrap();
            assert!(
                matches!(
                    result,
                    ModularWriteResult::Rejected {
                        reason: ModularRejection::StaleStoredPreset
                    }
                ),
                "stale action reached the replacement"
            );
            assert_eq!(before, std::fs::read(&paths.destination).unwrap());
            assert_eq!(sent, frames.count());
        },
    );
}

/// A request formed from an older version of the record must not apply the
/// version the store holds now.
///
/// The surface action carries the session token and the confirmed device
/// revision, and editing a stored preset changes neither: the record is local
/// storage. The held action is therefore refused before any frame leaves, the
/// confirmed device state stays as it was, and the session queue keeps working
/// for a request formed from the current version of the record.
#[test]
fn a_request_formed_before_a_local_edit_is_refused_before_any_frame() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![quick_preset("A3954", PRESET)],
        })
        .expect("the store is published");
    let store_path = paths.destination.display().to_string();
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    let frames = SentFrames::default();
    service
        .open_with(
            RecordingProvider {
                inner: VirtualSoundcoreDevice,
                frames: frames.clone(),
            },
            virtual_a3954_target(),
        )
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let token = ready.session_token;
    let revision = ready.revision;
    let before = ready_snapshot(&ready);

    // The action is formed from the version of the record the store holds now.
    let held_revision = stored_revision(&store_path, MODEL, PRESET);

    // The record is edited while the action formed from the older version is
    // still held; a local edit publishes no device revision.
    let edited = service
        .toggle_stored_quick_preset_field(
            store_path.clone(),
            token,
            revision,
            displayed_preset(&store_path, MODEL, PRESET, &ready),
            "ambientSoundMode".to_owned(),
            false,
        )
        .expect("editing the stored preset is a typed result");
    assert!(matches!(edited, ModularWriteResult::Applied { .. }));
    assert_eq!(
        service.current_view().revision,
        revision,
        "a local edit of a stored preset publishes no device revision"
    );
    assert_ne!(
        held_revision,
        stored_revision(&store_path, MODEL, PRESET),
        "editing the record publishes a new version of it"
    );

    let sent_before = frames.count();
    let stale = service
        .apply_stored_quick_preset(
            token,
            revision,
            store_path.clone(),
            MODEL.to_owned(),
            PRESET.to_owned(),
            held_revision,
        )
        .expect("a request for an older record version is a typed result");
    assert!(
        matches!(
            stale.result,
            ModularWriteResult::Rejected {
                reason: ModularRejection::StaleStoredPreset,
            }
        ),
        "an older version of the record must be refused: {:?}",
        stale.result
    );
    assert_eq!(stale.omitted_fields, 0, "a refused request omits nothing");
    assert_eq!(
        stale.preset_revision, 0,
        "a refused request reports no applied record version"
    );
    assert_eq!(
        frames.count(),
        sent_before,
        "a refused request sends no frame"
    );
    assert_eq!(
        service.current_view().revision,
        revision,
        "a refused request publishes no revision"
    );
    let after = ready_snapshot(&service.current_view());
    assert_eq!(after.mode, before.mode, "the confirmed mode is unchanged");
    assert_eq!(
        after.equalizer, before.equalizer,
        "the confirmed curve is unchanged"
    );

    // The session queue keeps working for a request formed from the current
    // version of the record.
    let current_revision = stored_revision(&store_path, MODEL, PRESET);
    let fresh = service
        .apply_stored_quick_preset(
            token,
            revision,
            store_path,
            MODEL.to_owned(),
            PRESET.to_owned(),
            current_revision,
        )
        .expect("a request for the current record version is a typed result");
    assert!(
        matches!(fresh.result, ModularWriteResult::Applied { .. }),
        "the current version of the record still applies: {:?}",
        fresh.result
    );
    assert_eq!(
        fresh.preset_revision, current_revision,
        "an accepted request reports the version it applied"
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

// ---------------------------------------------------------------------------
// A surface action is bound to the version of the stored record it was formed
// from.
//
// Every refusal below is checked against the frames the session actually sent,
// so a refusal that still wrote to the device cannot pass.
// ---------------------------------------------------------------------------

/// Runs [body] against a virtual A3954 session that records every frame it sends.
fn with_recording_session<T>(
    target: ConnectTarget,
    frames: SentFrames,
    body: impl FnOnce(&ModularSessionService, &SentFrames, &mpsc::Receiver<ModularSessionView>) -> T,
) -> T {
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_with(
            RecordingProvider {
                inner: VirtualSoundcoreDevice,
                frames: frames.clone(),
            },
            target,
        )
        .expect("the virtual A3954 session opens");
    let result = body(&service, &frames, &updates);
    subscription.unsubscribe();
    let _ = service.close_session();
    result
}

/// The stored fields of one record the tests edit.
fn edited_fields(gains: [i16; 10]) -> Vec<openscl4_profiles::QuickPresetField> {
    vec![
        super::profiles::test_preset_field(
            "ambientSoundMode",
            PresetValue::String("Normal".to_owned()),
            true,
        ),
        super::profiles::test_preset_field(
            "volumeAdjustments",
            PresetValue::I16Vec(gains.to_vec()),
            true,
        ),
    ]
}

/// Replaces the committed fields of one stored record, the way an edit any
/// client publishes changes the record the store holds.
fn edit_record(
    store: &ProfileStore,
    model: &str,
    name: &str,
    fields: Vec<openscl4_profiles::QuickPresetField>,
) {
    let mut library = store.load_library().expect("readable").expect("exists");
    let preset = library
        .snapshot
        .quick_presets
        .iter_mut()
        .find(|preset| preset.key.name == name && preset.key.model == model)
        .expect("the record exists");
    preset.fields = fields;
    store
        .replace_library(&library)
        .expect("the edit is published");
}

/// Adds one stored record to the committed store.
fn add_record(store: &ProfileStore, preset: openscl4_profiles::QuickPreset) {
    let mut library = store.load_library().expect("readable").expect("exists");
    library.snapshot.quick_presets.push(preset);
    store
        .replace_library(&library)
        .expect("the record is published");
}

/// Publishes a store that holds one record of the virtual A3954.
fn store_with_one_record(store: &ProfileStore) {
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![quick_preset("A3954", PRESET)],
        })
        .expect("the store is published");
}

/// R01: the current version of the record applies and the result reports it.
#[test]
fn an_unchanged_record_applies_and_reports_the_version_it_validated() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, frames, updates| {
            let ready = wait_for_ready(updates);
            let version = stored_revision(&store_path, MODEL, PRESET);
            let sent_before = frames.count();
            let applied = service
                .apply_stored_quick_preset(
                    ready.session_token,
                    ready.revision,
                    store_path.clone(),
                    MODEL.to_owned(),
                    PRESET.to_owned(),
                    version,
                )
                .expect("an unchanged record applies");
            assert!(
                matches!(applied.result, ModularWriteResult::Applied { .. }),
                "the current version of the record applies: {:?}",
                applied.result
            );
            assert_eq!(
                applied.preset_revision, version,
                "the result reports the version it applied"
            );
            assert_eq!(applied.omitted_fields, 0);
            assert!(
                frames.count() > sent_before,
                "an applied preset sends its write frames"
            );
        },
    );
}

/// R02: the record gains a field before the held action executes.
#[test]
fn a_record_that_gained_a_field_is_refused_before_any_frame() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, frames, updates| {
            let ready = wait_for_ready(updates);
            let before = ready_snapshot(&ready);
            let held = stored_revision(&store_path, MODEL, PRESET);

            let mut fields = edited_fields(PRESET_GAINS);
            fields.push(super::profiles::test_preset_field(
                "wearingDetection",
                PresetValue::Bool(true),
                false,
            ));
            edit_record(&store, "A3954", PRESET, fields);
            assert_ne!(
                held,
                stored_revision(&store_path, MODEL, PRESET),
                "the edit publishes a new version of the record"
            );

            let sent_before = frames.count();
            let stale = service
                .apply_stored_quick_preset(
                    ready.session_token,
                    ready.revision,
                    store_path.clone(),
                    MODEL.to_owned(),
                    PRESET.to_owned(),
                    held,
                )
                .expect("a request for an older record version is a typed result");
            assert!(
                matches!(
                    stale.result,
                    ModularWriteResult::Rejected {
                        reason: ModularRejection::StaleStoredPreset,
                    }
                ),
                "the held action is refused: {:?}",
                stale.result
            );
            assert_eq!(stale.omitted_fields, 0);
            assert_eq!(stale.preset_revision, 0);
            assert_eq!(
                frames.count(),
                sent_before,
                "a refused request sends no frame"
            );
            assert_eq!(
                ready_snapshot(&service.current_view()),
                before,
                "the confirmed state is unchanged"
            );
        },
    );
}

/// R03: the value of an enabled field changes before the held action executes.
#[test]
fn a_record_whose_value_changed_is_refused_before_any_frame() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, frames, updates| {
            let ready = wait_for_ready(updates);
            let before = ready_snapshot(&ready);
            let held = stored_revision(&store_path, MODEL, PRESET);

            edit_record(
                &store,
                "A3954",
                PRESET,
                edited_fields([60, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            );
            assert_ne!(
                held,
                stored_revision(&store_path, MODEL, PRESET),
                "the edit publishes a new version of the record"
            );

            let sent_before = frames.count();
            let stale = service
                .apply_stored_quick_preset(
                    ready.session_token,
                    ready.revision,
                    store_path.clone(),
                    MODEL.to_owned(),
                    PRESET.to_owned(),
                    held,
                )
                .expect("a request for an older record version is a typed result");
            assert!(
                matches!(
                    stale.result,
                    ModularWriteResult::Rejected {
                        reason: ModularRejection::StaleStoredPreset,
                    }
                ),
                "the held action is refused: {:?}",
                stale.result
            );
            assert_eq!(
                frames.count(),
                sent_before,
                "a refused request sends no frame"
            );
            assert_eq!(
                ready_snapshot(&service.current_view()),
                before,
                "the confirmed state is unchanged"
            );
        },
    );
}

/// R04: the record is deleted before the held action executes.
#[test]
fn a_deleted_record_is_refused_without_any_fallback() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, frames, updates| {
            let ready = wait_for_ready(updates);
            let before = ready_snapshot(&ready);
            let held = stored_revision(&store_path, MODEL, PRESET);

            let deleted = service
                .delete_stored_quick_preset(
                    store_path.clone(),
                    ready.session_token,
                    ready.revision,
                    displayed_preset(&store_path, MODEL, PRESET, &ready),
                )
                .expect("the delete is a typed result");
            assert!(matches!(deleted, ModularWriteResult::Applied { .. }));

            let sent_before = frames.count();
            let refused = service.apply_stored_quick_preset(
                ready.session_token,
                ready.revision,
                store_path.clone(),
                MODEL.to_owned(),
                PRESET.to_owned(),
                held,
            );
            assert!(
                matches!(refused, Err(ModularServiceError::StoredPresetNotFound)),
                "a deleted record has no version to apply and no fallback"
            );
            assert_eq!(
                frames.count(),
                sent_before,
                "a refused request sends no frame"
            );
            assert_eq!(
                ready_snapshot(&service.current_view()),
                before,
                "the confirmed state is unchanged"
            );
        },
    );
}

/// R05: the record is deleted and created again with other content.
#[test]
fn a_record_created_again_with_other_content_is_refused_for_the_held_action() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, frames, updates| {
            let ready = wait_for_ready(updates);
            let held = stored_revision(&store_path, MODEL, PRESET);

            let deleted = service
                .delete_stored_quick_preset(
                    store_path.clone(),
                    ready.session_token,
                    ready.revision,
                    displayed_preset(&store_path, MODEL, PRESET, &ready),
                )
                .expect("the delete is a typed result");
            assert!(matches!(deleted, ModularWriteResult::Applied { .. }));
            let saved = service
                .save_stored_quick_preset(
                    store_path.clone(),
                    ready.session_token,
                    ready.revision,
                    PRESET.to_owned(),
                )
                .expect("the save is a typed result");
            assert!(matches!(saved, ModularWriteResult::Applied { .. }));
            assert_ne!(
                held,
                stored_revision(&store_path, MODEL, PRESET),
                "a record created again never reuses an earlier version"
            );

            let sent_before = frames.count();
            let stale = service
                .apply_stored_quick_preset(
                    ready.session_token,
                    ready.revision,
                    store_path.clone(),
                    MODEL.to_owned(),
                    PRESET.to_owned(),
                    held,
                )
                .expect("a request for an older record version is a typed result");
            assert!(
                matches!(
                    stale.result,
                    ModularWriteResult::Rejected {
                        reason: ModularRejection::StaleStoredPreset,
                    }
                ),
                "the held action is refused: {:?}",
                stale.result
            );
            assert_eq!(
                frames.count(),
                sent_before,
                "a refused request sends no frame"
            );
        },
    );
}

/// R06: the record is deleted and created again with identical content.
#[test]
fn a_record_created_again_with_identical_content_is_refused_for_the_held_action() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();
    let original = quick_preset("A3954", PRESET);

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, frames, updates| {
            let ready = wait_for_ready(updates);
            let held = stored_revision(&store_path, MODEL, PRESET);

            let deleted = service
                .delete_stored_quick_preset(
                    store_path.clone(),
                    ready.session_token,
                    ready.revision,
                    displayed_preset(&store_path, MODEL, PRESET, &ready),
                )
                .expect("the delete is a typed result");
            assert!(matches!(deleted, ModularWriteResult::Applied { .. }));
            add_record(&store, original.clone());
            let library = store.load_library().expect("readable").expect("exists");
            assert!(
                library.snapshot.quick_presets.contains(&original),
                "the record created again carries the earlier content"
            );
            assert_ne!(
                held,
                stored_revision(&store_path, MODEL, PRESET),
                "identical content never restores an earlier version"
            );

            let sent_before = frames.count();
            let stale = service
                .apply_stored_quick_preset(
                    ready.session_token,
                    ready.revision,
                    store_path.clone(),
                    MODEL.to_owned(),
                    PRESET.to_owned(),
                    held,
                )
                .expect("a request for an older record version is a typed result");
            assert!(
                matches!(
                    stale.result,
                    ModularWriteResult::Rejected {
                        reason: ModularRejection::StaleStoredPreset,
                    }
                ),
                "the held action is refused: {:?}",
                stale.result
            );
            assert_eq!(
                frames.count(),
                sent_before,
                "a refused request sends no frame"
            );
        },
    );
}

/// R07: the record changes and returns to its earlier content.
#[test]
fn a_record_that_returned_to_its_earlier_content_is_refused_for_the_first_version() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, frames, updates| {
            let ready = wait_for_ready(updates);
            let held = stored_revision(&store_path, MODEL, PRESET);

            edit_record(
                &store,
                "A3954",
                PRESET,
                edited_fields([60, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            );
            let second = stored_revision(&store_path, MODEL, PRESET);
            edit_record(&store, "A3954", PRESET, edited_fields(PRESET_GAINS));
            let third = stored_revision(&store_path, MODEL, PRESET);
            assert_ne!(held, second, "the first edit publishes a new version");
            assert_ne!(
                held, third,
                "returning to the earlier content still publishes a new version"
            );
            assert_ne!(second, third);

            let sent_before = frames.count();
            let stale = service
                .apply_stored_quick_preset(
                    ready.session_token,
                    ready.revision,
                    store_path.clone(),
                    MODEL.to_owned(),
                    PRESET.to_owned(),
                    held,
                )
                .expect("a request for an older record version is a typed result");
            assert!(
                matches!(
                    stale.result,
                    ModularWriteResult::Rejected {
                        reason: ModularRejection::StaleStoredPreset,
                    }
                ),
                "the request of the first version is refused: {:?}",
                stale.result
            );
            assert_eq!(
                frames.count(),
                sent_before,
                "a refused request sends no frame"
            );
        },
    );
}

/// R08: an unrelated record changes while the action for X is held.
#[test]
fn an_edit_of_another_record_leaves_the_held_action_valid() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    let other = "Дом";
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![quick_preset("A3954", PRESET), quick_preset("A3954", other)],
        })
        .expect("the store is published");
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, frames, updates| {
            let ready = wait_for_ready(updates);
            let held = stored_revision(&store_path, MODEL, PRESET);

            edit_record(
                &store,
                "A3954",
                other,
                edited_fields([60, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            );
            assert_eq!(
                held,
                stored_revision(&store_path, MODEL, PRESET),
                "editing another record keeps the version of X"
            );

            let sent_before = frames.count();
            let applied = service
                .apply_stored_quick_preset(
                    ready.session_token,
                    ready.revision,
                    store_path.clone(),
                    MODEL.to_owned(),
                    PRESET.to_owned(),
                    held,
                )
                .expect("the current version of X applies");
            assert!(
                matches!(applied.result, ModularWriteResult::Applied { .. }),
                "the held action for X still applies: {:?}",
                applied.result
            );
            assert_eq!(applied.preset_revision, held);
            assert!(
                frames.count() > sent_before,
                "an applied preset sends its frames"
            );
        },
    );
}

/// R09: the device of the same model is replaced before the held action executes.
#[test]
fn an_action_of_a_replaced_device_is_refused_without_a_frame_to_the_new_one() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);

    let first_frames = SentFrames::default();
    service
        .open_with(
            RecordingProvider {
                inner: VirtualSoundcoreDevice,
                frames: first_frames.clone(),
            },
            virtual_a3954_target(),
        )
        .expect("the first session opens");
    let first = wait_for_ready(&updates);
    let held = stored_revision(&store_path, MODEL, PRESET);
    subscription.unsubscribe();
    service.close_session().expect("the first session closes");

    // Closing releases the registration, so the re-entered session is observed
    // through a fresh subscription.
    let (second_recorder, second_updates) = Recorder::new();
    let second_subscription = service.subscribe(second_recorder);
    let second_frames = SentFrames::default();
    let mut other_target = virtual_a3954_target();
    other_target.mac = RedactedMac::from_octets([1; 6]);
    service
        .open_with(
            RecordingProvider {
                inner: VirtualSoundcoreDevice,
                frames: second_frames.clone(),
            },
            other_target,
        )
        .expect("the second session opens");
    let second = wait_for_ready(&second_updates);
    assert_ne!(
        first.session_token, second.session_token,
        "the replaced device owns a new session"
    );

    let sent_before = second_frames.count();
    let stale = service
        .apply_stored_quick_preset(
            first.session_token,
            first.revision,
            store_path.clone(),
            MODEL.to_owned(),
            PRESET.to_owned(),
            held,
        )
        .expect("a request of a replaced session is a typed result");
    assert!(
        matches!(
            stale.result,
            ModularWriteResult::Rejected {
                reason: ModularRejection::StaleSession,
            }
        ),
        "the action of the replaced device is refused: {:?}",
        stale.result
    );
    assert_eq!(
        second_frames.count(),
        sent_before,
        "the refused action sends no frame to the new device"
    );

    second_subscription.unsubscribe();
    let _ = service.close_session();
}

/// R10: the session reconnects to the same device.
#[test]
fn a_reconnected_session_does_not_replay_the_held_action() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    let frames = SentFrames::default();

    service
        .open_with(
            RecordingProvider {
                inner: VirtualSoundcoreDevice,
                frames: frames.clone(),
            },
            virtual_a3954_target(),
        )
        .expect("the first session opens");
    let first = wait_for_ready(&updates);
    let held = stored_revision(&store_path, MODEL, PRESET);
    subscription.unsubscribe();
    service.close_session().expect("the first session closes");

    // Closing releases the registration, so the re-entered session is observed
    // through a fresh subscription.
    let (second_recorder, second_updates) = Recorder::new();
    let second_subscription = service.subscribe(second_recorder);
    service
        .open_with(
            RecordingProvider {
                inner: VirtualSoundcoreDevice,
                frames: frames.clone(),
            },
            virtual_a3954_target(),
        )
        .expect("the reconnected session opens");
    let second = wait_for_ready(&second_updates);
    assert_ne!(first.session_token, second.session_token);

    let sent_before = frames.count();
    let stale = service
        .apply_stored_quick_preset(
            first.session_token,
            first.revision,
            store_path.clone(),
            MODEL.to_owned(),
            PRESET.to_owned(),
            held,
        )
        .expect("a request of a replaced session is a typed result");
    assert!(
        matches!(
            stale.result,
            ModularWriteResult::Rejected {
                reason: ModularRejection::StaleSession,
            }
        ),
        "the held action is not replayed: {:?}",
        stale.result
    );
    assert_eq!(
        frames.count(),
        sent_before,
        "the reconnected session replays nothing on its own"
    );

    let fresh = service
        .apply_stored_quick_preset(
            second.session_token,
            second.revision,
            store_path.clone(),
            MODEL.to_owned(),
            PRESET.to_owned(),
            stored_revision(&store_path, MODEL, PRESET),
        )
        .expect("a request of the current session is a typed result");
    assert!(
        matches!(fresh.result, ModularWriteResult::Applied { .. }),
        "an explicit request of the current session applies: {:?}",
        fresh.result
    );

    second_subscription.unsubscribe();
    let _ = service.close_session();
}

/// R20: reading the store again reports the same versions.
#[test]
fn a_reopened_store_reports_the_same_versions() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();

    let first = stored_revision(&store_path, MODEL, PRESET);
    let reopened = ProfileStore::new(&paths.destination);
    let versioned = reopened
        .load_versioned_library()
        .expect("readable")
        .expect("exists");
    let key = ProfileKey {
        model: "A3954".to_owned(),
        name: PRESET.to_owned(),
    };
    assert_eq!(
        versioned.quick_preset_revision(&key),
        Some(first),
        "a second read of one committed file reports the same version"
    );
    assert_eq!(stored_revision(&store_path, MODEL, PRESET), first);

    // A replacement that does not change the record keeps its version.
    let library = reopened.load_library().expect("readable").expect("exists");
    reopened
        .replace_library(&library)
        .expect("the unchanged library is published again");
    assert_eq!(
        stored_revision(&store_path, MODEL, PRESET),
        first,
        "an unchanged record keeps its version"
    );
}

/// R21: two models hold a record of the same name.
#[test]
fn a_record_of_another_model_keeps_its_own_version() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![quick_preset("A3954", PRESET), quick_preset("A3062", PRESET)],
        })
        .expect("the store is published");
    let store_path = paths.destination.display().to_string();
    let frames = SentFrames::default();

    with_recording_session(
        virtual_a3954_target(),
        frames,
        |service, _frames, updates| {
            let ready = wait_for_ready(updates);
            let held_a = stored_revision(&store_path, "A3954", PRESET);
            let held_b = stored_revision(&store_path, "A3062", PRESET);
            let before = ready_snapshot(&ready);

            let applied = service
                .apply_stored_quick_preset(
                    ready.session_token,
                    ready.revision,
                    store_path.clone(),
                    MODEL.to_owned(),
                    PRESET.to_owned(),
                    held_a,
                )
                .expect("the record of the connected model applies");
            assert!(
                matches!(applied.result, ModularWriteResult::Applied { .. }),
                "the record of the connected model applies: {:?}",
                applied.result
            );
            assert_eq!(
                stored_revision(&store_path, "A3062", PRESET),
                held_b,
                "the record of the other model keeps its own version"
            );
            let library = store.load_library().expect("readable").expect("exists");
            assert!(
                library
                    .snapshot
                    .quick_presets
                    .iter()
                    .any(|preset| preset.key.model == "A3062" && preset.key.name == PRESET),
                "the record of the other model is untouched"
            );
            assert_ne!(before, ready_snapshot(&service.current_view()));
        },
    );
}

// ---------------------------------------------------------------------------
// R22: a concurrent edit of the record while one command is in flight.
// ---------------------------------------------------------------------------

/// The curve a concurrent edit publishes, in tenths of a decibel.
const OTHER_GAINS: [i16; 10] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Holds the first frame a session sends after the gate is armed, so a test
/// can publish a newer version of the record while one command is in flight.
struct WriteGate {
    armed: AtomicBool,
    reached: Mutex<Option<mpsc::Sender<()>>>,
    release: tokio::sync::Semaphore,
}

impl WriteGate {
    fn new() -> (Arc<Self>, mpsc::Receiver<()>) {
        let (reached, receiver) = mpsc::channel();
        (
            Arc::new(Self {
                armed: AtomicBool::new(false),
                reached: Mutex::new(Some(reached)),
                release: tokio::sync::Semaphore::new(0),
            }),
            receiver,
        )
    }

    /// Arms the gate: the next frame the session sends waits on it.
    fn arm(&self) {
        self.armed.store(true, Ordering::SeqCst);
    }

    /// Reports that the armed frame reached the transport.
    fn open(&self) {
        let reached = self
            .reached
            .lock()
            .expect("the gate is never poisoned")
            .take();
        if let Some(reached) = reached {
            let _ = reached.send(());
        }
    }

    /// Lets the armed frame continue.
    fn release(&self) {
        self.release.add_permits(1);
    }
}

struct GatedProvider {
    inner: VirtualSoundcoreDevice,
    frames: SentFrames,
    gate: Arc<WriteGate>,
}

#[async_trait]
impl TransportProvider for GatedProvider {
    async fn connect(
        &self,
        target: &ConnectTarget,
    ) -> Result<Box<dyn TransportLink>, TransportError> {
        let link = self.inner.connect(target).await?;
        Ok(Box::new(GatedLink {
            inner: link,
            frames: self.frames.clone(),
            gate: Arc::clone(&self.gate),
        }))
    }
}

struct GatedLink {
    inner: Box<dyn TransportLink>,
    frames: SentFrames,
    gate: Arc<WriteGate>,
}

impl TransportLink for GatedLink {
    fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
        let (tx, rx) = self.inner.split();
        (
            Box::new(GatedTx {
                inner: tx,
                frames: self.frames,
                gate: self.gate,
            }),
            rx,
        )
    }
}

struct GatedTx {
    inner: Box<dyn LinkTx>,
    frames: SentFrames,
    gate: Arc<WriteGate>,
}

#[async_trait]
impl LinkTx for GatedTx {
    async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
        self.frames.push(&data);
        if self.gate.armed.swap(false, Ordering::SeqCst) {
            self.gate.open();
            let _permit = self
                .gate
                .release
                .acquire()
                .await
                .expect("the gate is never closed");
        }
        self.inner.send(data).await
    }

    async fn close(&mut self) {
        self.inner.close().await;
    }
}

/// R22: another client surface edits the record while one command is in flight.
///
/// The command was validated against one version of the record before its first
/// frame left, so a newer version published while it writes can neither change
/// what the device receives nor be reported as applied. A request formed from
/// the newer version still applies afterwards.
#[test]
fn an_in_flight_command_applies_the_version_it_validated() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let service = Arc::new(ModularSessionService::new());
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    let frames = SentFrames::default();
    let (gate, reached) = WriteGate::new();

    service
        .open_with(
            GatedProvider {
                inner: VirtualSoundcoreDevice,
                frames: frames.clone(),
                gate: Arc::clone(&gate),
            },
            virtual_a3954_target(),
        )
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);
    let held = stored_revision(&store_path, MODEL, PRESET);
    let sent_before = frames.count();
    gate.arm();

    let applying_service = Arc::clone(&service);
    let applying_store = store_path.clone();
    let token = ready.session_token;
    let revision = ready.revision;
    let applying = std::thread::spawn(move || {
        applying_service.apply_stored_quick_preset(
            token,
            revision,
            applying_store,
            MODEL.to_owned(),
            PRESET.to_owned(),
            held,
        )
    });

    reached
        .recv_timeout(READY_TIMEOUT)
        .expect("the command reaches its first frame");
    assert!(
        frames.count() > sent_before,
        "the in-flight command sent its first frame"
    );

    // Another client surface publishes a newer version of the record while the
    // command is in flight.
    edit_record(&store, "A3954", PRESET, edited_fields(OTHER_GAINS));
    let current = stored_revision(&store_path, MODEL, PRESET);
    assert!(
        current > held,
        "the concurrent edit publishes a newer version of the record"
    );

    gate.release();
    let applied = applying
        .join()
        .expect("the applying thread finishes")
        .expect("the in-flight command is a typed result");
    assert_eq!(
        applied.preset_revision, held,
        "the command reports the version it validated"
    );
    let ModularWriteResult::Applied { snapshot } = applied.result else {
        panic!(
            "the command that validated its version applies: {:?}",
            applied.result
        );
    };
    assert_eq!(
        snapshot
            .equalizer
            .expect("the A3954 reports its confirmed curve")
            .gains_tenths,
        PRESET_GAINS.map(i32::from).to_vec(),
        "the device holds the values of the version the command validated"
    );

    // A request formed from the newer version still applies afterwards.
    let settled = settled_view(&service, ready.revision);
    let fresh = service
        .apply_stored_quick_preset(
            settled.session_token,
            settled.revision,
            store_path.clone(),
            MODEL.to_owned(),
            PRESET.to_owned(),
            current,
        )
        .expect("a request for the newer version is a typed result");
    assert_eq!(
        fresh.preset_revision, current,
        "the newer request reports the version it applied"
    );
    let ModularWriteResult::Applied { snapshot: newer } = fresh.result else {
        panic!("the newer version applies: {:?}", fresh.result);
    };
    assert_eq!(
        newer
            .equalizer
            .expect("the A3954 reports its confirmed curve")
            .gains_tenths,
        OTHER_GAINS.map(i32::from).to_vec(),
        "the newer version writes its own values"
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}

/// R24: live equalizer and a stored quick preset in both orders.
///
/// Binding a surface action to the version of the record must not change how
/// the two surfaces order their commands: the live position is admitted
/// against the displayed revision, the stored preset still applies the version
/// it validated, and each command is confirmed in the order it was accepted.
#[test]
fn a_live_equalizer_and_a_stored_preset_keep_their_order_in_both_sequences() {
    // The shared catalog reports the A3954 `volumeAdjustments` curve with eight
    // bands; the confirmed snapshot reports the ten bands the device measures.
    let curve = r#"{"type":"i16Vec","value":[20,0,0,0,0,0,0,0]}"#;

    // The live position first, then the stored preset.
    {
        let paths = Paths::new();
        let store = ProfileStore::new(&paths.destination);
        store_with_one_record(&store);
        let store_path = paths.destination.display().to_string();
        let frames = SentFrames::default();

        with_recording_session(
            virtual_a3954_target(),
            frames,
            |service, frames, updates| {
                let ready = wait_for_ready(updates);
                assert_eq!(
                    service
                        .set_equalizer_live(ready.session_token, ready.revision, curve.to_owned(),)
                        .expect("a live equalizer publication is a typed outcome"),
                    super::types::ModularLiveEqualizerOutcome::Queued,
                    "the displayed revision admits the live position"
                );
                let settled = settled_view(service, ready.revision);
                let held = stored_revision(&store_path, MODEL, PRESET);
                let sent_before = frames.count();
                let applied = service
                    .apply_stored_quick_preset(
                        settled.session_token,
                        settled.revision,
                        store_path.clone(),
                        MODEL.to_owned(),
                        PRESET.to_owned(),
                        held,
                    )
                    .expect("the stored preset is a typed result");
                assert_eq!(
                    applied.preset_revision, held,
                    "the preset reports the version it validated"
                );
                let ModularWriteResult::Applied { snapshot } = applied.result else {
                    panic!(
                        "the stored preset applies after a live position: {:?}",
                        applied.result
                    );
                };
                assert_eq!(
                    snapshot
                        .equalizer
                        .expect("the A3954 reports its confirmed curve")
                        .gains_tenths,
                    PRESET_GAINS.map(i32::from).to_vec(),
                    "the accepted preset command is ordered after the live position"
                );
                assert!(frames.count() > sent_before, "the preset sends its frames");
            },
        );
    }

    // The stored preset first, then the live position.
    {
        let paths = Paths::new();
        let store = ProfileStore::new(&paths.destination);
        store_with_one_record(&store);
        let store_path = paths.destination.display().to_string();
        let frames = SentFrames::default();

        with_recording_session(
            virtual_a3954_target(),
            frames,
            |service, _frames, updates| {
                let ready = wait_for_ready(updates);
                let held = stored_revision(&store_path, MODEL, PRESET);
                let applied = service
                    .apply_stored_quick_preset(
                        ready.session_token,
                        ready.revision,
                        store_path.clone(),
                        MODEL.to_owned(),
                        PRESET.to_owned(),
                        held,
                    )
                    .expect("the stored preset is a typed result");
                assert_eq!(
                    applied.preset_revision, held,
                    "the preset reports the version it validated"
                );
                let ModularWriteResult::Applied { snapshot } = applied.result else {
                    panic!("the stored preset applies: {:?}", applied.result);
                };
                assert_eq!(
                    snapshot
                        .equalizer
                        .expect("the A3954 reports its confirmed curve")
                        .gains_tenths,
                    PRESET_GAINS.map(i32::from).to_vec(),
                    "the preset confirms its own curve"
                );

                let settled = settled_view(service, ready.revision);
                assert_eq!(
                    service
                        .set_equalizer_live(
                            settled.session_token,
                            settled.revision,
                            curve.to_owned(),
                        )
                        .expect("a live equalizer publication is a typed outcome"),
                    super::types::ModularLiveEqualizerOutcome::Queued,
                    "the revision the preset confirmed admits the live position"
                );
                let after = settled_view(service, settled.revision);
                assert_eq!(
                    ready_snapshot(&after)
                        .equalizer
                        .expect("the A3954 reports its confirmed curve")
                        .gains_tenths,
                    vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0],
                    "the live position is confirmed after the accepted preset command"
                );
            },
        );
    }
}

/// R20: a reopened store keeps a deleted record deleted and never reuses a
/// version.
///
/// A restart reads the same committed file again: a record that was deleted
/// stays deleted, and a record created again afterwards gets a version newer
/// than the one the deleted record held, so no held action can match it.
#[test]
fn a_reopened_store_keeps_a_deleted_record_deleted_and_never_reuses_a_version() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let first = stored_revision(&store_path, MODEL, PRESET);
    assert!(first > 0, "the published record has a version");

    // The record is deleted the way a client deletes it.
    let mut library = store.load_library().expect("readable").expect("exists");
    library.snapshot.quick_presets.clear();
    store
        .replace_library(&library)
        .expect("the deletion is published");
    assert_eq!(
        stored_revision(&store_path, MODEL, PRESET),
        0,
        "a deleted record reports no version"
    );

    // A restart reads the committed file again.
    let reopened = ProfileStore::new(&paths.destination);
    let reopened_library = reopened.load_library().expect("readable").expect("exists");
    assert!(
        reopened_library.snapshot.quick_presets.is_empty(),
        "a restart does not restore a deleted record"
    );
    assert_eq!(
        stored_revision(&store_path, MODEL, PRESET),
        0,
        "the deleted record stays deleted"
    );

    // A record created again after the restart never reuses the version the
    // deleted record held.
    add_record(&reopened, quick_preset("A3954", PRESET));
    let recreated = stored_revision(&store_path, MODEL, PRESET);
    assert!(
        recreated > first,
        "a recreated record gets a version newer than the deleted one: {recreated} <= {first}"
    );
}

/// R19: a save that is not committed keeps the readable version the record had.
///
/// The store validates before it publishes and publishes atomically, so a save
/// that cannot be committed leaves the record exactly as it was: the same
/// fields, the same version, and no version consumed for the change that was
/// not saved.
#[test]
fn a_save_that_is_not_committed_keeps_the_readable_version_and_consumes_no_version() {
    let paths = Paths::new();
    let store = ProfileStore::new(&paths.destination);
    store_with_one_record(&store);
    let store_path = paths.destination.display().to_string();
    let before = stored_revision(&store_path, MODEL, PRESET);

    // An edited record the store refuses to publish.
    let mut library = store.load_library().expect("readable").expect("exists");
    library.snapshot.quick_presets[0]
        .fields
        .push(super::profiles::test_preset_field(
            "volumeAdjustments",
            PresetValue::F32(f32::NAN),
            true,
        ));
    let refused = store.replace_library(&library);
    assert!(
        refused.is_err(),
        "a record the store refuses is not published: {refused:?}"
    );

    assert_eq!(
        stored_revision(&store_path, MODEL, PRESET),
        before,
        "the refused save keeps the version of the record"
    );
    let readable = store.load_library().expect("readable").expect("exists");
    let record = readable
        .snapshot
        .quick_presets
        .iter()
        .find(|preset| preset.key.name == PRESET)
        .expect("the record is still readable");
    assert_eq!(
        record.fields.len(),
        2,
        "the refused save published no field"
    );
    assert!(
        record.fields.iter().any(|field| matches!(
            &field.value,
            PresetValue::I16Vec(gains) if gains == &PRESET_GAINS.to_vec()
        )),
        "the previous readable version of the record is intact"
    );
}

/// Waits until the merge staged its copy of the source database.
///
/// The staged file appears after the merge read the destination store and before it opens the source,
/// so its appearance pins the interleaving: the merge read the destination before the bridge delete
/// ran. The wait observes that event, so no assertion depends on how long it takes.
fn await_staged_backup(backup: &Path) {
    let directory = backup.parent().expect("the backup has a directory");
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let staged = fs::read_dir(directory)
            .expect("the backup directory is readable")
            .filter_map(Result::ok)
            .any(|entry| entry.path() != backup);
        if staged {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the merge staged its copy of the source before reading it"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_bridge_delete_during_migration_is_not_overwritten_by_the_merge() {
    let paths = Paths::new();
    let backup_dir = paths.directory.path().join("backup");
    fs::create_dir(&backup_dir).expect("the backup directory is created");
    let backup = backup_dir.join("legacy-profiles.sqlite");
    let store = ProfileStore::new(&paths.destination);
    let key = ProfileKey {
        model: "A3954".into(),
        name: "X".into(),
    };
    store
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: vec![quick_preset("A3954", "X")],
        })
        .expect("the destination store is seeded");

    let source = paths.source.display().to_string();
    let backup_string = backup.display().to_string();
    let destination = paths.destination.display().to_string();
    let connection = legacy_fixture(&paths.source);
    connection
        .execute_batch("PRAGMA journal_mode=DELETE; BEGIN EXCLUSIVE")
        .expect("the source transaction is held");
    let worker =
        thread::spawn(move || merge_legacy_profile_store(source, backup_string, destination));
    // The merge read the destination store before the bridge delete ran, and the EXCLUSIVE source
    // transaction keeps it out of its store transaction until COMMIT, so the bridge delete commits
    // first and the merge transaction observes it.
    await_staged_backup(&backup);
    assert!(
        store
            .load_library()
            .expect("readable")
            .expect("exists")
            .snapshot
            .quick_preset("A3954", "X")
            .is_some(),
        "the merge has not committed before the bridge delete"
    );
    let path = paths.destination.display().to_string();
    super::profiles::delete_quick_preset(
        &path,
        &super::types::ModularStoredPresetTarget {
            model: MODEL.into(),
            name: "X".into(),
            preset_revision: stored_revision(&path, MODEL, "X"),
            generation: 1,
        },
        || true,
    )
    .expect("the bridge delete is stored");
    assert_eq!(
        store
            .load_library()
            .expect("readable")
            .expect("exists")
            .deleted_quick_presets,
        vec![key.clone()]
    );
    connection
        .execute_batch("COMMIT")
        .expect("the source transaction is released");
    let outcome = worker.join().unwrap().expect("the merge succeeds");
    assert_eq!(
        outcome.imported, 4,
        "all four legacy records are imported into the store"
    );
    let after = store.load_library().expect("readable").expect("exists");
    assert!(
        after.snapshot.quick_preset("A3954", "X").is_none(),
        "the record deleted through the bridge is not resurrected"
    );
    assert_eq!(after.deleted_quick_presets, vec![key]);
    assert!(after.snapshot.quick_preset("A3954", PRESET).is_some());
}

#[test]
fn stored_preset_revisions_must_fit_the_android_long_contract() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("profiles.json");
    let store = path.to_str().unwrap();
    let key = serde_json::json!({"model": MODEL, "name": "Preset"});
    let limit = i64::MAX.unsigned_abs();
    for revision in [limit, limit + 1] {
        let contents = serde_json::json!({
            "schema_version": 2,
            "snapshot": {
                "equalizerProfiles": [],
                "quickPresets": [{"key": key, "fields": []}],
            },
            "quick_preset_revisions": [{"key": key, "revision": revision}],
            "revision_clock": u64::MAX,
        });
        fs::write(&path, serde_json::to_vec(&contents).unwrap()).unwrap();
        let identities = stored_quick_preset_identities(store.to_owned(), MODEL.to_owned());
        let json = stored_quick_presets_json(store.to_owned(), MODEL.to_owned());
        if revision == limit {
            assert_eq!(identities.unwrap()[0].revision, limit);
            let records: serde_json::Value = serde_json::from_str(&json.unwrap()).unwrap();
            assert_eq!(records[0]["revision"].as_i64(), Some(i64::MAX));
        } else {
            assert!(matches!(
                identities,
                Err(ModularProfileStoreError::InvalidData)
            ));
            assert!(matches!(json, Err(ModularProfileStoreError::InvalidData)));
        }
    }
}

#[test]
fn an_exhausted_revision_counter_surfaces_a_typed_bridge_error_on_a_write() {
    let paths = Paths::new();
    let store = paths.destination.display().to_string();
    let service = ModularSessionService::new();
    let (recorder, updates) = Recorder::new();
    let subscription = service.subscribe(recorder);
    service
        .open_demo()
        .expect("the virtual A3954 session opens");
    let ready = wait_for_ready(&updates);

    // The store exists with an exhausted revision clock: no record can receive a new version.
    ProfileStore::new(&paths.destination)
        .replace(&ProfileSnapshot {
            equalizer_profiles: Vec::new(),
            quick_presets: Vec::new(),
        })
        .expect("the initial store is published");
    let mut stored: serde_json::Value =
        serde_json::from_slice(&fs::read(&paths.destination).expect("the store is readable"))
            .expect("the store is JSON");
    stored["revision_clock"] = serde_json::json!(u64::MAX);
    fs::write(
        &paths.destination,
        serde_json::to_vec(&stored).expect("the store serializes"),
    )
    .expect("the exhausted clock is stored");
    let before = fs::read(&paths.destination).expect("the store is readable");

    let refused = service
        .save_stored_quick_preset(
            store,
            ready.session_token,
            ready.revision,
            "Новый".to_owned(),
        )
        .expect_err("an exhausted revision counter refuses the write");
    assert!(
        matches!(refused, ModularServiceError::ProfileStoreRevisionExhausted),
        "the typed cause reaches the client instead of a generic store failure: {refused:?}"
    );
    assert_eq!(
        fs::read(&paths.destination).expect("the store is readable"),
        before,
        "the refused write leaves the store untouched"
    );

    subscription.unsubscribe();
    let _ = service.close_session();
}
