//! Bridge-level tests of the 1.x profile migration and the stored preset library.
//!
//! The tests build the test 1.x database (never user data), run the exported
//! migration exactly like Kotlin does, read the versioned store and drive the
//! virtual A3954 through the exported session service. They cover the source
//! retention, atomic activation and marker, corruption and interruption retries,
//! the Room slot resolution by model and name and the end-to-end application of
//! a migrated preset.

use std::{
    path::Path,
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

use openscl4_profiles::{EqualizerProfile, PresetValue, ProfileKey, ProfileSnapshot, ProfileStore};
use rusqlite::Connection;

use super::{
    profiles::{
        ModularLegacyMergeOutcome, ModularLegacyMigrationError, ModularProfileStoreError,
        merge_legacy_profile_store, stored_profile_store_summary, stored_quick_preset_names,
    },
    service::ModularSessionService,
    types::{
        ModularCommandFailure, ModularConnection, ModularListenerError, ModularRejection,
        ModularServiceError, ModularSessionView, ModularWriteResult,
    },
};

const READY_TIMEOUT: Duration = Duration::from_secs(15);
const MODEL: &str = "SoundcoreA3954";
const PRESET: &str = "В дороге";

/// A 1.x quick preset whose enabled fields the pilot can project.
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

/// The preset fixture with the equalizer field that the pilot projects.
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
            quick_presets: vec![quick_preset("A3954", "Мой пилот")],
        })
        .expect("the pilot store is published");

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
        preset_of(&merged, "A3954", "Мой пилот").key.name == "Мой пилот",
        "the pilot's own preset is preserved"
    );
    assert_eq!(merged.equalizer_profiles.len(), 2);
    assert_eq!(
        merged.quick_presets.len(),
        3,
        "the pilot's own preset and the two missing 1.x presets"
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
        )
        .expect("the migrated slot applies");
    assert_eq!(
        applied.omitted_fields, 1,
        "only the sound mode and equalizer are part of the pilot projection"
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
            store_path,
            "A3954".to_owned(),
            PRESET.to_owned(),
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
        )
        .expect("the refusal is a typed result");
    assert_eq!(refused.omitted_fields, 1);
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
