use std::{
    fmt, fs,
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

use macaddr::MacAddr6;
use openscl4_lib::{DeviceModel, storage::PairedDevice};
use rusqlite::Connection;
use tempfile::tempdir;

use super::saved_devices::{ModularSavedDevices, ModularSavedDevicesError};
use crate::serializable;

const REAL_MAC: [u8; 6] = [0x02, 0x11, 0x22, 0x33, 0x44, 0x55];
const OTHER_MAC: [u8; 6] = [0x02, 0x66, 0x77, 0x88, 0x99, 0xaa];
const MISSING_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x00, 0xff];

fn serializable_mac(octets: [u8; 6]) -> serializable::MacAddr6 {
    serializable::MacAddr6(MacAddr6::from(octets))
}

fn record(octets: [u8; 6], model: DeviceModel, is_demo: bool) -> PairedDevice {
    PairedDevice {
        mac_address: MacAddr6::from(octets),
        model,
        is_demo,
    }
}

fn wrapped(record: &PairedDevice) -> serializable::PairedDevice {
    serializable::PairedDevice(*record)
}

fn store(path: &Path) -> Arc<ModularSavedDevices> {
    ModularSavedDevices::new(path.to_string_lossy().to_string())
}

fn listed(devices: &ModularSavedDevices) -> Vec<PairedDevice> {
    devices
        .list()
        .unwrap()
        .into_iter()
        .map(|device| device.0)
        .collect()
}

fn got(devices: &ModularSavedDevices, octets: [u8; 6]) -> Option<PairedDevice> {
    devices
        .get(serializable_mac(octets))
        .unwrap()
        .map(|device| device.0)
}

fn list_error(devices: &ModularSavedDevices) -> ModularSavedDevicesError {
    match devices.list() {
        Ok(_) => panic!("expected listing to fail"),
        Err(error) => error,
    }
}

fn get_error(devices: &ModularSavedDevices, octets: [u8; 6]) -> ModularSavedDevicesError {
    match devices.get(serializable_mac(octets)) {
        Ok(_) => panic!("expected reading to fail"),
        Err(error) => error,
    }
}

#[test]
fn explicit_database_recovery_through_android_exports_keeps_originals() {
    use super::saved_devices::{
        AndroidDatabaseMigrationError, list_android_database_candidates, recover_android_database,
        resolve_android_database,
    };
    let directory = tempdir().unwrap();
    let path = directory.path();
    let legacy = path.join("openscq30_lib.sqlite");
    let active = path.join("openscl4.sqlite");
    let prior = record(REAL_MAC, DeviceModel::SoundcoreA3954, false);
    let other = record(OTHER_MAC, DeviceModel::SoundcoreA3028, true);
    store(&legacy).add(wrapped(&prior)).unwrap();
    store(&active).add(wrapped(&other)).unwrap();
    let before = [fs::read(&legacy).unwrap(), fs::read(&active).unwrap()];
    let directory = path.to_str().unwrap().to_owned();
    assert!(matches!(
        resolve_android_database(directory.clone()),
        Err(AndroidDatabaseMigrationError::Ambiguous)
    ));
    let candidates = list_android_database_candidates(directory.clone()).unwrap();
    assert_eq!(candidates.len(), 2);
    let choice = candidates
        .into_iter()
        .find(|candidate| candidate.legacy_filename)
        .unwrap();
    assert_eq!(choice.name, legacy.file_name().unwrap().to_str().unwrap());
    assert_eq!(choice.devices, 1);
    let selected = recover_android_database(directory.clone(), choice).unwrap();
    assert!(selected.legacy_profiles);
    assert_eq!(listed(&store(Path::new(&selected.path))), vec![prior]);
    assert_eq!(
        resolve_android_database(directory).unwrap().path,
        selected.path
    );
    assert_eq!(
        [fs::read(&legacy).unwrap(), fs::read(&active).unwrap()],
        before
    );
}

#[test]
fn a_missing_database_reads_empty_and_is_created_only_by_the_first_write() {
    let directory = tempdir().unwrap();
    let nested = directory.path().join("nested");
    let path = nested.join("openscl4.sqlite");
    let devices = store(&path);

    assert_eq!(listed(&devices), Vec::new());
    assert_eq!(got(&devices, REAL_MAC), None);
    assert_eq!(
        devices.initialize(),
        Err(ModularSavedDevicesError::MissingDatabase)
    );
    assert!(
        !path.exists(),
        "reading and initialize must not create the database"
    );
    assert!(
        !nested.exists(),
        "initialize must not create the database directory either"
    );

    let record = record(REAL_MAC, DeviceModel::SoundcoreA3954, false);
    devices.add(wrapped(&record)).unwrap();
    assert!(path.exists());
    assert_eq!(listed(&devices), vec![record]);
    assert_eq!(got(&devices, REAL_MAC), Some(record));
    assert_eq!(devices.initialize(), Ok(()));
}

#[test]
fn add_replaces_a_record_of_the_same_address_and_remove_deletes_only_that_record() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("openscl4.sqlite");
    let devices = store(&path);
    let first = record(REAL_MAC, DeviceModel::SoundcoreA3954, false);
    let updated = record(REAL_MAC, DeviceModel::SoundcoreA3955, true);
    let other = record(OTHER_MAC, DeviceModel::SoundcoreA3062, false);

    devices.add(wrapped(&first)).unwrap();
    devices.add(wrapped(&updated)).unwrap();
    devices.add(wrapped(&other)).unwrap();
    let records = listed(&devices);
    assert_eq!(records.len(), 2);
    assert!(records.contains(&updated));
    assert!(records.contains(&other));

    devices.remove(serializable_mac(REAL_MAC)).unwrap();
    assert_eq!(listed(&devices), vec![other]);
    assert_eq!(got(&devices, REAL_MAC), None);
    assert_eq!(
        devices.remove(serializable_mac(REAL_MAC)),
        Err(ModularSavedDevicesError::NotFound)
    );
    assert_eq!(
        devices.remove(serializable_mac(MISSING_MAC)),
        Err(ModularSavedDevicesError::NotFound)
    );
    assert_eq!(listed(&devices), vec![other]);
}

#[test]
fn update_requires_the_same_existing_target_and_changes_the_record() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("openscl4.sqlite");
    let devices = store(&path);
    let original = record(REAL_MAC, DeviceModel::SoundcoreA3954, false);
    let updated = record(REAL_MAC, DeviceModel::SoundcoreA3955, true);
    let mismatch = record(OTHER_MAC, DeviceModel::SoundcoreA3062, false);
    let missing = record(MISSING_MAC, DeviceModel::SoundcoreA3062, false);

    devices.add(wrapped(&original)).unwrap();
    assert_eq!(
        devices.update(serializable_mac(REAL_MAC), wrapped(&mismatch)),
        Err(ModularSavedDevicesError::TargetMismatch)
    );
    assert_eq!(got(&devices, REAL_MAC), Some(original));
    devices
        .update(serializable_mac(REAL_MAC), wrapped(&updated))
        .unwrap();
    assert_eq!(got(&devices, REAL_MAC), Some(updated));
    assert_eq!(
        devices.update(serializable_mac(MISSING_MAC), wrapped(&missing)),
        Err(ModularSavedDevicesError::NotFound)
    );
}

#[test]
fn an_existing_unmigrated_or_newer_schema_is_refused_without_writing() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("future.sqlite");
    {
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE marker (value INTEGER NOT NULL);
                 INSERT INTO marker VALUES (7);
                 PRAGMA user_version = 99;",
            )
            .unwrap();
    }
    let before = fs::metadata(&path).unwrap().len();
    let devices = store(&path);
    let new_record = record(REAL_MAC, DeviceModel::SoundcoreA3954, false);

    assert_eq!(
        list_error(&devices),
        ModularSavedDevicesError::UnmigratedSchema
    );
    assert_eq!(
        get_error(&devices, REAL_MAC),
        ModularSavedDevicesError::UnmigratedSchema
    );
    assert_eq!(
        devices.initialize(),
        Err(ModularSavedDevicesError::UnmigratedSchema)
    );
    assert_eq!(
        devices.add(wrapped(&new_record)),
        Err(ModularSavedDevicesError::UnmigratedSchema)
    );
    assert_eq!(
        devices.remove(serializable_mac(REAL_MAC)),
        Err(ModularSavedDevicesError::UnmigratedSchema)
    );

    let connection = Connection::open(&path).unwrap();
    let version: u32 = connection
        .query_row("SELECT user_version FROM pragma_user_version", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(version, 99, "the newer schema version is left untouched");
    let marker: i64 = connection
        .query_row("SELECT value FROM marker", [], |row| row.get(0))
        .unwrap();
    assert_eq!(marker, 7, "the existing data is left untouched");
    assert_eq!(fs::metadata(&path).unwrap().len(), before);
}

#[test]
fn two_instances_share_one_database_and_observe_committed_changes() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("openscl4.sqlite");
    let first = store(&path);
    let second = store(&path);
    let record = record(REAL_MAC, DeviceModel::SoundcoreA3954, false);

    first.add(wrapped(&record)).unwrap();
    assert_eq!(listed(&second), vec![record]);
    second.remove(serializable_mac(REAL_MAC)).unwrap();
    assert_eq!(listed(&first), Vec::new());
}

#[test]
fn a_corrupt_database_is_a_storage_error_without_addresses() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("corrupt.sqlite");
    fs::write(&path, b"not a sqlite database: synthetic fixture").unwrap();
    let devices = store(&path);

    let error = list_error(&devices);
    assert_eq!(error, ModularSavedDevicesError::Storage);
    assert_no_identifier(&error.to_string(), MacAddr6::from(REAL_MAC));
    assert_no_identifier(&format!("{error:?}"), MacAddr6::from(REAL_MAC));
}

struct CaptureSubscriber(Arc<Mutex<Vec<String>>>);

impl fmt::Debug for CaptureSubscriber {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CaptureSubscriber")
            .finish_non_exhaustive()
    }
}

impl tracing::Subscriber for CaptureSubscriber {
    fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, attributes: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        self.0
            .lock()
            .expect("capture lock")
            .push(format!("span={}", attributes.metadata().name()));
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

    fn event(&self, _event: &tracing::Event<'_>) {}

    fn enter(&self, _span: &tracing::span::Id) {}

    fn exit(&self, _span: &tracing::span::Id) {}

    fn clone_span(&self, span: &tracing::span::Id) -> tracing::span::Id {
        span.clone()
    }

    fn try_close(&self, _span: tracing::span::Id) -> bool {
        true
    }
}

static CAPTURED: OnceLock<Arc<Mutex<Vec<String>>>> = OnceLock::new();

fn capture_logs() -> Arc<Mutex<Vec<String>>> {
    CAPTURED
        .get_or_init(|| {
            let lines = Arc::new(Mutex::new(Vec::new()));
            let _ = tracing::subscriber::set_global_default(CaptureSubscriber(lines.clone()));
            lines
        })
        .clone()
}

fn identifier_forms(marker: MacAddr6) -> Vec<String> {
    let colon = marker.to_string().to_lowercase();
    vec![
        colon.clone(),
        colon.replace(':', ""),
        colon.replace(':', "-"),
        colon.replace(':', " "),
        format!("{marker:?}").to_lowercase(),
    ]
}

fn assert_no_identifier(text: &str, marker: MacAddr6) {
    let lower = text.to_lowercase();
    for form in identifier_forms(marker) {
        assert!(
            !lower.contains(&form),
            "raw address leaked as {form}: {text}"
        );
    }
}

fn assert_error_is_safe(error: &ModularSavedDevicesError, marker: MacAddr6) {
    assert_no_identifier(&error.to_string(), marker);
    assert_no_identifier(&format!("{error:?}"), marker);
}

#[test]
fn errors_and_logs_name_no_raw_identifiers() {
    let logs = capture_logs();
    let marker = MacAddr6::from(REAL_MAC);
    {
        let _guard = tracing::info_span!("capture_probe", marker = ?marker).entered();
    }
    assert!(
        logs.lock()
            .expect("capture lock")
            .iter()
            .any(|line| line.contains("capture_probe")),
        "the capture observes recorded span fields"
    );
    logs.lock().expect("capture lock").clear();

    let directory = tempdir().unwrap();
    let path = directory.path().join("openscl4.sqlite");
    let devices = store(&path);
    let saved = record(REAL_MAC, DeviceModel::SoundcoreA3954, false);
    devices.add(wrapped(&saved)).unwrap();

    let mismatch = devices
        .update(
            serializable_mac(REAL_MAC),
            wrapped(&record(OTHER_MAC, DeviceModel::SoundcoreA3062, false)),
        )
        .expect_err("a changed target must be refused");
    assert_error_is_safe(&mismatch, marker);
    let missing = devices
        .remove(serializable_mac(MISSING_MAC))
        .expect_err("a missing record is an error");
    assert_error_is_safe(&missing, marker);

    devices.remove(serializable_mac(REAL_MAC)).unwrap();
    let captured = logs.lock().expect("capture lock").join("\n");
    assert_no_identifier(&captured, marker);
}
