//! Shared access to the saved devices kept in the legacy SQLite database.
//!
//! The store reads, adds, updates and removes `paired_device` records over the existing schema and migrations
//! without creating `OpenSCQ30Session`, a driver or a transport. Both APIs use the same database file in the
//! same schema and observe each other's committed changes. Reads never create or migrate a database: a missing
//! file reads as empty, and an existing file without the current schema returns `UnmigratedSchema` and is left
//! untouched. Only the first `add` creates the directory, database and schema, while `initialize` can migrate
//! an existing older database without creating a missing one or adding a device record.
//!
//! Reads are not snapshot-isolated across their two statements: the schema version check and the following
//! query run as separate statements, so a schema version committed by another connection between them is not
//! covered by the check and the read may observe the changed schema or fail as a storage error. Reads never
//! write, create or migrate the database, so this accepted limitation cannot change stored data; write paths
//! keep their schema check and record change in one transaction.
//!
//! A saved device is only the record: its model, address and whether it is a demonstration device. Reading or
//! changing it opens no Bluetooth connection and no management session.

use std::path::{Path, PathBuf};

use macaddr::MacAddr6;
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use thiserror::Error;

use super::{Error as StorageError, PairedDevice, migration, paired_device};

/// Why a saved-device operation failed.
///
/// Neither the variants nor their messages name a device identifier, so callers may show or log them.
#[derive(Debug, Error)]
pub enum SavedDevicesError {
    /// No saved record exists for the requested address.
    #[error("saved device not found")]
    NotFound,
    /// The record passed to an update names a different address than the target it would change.
    #[error("saved device target does not match the record address")]
    TargetMismatch,
    /// The existing database file does not have the exact schema version this build expects and was left
    /// unmodified: its schema is either older than this build (not migrated yet) or newer (migrated by a newer
    /// build).
    #[error("saved device database schema is not the current version")]
    UnmigratedSchema,
    /// The database file does not exist, so initialization has nothing to migrate.
    #[error("saved device database does not exist")]
    MissingDatabase,
    /// The database could not be read or written.
    #[error("saved device storage failed")]
    Storage(#[source] StorageError),
    /// The blocking database operation did not complete.
    #[error("saved device storage task failed")]
    TaskFailed,
}

impl SavedDevicesError {
    fn from_storage(error: impl Into<StorageError>) -> Self {
        match error.into() {
            StorageError::NotFound { .. } => Self::NotFound,
            other => Self::Storage(other),
        }
    }
}

/// Reads and changes saved devices over the existing SQLite database.
///
/// The store is a path handle; every operation uses its own connection, so it does not hold the database open and
/// a reopened store observes committed changes. It performs no Bluetooth, driver or session work.
#[derive(Clone, Debug)]
pub struct SavedDevicesStore {
    path: PathBuf,
}

impl SavedDevicesStore {
    /// Selects the SQLite database that keeps the saved devices. The database is not opened or created yet.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Returns every readable saved record in the legacy storage order.
    ///
    /// A missing database reads as an empty list without creating the file, and an existing database that does
    /// not have the current schema is `UnmigratedSchema` without being written. A record this build cannot decode
    /// is skipped and left in place, exactly as the legacy read does.
    ///
    /// The schema check and the query are separate statements, so a schema change committed between them is not
    /// covered by the check: the call can observe the changed schema or return a storage error. Reading never
    /// writes, creates or migrates the database.
    pub async fn list(&self) -> Result<Vec<PairedDevice>, SavedDevicesError> {
        let path = self.path.clone();
        blocking(move || {
            let Some(connection) = open_existing(&path, read_flags())? else {
                return Ok(Vec::new());
            };
            paired_device::fetch_all(&connection).map_err(SavedDevicesError::from_storage)
        })
        .await
    }

    /// Returns the saved record of an address, or `None` when the database or the record is missing.
    ///
    /// A missing database is not created. An existing database that does not have the current schema is
    /// `UnmigratedSchema` and is left untouched.
    ///
    /// As with `list`, the schema check and the query are separate statements, so a schema change committed
    /// between them can be observed or surface as a storage error; reading never writes.
    pub async fn get(
        &self,
        mac_address: MacAddr6,
    ) -> Result<Option<PairedDevice>, SavedDevicesError> {
        let path = self.path.clone();
        blocking(move || {
            let Some(connection) = open_existing(&path, read_flags())? else {
                return Ok(None);
            };
            paired_device::fetch(&connection, mac_address).map_err(SavedDevicesError::from_storage)
        })
        .await
    }

    /// Saves a record, replacing an existing record of the same address as the legacy `pair` does.
    ///
    /// A missing database and its directory are created and migrated here, on the first write. The schema
    /// check, any migration and the record write share one exclusive transaction, so a schema written by a
    /// concurrent writer is either seen and refused before writing or cannot start until this write commits.
    pub async fn add(&self, paired_device: PairedDevice) -> Result<(), SavedDevicesError> {
        let path = self.path.clone();
        blocking(move || {
            let mut connection = open_or_create(&path)?;
            test_point::pause(&path);
            let tx = connection
                .transaction_with_behavior(TransactionBehavior::Exclusive)
                .map_err(SavedDevicesError::from_storage)?;
            match migration::migrate_existing_in(&tx).map_err(SavedDevicesError::from_storage)? {
                migration::ExistingMigration::Newer => {
                    tx.rollback().map_err(SavedDevicesError::from_storage)?;
                    Err(SavedDevicesError::UnmigratedSchema)
                }
                migration::ExistingMigration::Current | migration::ExistingMigration::Migrated => {
                    paired_device::upsert(&tx, paired_device)
                        .map_err(SavedDevicesError::from_storage)?;
                    tx.commit().map_err(SavedDevicesError::from_storage)?;
                    Ok(())
                }
            }
        })
        .await
    }

    /// Migrates an existing database to the current schema without creating a missing database or a record.
    ///
    /// A missing database returns `MissingDatabase` and creates nothing, including its directory. An existing
    /// database with an older schema is migrated in place, an already current database is left as is, and a
    /// database with a newer schema returns `UnmigratedSchema` without being written.
    pub async fn initialize(&self) -> Result<(), SavedDevicesError> {
        let path = self.path.clone();
        blocking(move || {
            let Some(mut connection) = open_existing_connection(&path, write_flags())? else {
                return Err(SavedDevicesError::MissingDatabase);
            };
            test_point::pause(&path);
            match migration::migrate_existing(&mut connection)
                .map_err(SavedDevicesError::from_storage)?
            {
                migration::ExistingMigration::Newer => Err(SavedDevicesError::UnmigratedSchema),
                migration::ExistingMigration::Current | migration::ExistingMigration::Migrated => {
                    Ok(())
                }
            }
        })
        .await
    }

    /// Changes the model and demonstration flag of the record at `target`.
    ///
    /// The record must name the same address and the record must already exist; a missing record or a record of
    /// another address changes nothing. A missing database is `NotFound`, and an existing database without the
    /// current schema is `UnmigratedSchema`.
    pub async fn update(
        &self,
        target: MacAddr6,
        paired_device: PairedDevice,
    ) -> Result<(), SavedDevicesError> {
        if paired_device.mac_address != target {
            return Err(SavedDevicesError::TargetMismatch);
        }
        let path = self.path.clone();
        blocking(move || {
            write_current_schema(&path, |connection| {
                paired_device::update(connection, paired_device)
                    .map_err(SavedDevicesError::from_storage)
            })
        })
        .await
    }

    /// Removes the saved record of an address.
    ///
    /// Only the `paired_device` row is removed: profiles and quick presets are keyed by model and stay. A missing
    /// record or database is `NotFound`, and an existing database without the current schema is
    /// `UnmigratedSchema`; none of them changes anything.
    pub async fn remove(&self, mac_address: MacAddr6) -> Result<(), SavedDevicesError> {
        let path = self.path.clone();
        blocking(move || {
            write_current_schema(&path, |connection| {
                paired_device::delete_existing(connection, mac_address)
                    .map_err(SavedDevicesError::from_storage)
            })
        })
        .await
    }
}

async fn blocking<T, F>(operation: F) -> Result<T, SavedDevicesError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, SavedDevicesError> + Send + 'static,
{
    tokio::task::spawn_blocking(operation)
        .await
        .map_err(|_| SavedDevicesError::TaskFailed)?
}

fn read_flags() -> OpenFlags {
    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX
}

fn write_flags() -> OpenFlags {
    OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX
}

fn is_cannot_open(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(code, _) if code.code == rusqlite::ErrorCode::CannotOpen
    )
}

/// Opens an existing database connection without creating, migrating or checking its schema.
///
/// The open flags never create a file. A `SQLITE_CANTOPEN` error is absence when the file is gone, closing the
/// gap between an existence check and the open; an existing but unopenable path is still a storage error.
fn open_existing_connection(
    path: &Path,
    flags: OpenFlags,
) -> Result<Option<Connection>, SavedDevicesError> {
    let connection = match Connection::open_with_flags(path, flags) {
        Ok(connection) => connection,
        Err(error) if is_cannot_open(&error) => {
            if path.try_exists().map_err(SavedDevicesError::from_storage)? {
                return Err(SavedDevicesError::from_storage(error));
            }
            return Ok(None);
        }
        Err(error) => return Err(SavedDevicesError::from_storage(error)),
    };
    migration::enable_foreign_keys(&connection);
    Ok(Some(connection))
}

/// Opens an existing database for reading without creating, migrating or writing it.
///
/// A missing file is `None`. An existing file that does not have exactly the current schema is
/// `UnmigratedSchema` and is left untouched. The check and the caller's query are separate statements, so a
/// schema change committed between them is not covered by the check; the connection does not write either way.
fn open_existing(path: &Path, flags: OpenFlags) -> Result<Option<Connection>, SavedDevicesError> {
    let Some(connection) = open_existing_connection(path, flags)? else {
        return Ok(None);
    };
    if !migration::is_current_schema(&connection).map_err(SavedDevicesError::from_storage)? {
        return Err(SavedDevicesError::UnmigratedSchema);
    }
    Ok(Some(connection))
}

/// Opens or creates the database connection for a write without migrating its schema.
///
/// The directory and file are created when missing. The schema is checked and, only when older, migrated in the
/// same exclusive transaction that writes the record, so the check cannot go stale before the write.
fn open_or_create(path: &Path) -> Result<Connection, SavedDevicesError> {
    let existed = path.try_exists().map_err(SavedDevicesError::from_storage)?;
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(SavedDevicesError::from_storage)?;
    }
    let connection = if existed {
        match Connection::open_with_flags(path, write_flags()) {
            Ok(connection) => connection,
            Err(error) if is_cannot_open(&error) => {
                if path.try_exists().map_err(SavedDevicesError::from_storage)? {
                    return Err(SavedDevicesError::from_storage(error));
                }
                Connection::open(path).map_err(SavedDevicesError::from_storage)?
            }
            Err(error) => return Err(SavedDevicesError::from_storage(error)),
        }
    } else {
        Connection::open(path).map_err(SavedDevicesError::from_storage)?
    };
    migration::enable_foreign_keys(&connection);
    Ok(connection)
}

/// Changes an existing record in one immediate transaction that first confirms the exact current schema.
///
/// A missing database is `NotFound`. The write lock is held before the schema version is read, so a concurrent
/// writer cannot commit a different schema between the check and the change. A database that is not exactly
/// current is rolled back as `UnmigratedSchema` and left untouched.
fn write_current_schema<T>(
    path: &Path,
    write: impl FnOnce(&Connection) -> Result<T, SavedDevicesError>,
) -> Result<T, SavedDevicesError> {
    let Some(mut connection) = open_existing_connection(path, write_flags())? else {
        return Err(SavedDevicesError::NotFound);
    };
    test_point::pause(path);
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(SavedDevicesError::from_storage)?;
    if !migration::is_current_schema(&tx).map_err(SavedDevicesError::from_storage)? {
        tx.rollback().map_err(SavedDevicesError::from_storage)?;
        return Err(SavedDevicesError::UnmigratedSchema);
    }
    let value = write(&tx)?;
    tx.commit().map_err(SavedDevicesError::from_storage)?;
    Ok(value)
}

/// A test-only synchronization point between a store operation and its test.
///
/// In non-test builds this is a no-op. In unit tests a gate registered for a database path pauses the operation
/// just before it starts its write transaction, so a test can arrange a concurrent writer without a sleep. The
/// production code calls it unconditionally, and it only acts when the test registered that exact path.
#[cfg(not(test))]
mod test_point {
    use std::path::Path;

    pub fn pause(_path: &Path) {}
}

#[cfg(test)]
mod test_point {
    use std::{
        collections::HashMap,
        path::{Path, PathBuf},
        sync::{Arc, Condvar, Mutex, OnceLock},
        time::Duration,
    };

    use tokio::sync::oneshot;

    const TEST_POINT_TIMEOUT: Duration = Duration::from_secs(10);

    struct Slot {
        entered: Mutex<Option<oneshot::Sender<()>>>,
        released: Mutex<bool>,
        release: Condvar,
    }

    fn slots() -> &'static Mutex<HashMap<PathBuf, Arc<Slot>>> {
        static SLOTS: OnceLock<Mutex<HashMap<PathBuf, Arc<Slot>>>> = OnceLock::new();
        SLOTS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    fn release_slot(slot: &Slot) {
        *slot.released.lock().expect("test point release lock") = true;
        slot.release.notify_all();
    }

    pub struct Gate {
        path: PathBuf,
        slot: Arc<Slot>,
        entered: oneshot::Receiver<()>,
    }

    impl Gate {
        pub async fn entered(&mut self) {
            self.entered_within(TEST_POINT_TIMEOUT).await;
        }

        pub async fn entered_within(&mut self, timeout: Duration) {
            match tokio::time::timeout(timeout, &mut self.entered).await {
                Ok(Ok(())) => {}
                Ok(Err(_)) => {
                    panic!(
                        "the operation dropped its test point sender without reaching the test point"
                    )
                }
                Err(_) => panic!(
                    "the operation did not reach its transaction-boundary test point within {timeout:?}; it may have failed or blocked before the test point"
                ),
            }
        }

        pub fn release(&self) {
            release_slot(&self.slot);
        }
    }

    impl Drop for Gate {
        fn drop(&mut self) {
            release_slot(&self.slot);
            slots()
                .lock()
                .expect("test point map lock")
                .remove(&self.path);
        }
    }

    pub fn pause_at(path: &Path) -> Gate {
        let (sender, entered) = oneshot::channel();
        let slot = Arc::new(Slot {
            entered: Mutex::new(Some(sender)),
            released: Mutex::new(false),
            release: Condvar::new(),
        });
        slots()
            .lock()
            .expect("test point map lock")
            .insert(path.to_path_buf(), slot.clone());
        Gate {
            path: path.to_path_buf(),
            slot,
            entered,
        }
    }

    pub fn pause(path: &Path) {
        let Some(slot) = slots()
            .lock()
            .expect("test point map lock")
            .get(path)
            .cloned()
        else {
            return;
        };
        if let Some(sender) = slot.entered.lock().expect("test point entered lock").take() {
            let _ = sender.send(());
        }
        let mut released = slot.released.lock().expect("test point release lock");
        while !*released {
            released = slot
                .release
                .wait(released)
                .expect("test point release wait");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsString,
        fmt, fs,
        path::{Path, PathBuf},
        sync::{Arc, Mutex, OnceLock},
        time::Duration,
    };

    use macaddr::MacAddr6;
    use openscl4_profiles::ProfileStore;
    use rusqlite::{Connection, params};

    use crate::{
        DeviceModel,
        storage::{
            OpenSCQ30Database, PairedDevice, ProfileMigrationOutcome, SavedDevicesError,
            SavedDevicesStore, migrate_legacy_profiles,
        },
    };

    use super::{super::migration, test_point};

    const REAL_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x10, 0x01];
    const DEMO_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x10, 0x02];
    const NEIGHBOR_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x10, 0x03];
    const MISSING_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x10, 0x09];
    const ABSENT_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x10, 0x0B];
    const MARKER_MAC: [u8; 6] = [0x02, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE];
    const UNKNOWN_MAC: [u8; 6] = [0x02, 0x00, 0x00, 0x00, 0x10, 0x0A];

    const PROFILE: &str = "Road trip";
    const PRESET: &str = "Work";
    const PRESET_FIELDS: &str = r#"[
    {"settingId":"ambientSoundMode","value":{"type":"string","value":"normal"},"isEnabled":true},
    {"settingId":"volumeAdjustments","value":{"type":"i16Vec","value":[-120,0,135]},"isEnabled":true}
]"#;

    fn device(mac: [u8; 6], model: DeviceModel, is_demo: bool) -> PairedDevice {
        PairedDevice {
            mac_address: MacAddr6::from(mac),
            model,
            is_demo,
        }
    }

    fn real_record() -> PairedDevice {
        device(REAL_MAC, DeviceModel::SoundcoreA3954, false)
    }

    fn demo_record() -> PairedDevice {
        device(DEMO_MAC, DeviceModel::SoundcoreA3062, true)
    }

    fn neighbor_record() -> PairedDevice {
        device(NEIGHBOR_MAC, DeviceModel::SoundcoreA3004, false)
    }

    /// Builds the 1.x-shaped schema with saved devices, profiles and a quick preset.
    ///
    /// The repository keeps no independent dump of a released 1.x database, so this fixture applies the current
    /// migrations and marks the result as version 1.
    fn legacy_fixture(path: &Path) {
        let mut connection = Connection::open(path).expect("open the legacy database");
        migration::migrate(&mut connection, migration::MIGRATIONS).expect("create the 1.x schema");
        connection
            .execute_batch("PRAGMA user_version = 1;")
            .expect("mark the legacy schema version");
        for record in [real_record(), demo_record(), neighbor_record()] {
            connection
                .execute(
                    "INSERT INTO paired_device (mac_address, model, is_demo) VALUES (?1, ?2, ?3)",
                    params![
                        record.mac_address.to_string(),
                        <DeviceModel as Into<&'static str>>::into(record.model),
                        record.is_demo,
                    ],
                )
                .expect("insert a legacy saved device");
        }
        connection
            .execute(
                "INSERT INTO equalizer_profile (device_model, name, volume_adjustments) VALUES (?1, ?2, ?3)",
                ("SoundcoreA3954", PROFILE, "[-120,0,134,0,0,0,0,0,0,0]"),
            )
            .expect("insert a legacy equalizer profile");
        connection
            .execute(
                "INSERT INTO equalizer_profile (device_model, name, volume_adjustments) VALUES (?1, ?2, ?3)",
                ("SoundcoreA3062", PROFILE, "[0,25]"),
            )
            .expect("insert a second legacy equalizer profile");
        connection
            .execute(
                "INSERT INTO quick_preset (device_model, name, fields) VALUES (?1, ?2, jsonb(?3))",
                ("SoundcoreA3954", PRESET, PRESET_FIELDS),
            )
            .expect("insert a legacy quick preset");
    }

    fn version_zero_fixture(path: &Path) {
        let connection = Connection::open(path).expect("open a database at version zero");
        connection
            .execute_batch(
                "CREATE TABLE synthetic_marker (value TEXT);
                 INSERT INTO synthetic_marker (value) VALUES ('synthetic');",
            )
            .expect("write a schema at version zero");
    }

    /// Builds a version-zero database whose `quick_preset` table conflicts with `0.sql`.
    ///
    /// The migration creates `paired_device` and its index before it reaches the conflicting
    /// `CREATE TABLE quick_preset`, so a rollback must remove those already-created objects too.
    fn conflicting_version_zero_fixture(path: &Path) {
        let connection = Connection::open(path).expect("open the conflicting database");
        connection
            .execute_batch(
                "CREATE TABLE quick_preset (name TEXT);
                 INSERT INTO quick_preset (name) VALUES ('synthetic-existing-preset');
                 CREATE TABLE synthetic_marker (value TEXT);
                 INSERT INTO synthetic_marker (value) VALUES ('synthetic');",
            )
            .expect("write a conflicting schema at version zero");
    }

    fn profile_rows(path: &Path) -> Vec<(String, String, String)> {
        let connection = Connection::open(path).expect("open the database");
        let mut statement = connection
            .prepare(
                "SELECT device_model, name, volume_adjustments FROM equalizer_profile ORDER BY device_model, name",
            )
            .expect("prepare the profile query");
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("query the profile rows")
            .collect::<Result<Vec<_>, _>>()
            .expect("read the profile rows")
    }

    fn preset_rows(path: &Path) -> Vec<(String, String, String)> {
        let connection = Connection::open(path).expect("open the database");
        let mut statement = connection
            .prepare("SELECT device_model, name, json(fields) FROM quick_preset ORDER BY device_model, name")
            .expect("prepare the preset query");
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .expect("query the preset rows")
            .collect::<Result<Vec<_>, _>>()
            .expect("read the preset rows")
    }

    struct ReadOnlyFile {
        path: PathBuf,
        original: fs::Permissions,
    }

    impl ReadOnlyFile {
        fn new(path: &Path) -> Self {
            let original = fs::metadata(path).expect("read permissions").permissions();
            let mut permissions = original.clone();
            permissions.set_readonly(true);
            fs::set_permissions(path, permissions).expect("set read-only permissions");
            Self {
                path: path.to_path_buf(),
                original,
            }
        }
    }

    impl Drop for ReadOnlyFile {
        fn drop(&mut self) {
            let _ = fs::set_permissions(&self.path, self.original.clone());
        }
    }

    fn directory_names(path: &Path) -> Vec<OsString> {
        let mut names: Vec<OsString> = fs::read_dir(path)
            .expect("read the directory")
            .map(|entry| entry.expect("read an entry").file_name())
            .collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn isolated_1_x_copy_reads_edits_reopens_and_deletes_with_schema_consequences() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let source = directory.path().join("source.sqlite");
        let isolated = directory.path().join("isolated.sqlite");
        legacy_fixture(&source);
        let source_bytes = fs::read(&source).expect("read the source");
        fs::copy(&source, &isolated).expect("copy the isolated database");

        let store = SavedDevicesStore::new(&isolated);
        let listed = store.list().await.expect("list the copied records");
        assert_eq!(listed.len(), 3);
        assert!(listed.contains(&real_record()));
        assert!(listed.contains(&demo_record()));
        assert!(listed.contains(&neighbor_record()));
        let legacy = OpenSCQ30Database::new_file(isolated.clone())
            .await
            .expect("open the legacy API over the same isolated copy");
        assert_eq!(
            legacy.fetch_all_paired_devices().await.unwrap(),
            listed,
            "both APIs read the same order over one schema"
        );
        drop(legacy);
        assert_eq!(
            store.get(real_record().mac_address).await.unwrap(),
            Some(real_record())
        );
        assert_eq!(
            store.get(demo_record().mac_address).await.unwrap(),
            Some(demo_record())
        );
        assert_eq!(store.get(MISSING_MAC.into()).await.unwrap(), None);

        let changed = PairedDevice {
            model: DeviceModel::SoundcoreA3955,
            is_demo: true,
            ..real_record()
        };
        store
            .update(real_record().mac_address, changed)
            .await
            .expect("change one saved record");

        let reopened = SavedDevicesStore::new(&isolated);
        assert_eq!(
            reopened.get(real_record().mac_address).await.unwrap(),
            Some(changed)
        );
        assert_eq!(
            reopened.get(neighbor_record().mac_address).await.unwrap(),
            Some(neighbor_record()),
            "the neighboring device stays as it was"
        );
        assert_eq!(
            reopened.get(demo_record().mac_address).await.unwrap(),
            Some(demo_record())
        );

        reopened
            .remove(demo_record().mac_address)
            .await
            .expect("remove the chosen record");
        let after_delete = reopened.list().await.expect("list after deletion");
        assert_eq!(after_delete.len(), 2);
        assert!(after_delete.contains(&changed));
        assert!(after_delete.contains(&neighbor_record()));
        assert!(!after_delete.contains(&demo_record()));
        assert_eq!(reopened.get(demo_record().mac_address).await.unwrap(), None);

        let connection = Connection::open(&isolated).expect("open the database");
        let paired_count: i64 = connection
            .query_row("SELECT count(*) FROM paired_device", [], |row| row.get(0))
            .unwrap();
        assert_eq!(paired_count, 2);
        let profile_count: i64 = connection
            .query_row("SELECT count(*) FROM equalizer_profile", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            profile_count, 2,
            "removing a saved device leaves the equalizer profiles keyed by model"
        );
        let preset_count: i64 = connection
            .query_row("SELECT count(*) FROM quick_preset", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            preset_count, 1,
            "removing a saved device leaves the quick presets keyed by model"
        );
        drop(connection);

        assert_eq!(
            directory_names(directory.path()),
            vec![
                OsString::from("isolated.sqlite"),
                OsString::from("source.sqlite")
            ],
            "the contract uses one schema without creating a second database"
        );
        assert_eq!(
            fs::read(&source).expect("read the source again"),
            source_bytes,
            "the isolated copy leaves its source untouched"
        );
    }

    #[tokio::test]
    async fn legacy_api_and_new_store_share_one_schema_both_ways() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("database.sqlite");
        let store = SavedDevicesStore::new(&path);
        let first = real_record();
        let second = demo_record();

        store.add(first).await.expect("add through the new store");
        let legacy = OpenSCQ30Database::new_file(path.clone())
            .await
            .expect("open the legacy database over the same file");
        assert_eq!(
            legacy.fetch_all_paired_devices().await.unwrap(),
            vec![first]
        );

        legacy.upsert_paired_device(second).await.unwrap();
        assert_eq!(store.get(second.mac_address).await.unwrap(), Some(second));

        let changed_first = PairedDevice {
            model: DeviceModel::SoundcoreA3955,
            ..first
        };
        legacy.upsert_paired_device(changed_first).await.unwrap();
        assert_eq!(
            store.get(first.mac_address).await.unwrap(),
            Some(changed_first),
            "the new store reads a legacy write"
        );

        let replaced_second = PairedDevice {
            model: DeviceModel::SoundcoreA3004,
            is_demo: false,
            ..second
        };
        store
            .add(replaced_second)
            .await
            .expect("add replaces an existing record as the legacy pair does");
        assert_eq!(
            legacy
                .fetch_paired_device(second.mac_address)
                .await
                .unwrap(),
            Some(replaced_second)
        );
        assert_eq!(
            legacy.fetch_paired_device(first.mac_address).await.unwrap(),
            Some(changed_first)
        );

        let updated_second = PairedDevice {
            model: DeviceModel::SoundcoreA3957,
            is_demo: true,
            ..second
        };
        store
            .update(second.mac_address, updated_second)
            .await
            .expect("update through the new store");
        assert_eq!(
            legacy
                .fetch_paired_device(second.mac_address)
                .await
                .unwrap(),
            Some(updated_second),
            "the legacy API reads a new-store write"
        );

        store
            .remove(first.mac_address)
            .await
            .expect("remove one record");
        assert_eq!(
            legacy.fetch_paired_device(first.mac_address).await.unwrap(),
            None
        );
        assert_eq!(
            legacy.fetch_all_paired_devices().await.unwrap(),
            vec![updated_second]
        );

        legacy
            .delete_paired_device(second.mac_address)
            .await
            .unwrap();
        assert!(store.list().await.unwrap().is_empty());
        drop(legacy);

        assert_eq!(
            directory_names(directory.path()),
            vec![OsString::from("database.sqlite")],
            "both APIs use the same SQLite database"
        );
    }

    #[tokio::test]
    async fn reading_an_existing_unmigrated_database_does_not_write_it() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let empty_path = directory.path().join("empty.sqlite");
        fs::write(&empty_path, []).expect("create an empty database file");
        let version_zero_path = directory.path().join("version-zero.sqlite");
        version_zero_fixture(&version_zero_path);

        for (label, path) in [("empty", &empty_path), ("version zero", &version_zero_path)] {
            let store = SavedDevicesStore::new(path);
            let before = fs::read(path).expect("read the unmigrated database");
            let listed = store.list().await;
            let fetched = store.get(REAL_MAC.into()).await;
            let updated = store.update(REAL_MAC.into(), real_record()).await;
            let removed = store.remove(REAL_MAC.into()).await;
            assert_eq!(
                fs::read(path).expect("read the unmigrated database after reading it"),
                before,
                "{label}: reading does not write the database"
            );
            assert!(
                matches!(listed, Err(SavedDevicesError::UnmigratedSchema)),
                "{label}: listing an unmigrated database is refused"
            );
            assert!(
                matches!(fetched, Err(SavedDevicesError::UnmigratedSchema)),
                "{label}: getting from an unmigrated database is refused"
            );
            assert!(
                matches!(updated, Err(SavedDevicesError::UnmigratedSchema)),
                "{label}: updating an unmigrated database is refused"
            );
            assert!(
                matches!(removed, Err(SavedDevicesError::UnmigratedSchema)),
                "{label}: removing from an unmigrated database is refused"
            );
            let connection = Connection::open(path).expect("open the unmigrated database");
            let version: u32 = connection
                .query_row("SELECT user_version FROM pragma_user_version", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(version, 0, "{label}: the schema version stays untouched");
        }

        let empty_store = SavedDevicesStore::new(&empty_path);
        empty_store
            .add(real_record())
            .await
            .expect("the first add migrates an existing empty file");
        assert_eq!(empty_store.list().await.unwrap(), vec![real_record()]);
        let version: u32 = Connection::open(&empty_path)
            .unwrap()
            .query_row("SELECT user_version FROM pragma_user_version", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(version, 1);

        let zero_store = SavedDevicesStore::new(&version_zero_path);
        zero_store
            .add(real_record())
            .await
            .expect("the first add migrates an existing version-zero database");
        assert_eq!(zero_store.list().await.unwrap(), vec![real_record()]);
        let connection = Connection::open(&version_zero_path).unwrap();
        let marker: String = connection
            .query_row("SELECT value FROM synthetic_marker", [], |row| row.get(0))
            .unwrap();
        assert_eq!(marker, "synthetic", "migration keeps unrelated data");
    }

    #[tokio::test]
    async fn initialize_migrates_existing_older_databases_without_creating_a_missing_one() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let missing_path = directory.path().join("absent").join("database.sqlite");
        let missing = SavedDevicesStore::new(&missing_path);
        assert!(matches!(
            missing.initialize().await,
            Err(SavedDevicesError::MissingDatabase)
        ));
        assert!(
            !missing_path.exists(),
            "initialize does not create a missing database"
        );
        assert!(
            !missing_path.parent().expect("a parent").exists(),
            "initialize does not create a missing database directory"
        );

        let empty_path = directory.path().join("empty.sqlite");
        fs::write(&empty_path, []).expect("create an empty database file");
        let empty_store = SavedDevicesStore::new(&empty_path);
        empty_store
            .initialize()
            .await
            .expect("initialize migrates an existing empty file");
        assert!(
            empty_store.list().await.unwrap().is_empty(),
            "migration adds no device record"
        );
        let version: u32 = Connection::open(&empty_path)
            .unwrap()
            .query_row("SELECT user_version FROM pragma_user_version", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(version, 1);

        let version_zero_path = directory.path().join("version-zero.sqlite");
        version_zero_fixture(&version_zero_path);
        let zero_store = SavedDevicesStore::new(&version_zero_path);
        zero_store
            .initialize()
            .await
            .expect("initialize migrates an existing version-zero database");
        assert!(zero_store.list().await.unwrap().is_empty());
        let connection = Connection::open(&version_zero_path).unwrap();
        let marker: String = connection
            .query_row("SELECT value FROM synthetic_marker", [], |row| row.get(0))
            .unwrap();
        assert_eq!(marker, "synthetic", "migration keeps unrelated data");

        let current_path = directory.path().join("current.sqlite");
        legacy_fixture(&current_path);
        let before = fs::read(&current_path).expect("read the current database");
        let current_store = SavedDevicesStore::new(&current_path);
        current_store
            .initialize()
            .await
            .expect("initialize accepts an already current database");
        assert_eq!(current_store.list().await.unwrap().len(), 3);
        assert_eq!(
            fs::read(&current_path).expect("read the current database after initialize"),
            before,
            "initialize does not rewrite an already current database"
        );
    }

    #[tokio::test]
    async fn a_failed_migration_rolls_back_every_statement_and_keeps_the_original_database() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let source = directory.path().join("conflicting-source.sqlite");
        conflicting_version_zero_fixture(&source);
        let original = fs::read(&source).expect("read the conflicting source");

        for operation in ["add", "initialize"] {
            let path = directory.path().join(format!("{operation}.sqlite"));
            fs::copy(&source, &path).expect("copy the conflicting database");
            let store = SavedDevicesStore::new(&path);
            let result = match operation {
                "add" => store.add(real_record()).await,
                _ => store.initialize().await,
            };
            assert!(
                matches!(result, Err(SavedDevicesError::Storage(_))),
                "{operation} maps the failed migration to Storage"
            );
            assert_eq!(
                fs::read(&path).expect("read the database after the failed migration"),
                original,
                "{operation} rolls the failed migration back byte for byte"
            );
            let connection =
                Connection::open(&path).expect("open the database after the failed migration");
            let version: u32 = connection
                .query_row("SELECT user_version FROM pragma_user_version", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(version, 0, "{operation} keeps the schema version at zero");
            let paired_tables: i64 = connection
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'paired_device'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(
                paired_tables, 0,
                "{operation} rolls back the tables created before the failure"
            );
            let preset: String = connection
                .query_row("SELECT name FROM quick_preset", [], |row| row.get(0))
                .unwrap();
            assert_eq!(
                preset, "synthetic-existing-preset",
                "{operation} keeps the conflicting rows"
            );
            let marker: String = connection
                .query_row("SELECT value FROM synthetic_marker", [], |row| row.get(0))
                .unwrap();
            assert_eq!(marker, "synthetic", "{operation} keeps the unrelated rows");
        }
    }

    #[tokio::test]
    async fn future_schema_version_is_refused_without_writing() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("future.sqlite");
        legacy_fixture(&path);
        {
            let connection = Connection::open(&path).expect("open the future database");
            connection
                .execute_batch("PRAGMA user_version = 2;")
                .expect("mark a future schema version");
        }
        let before = fs::read(&path).expect("read the future database");
        let store = SavedDevicesStore::new(&path);
        let listed = store.list().await;
        let fetched = store.get(REAL_MAC.into()).await;
        let updated = store.update(REAL_MAC.into(), real_record()).await;
        let removed = store.remove(REAL_MAC.into()).await;
        let initialized = store.initialize().await;
        let added = store.add(real_record()).await;
        assert_eq!(
            fs::read(&path).expect("read the future database after store operations"),
            before,
            "store operations do not write a future database"
        );
        assert!(matches!(listed, Err(SavedDevicesError::UnmigratedSchema)));
        assert!(matches!(fetched, Err(SavedDevicesError::UnmigratedSchema)));
        assert!(matches!(updated, Err(SavedDevicesError::UnmigratedSchema)));
        assert!(matches!(removed, Err(SavedDevicesError::UnmigratedSchema)));
        assert!(matches!(
            initialized,
            Err(SavedDevicesError::UnmigratedSchema)
        ));
        assert!(
            matches!(added, Err(SavedDevicesError::UnmigratedSchema)),
            "add must refuse a future schema without writing"
        );
    }

    #[tokio::test]
    async fn initialize_refuses_a_future_schema_written_by_a_concurrent_writer() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("concurrent.sqlite");
        version_zero_fixture(&path);
        let writer = Connection::open(&path).expect("open the writer database");
        writer
            .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2;")
            .expect("hold a write transaction with a future schema version");
        let mut gate = test_point::pause_at(&path);
        let store = SavedDevicesStore::new(&path);
        let task = tokio::spawn(async move { store.initialize().await });
        gate.entered().await;
        writer.execute_batch("COMMIT;").expect("commit the writer");
        drop(writer);
        gate.release();
        drop(gate);
        let result = task.await.expect("initialize task");
        assert!(
            matches!(result, Err(SavedDevicesError::UnmigratedSchema)),
            "initialize must refuse the committed future schema instead of returning Ok"
        );
        let connection = Connection::open(&path).expect("open the database after initialize");
        let version: u32 = connection
            .query_row("SELECT user_version FROM pragma_user_version", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            version, 2,
            "initialize does not change the future schema version"
        );
        let paired_tables: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'paired_device'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            paired_tables, 0,
            "initialize does not create the schema over a future database"
        );
    }

    #[tokio::test]
    async fn add_refuses_a_future_schema_committed_by_a_waiting_writer_without_writing() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let control_path = directory.path().join("control.sqlite");
        let path = directory.path().join("waited.sqlite");
        version_zero_fixture(&control_path);
        fs::copy(&control_path, &path).expect("copy the version-zero database");

        let control_writer = Connection::open(&control_path).expect("open the control writer");
        control_writer
            .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2; COMMIT;")
            .expect("commit the future schema without a waiting operation");

        let writer = Connection::open(&path).expect("open the writer database");
        writer
            .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2;")
            .expect("hold a write transaction with a future schema version");
        let mut gate = test_point::pause_at(&path);
        let store = SavedDevicesStore::new(&path);
        let task = tokio::spawn(async move { store.add(real_record()).await });
        gate.entered().await;
        writer.execute_batch("COMMIT;").expect("commit the writer");
        drop(writer);
        gate.release();
        drop(gate);
        let result = task.await.expect("add task");

        assert!(
            matches!(result, Err(SavedDevicesError::UnmigratedSchema)),
            "add must refuse the future schema committed while it waited"
        );
        assert_eq!(
            fs::read(&path).expect("read the refused database"),
            fs::read(&control_path).expect("read the control database"),
            "add leaves the database byte-for-byte as the committed writer left it"
        );
        let connection = Connection::open(&path).expect("open the refused database");
        let paired_tables: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'paired_device'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            paired_tables, 0,
            "add does not create the schema over a future database"
        );
        let marker: String = connection
            .query_row("SELECT value FROM synthetic_marker", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            marker, "synthetic",
            "add keeps the existing version-zero data"
        );
    }

    #[tokio::test]
    async fn update_refuses_a_future_schema_committed_by_a_waiting_writer_without_writing() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let control_path = directory.path().join("control.sqlite");
        let path = directory.path().join("waited.sqlite");
        legacy_fixture(&control_path);
        fs::copy(&control_path, &path).expect("copy the current database");

        let control_writer = Connection::open(&control_path).expect("open the control writer");
        control_writer
            .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2; COMMIT;")
            .expect("commit the future schema without a waiting operation");

        let writer = Connection::open(&path).expect("open the writer database");
        writer
            .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2;")
            .expect("hold a write transaction with a future schema version");
        let mut gate = test_point::pause_at(&path);
        let store = SavedDevicesStore::new(&path);
        let changed = PairedDevice {
            model: DeviceModel::SoundcoreA3955,
            is_demo: true,
            ..real_record()
        };
        let task =
            tokio::spawn(async move { store.update(real_record().mac_address, changed).await });
        gate.entered().await;
        writer.execute_batch("COMMIT;").expect("commit the writer");
        drop(writer);
        gate.release();
        drop(gate);
        let result = task.await.expect("update task");

        assert!(
            matches!(result, Err(SavedDevicesError::UnmigratedSchema)),
            "update must refuse the future schema committed while it waited"
        );
        assert_eq!(
            fs::read(&path).expect("read the refused database"),
            fs::read(&control_path).expect("read the control database"),
            "update leaves the database byte-for-byte as the committed writer left it"
        );
        let connection = Connection::open(&path).expect("open the refused database");
        let model: String = connection
            .query_row(
                "SELECT model FROM paired_device WHERE mac_address = ?1",
                [real_record().mac_address.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            model,
            <DeviceModel as Into<&'static str>>::into(DeviceModel::SoundcoreA3954),
            "update leaves the record unchanged"
        );
    }

    #[tokio::test]
    async fn remove_refuses_a_future_schema_committed_by_a_waiting_writer_without_writing() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let control_path = directory.path().join("control.sqlite");
        let path = directory.path().join("waited.sqlite");
        legacy_fixture(&control_path);
        fs::copy(&control_path, &path).expect("copy the current database");

        let control_writer = Connection::open(&control_path).expect("open the control writer");
        control_writer
            .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2; COMMIT;")
            .expect("commit the future schema without a waiting operation");

        let writer = Connection::open(&path).expect("open the writer database");
        writer
            .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2;")
            .expect("hold a write transaction with a future schema version");
        let mut gate = test_point::pause_at(&path);
        let store = SavedDevicesStore::new(&path);
        let task = tokio::spawn(async move { store.remove(demo_record().mac_address).await });
        gate.entered().await;
        writer.execute_batch("COMMIT;").expect("commit the writer");
        drop(writer);
        gate.release();
        drop(gate);
        let result = task.await.expect("remove task");

        assert!(
            matches!(result, Err(SavedDevicesError::UnmigratedSchema)),
            "remove must refuse the future schema committed while it waited"
        );
        assert_eq!(
            fs::read(&path).expect("read the refused database"),
            fs::read(&control_path).expect("read the control database"),
            "remove leaves the database byte-for-byte as the committed writer left it"
        );
        let connection = Connection::open(&path).expect("open the refused database");
        let kept: i64 = connection
            .query_row(
                "SELECT count(*) FROM paired_device WHERE mac_address = ?1",
                [demo_record().mac_address.to_string()],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1, "remove leaves the record in place");
    }

    #[tokio::test]
    async fn writes_work_again_after_a_waiting_future_writer_rolls_back() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("rolled-back.sqlite");
        legacy_fixture(&path);
        let store = SavedDevicesStore::new(&path);

        {
            let writer = Connection::open(&path).expect("open the writer database");
            writer
                .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2;")
                .expect("hold a write transaction with a future schema version");
            let mut gate = test_point::pause_at(&path);
            let changed = PairedDevice {
                model: DeviceModel::SoundcoreA3955,
                is_demo: true,
                ..real_record()
            };
            let task = tokio::spawn({
                let store = store.clone();
                async move { store.update(real_record().mac_address, changed).await }
            });
            gate.entered().await;
            writer
                .execute_batch("ROLLBACK;")
                .expect("roll the writer back");
            drop(writer);
            gate.release();
            drop(gate);
            task.await
                .expect("update task")
                .expect("update works after the writer rolls back");
            assert_eq!(
                store.get(real_record().mac_address).await.unwrap(),
                Some(changed)
            );
        }

        {
            let writer = Connection::open(&path).expect("open the writer database");
            writer
                .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2;")
                .expect("hold a write transaction with a future schema version");
            let mut gate = test_point::pause_at(&path);
            let task = tokio::spawn({
                let store = store.clone();
                async move { store.remove(demo_record().mac_address).await }
            });
            gate.entered().await;
            writer
                .execute_batch("ROLLBACK;")
                .expect("roll the writer back");
            drop(writer);
            gate.release();
            drop(gate);
            task.await
                .expect("remove task")
                .expect("remove works after the writer rolls back");
            assert_eq!(store.get(demo_record().mac_address).await.unwrap(), None);
        }

        {
            let writer = Connection::open(&path).expect("open the writer database");
            writer
                .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 2;")
                .expect("hold a write transaction with a future schema version");
            let mut gate = test_point::pause_at(&path);
            let added = device(MISSING_MAC, DeviceModel::SoundcoreA3954, false);
            let task = tokio::spawn({
                let store = store.clone();
                async move { store.add(added).await }
            });
            gate.entered().await;
            writer
                .execute_batch("ROLLBACK;")
                .expect("roll the writer back");
            drop(writer);
            gate.release();
            drop(gate);
            task.await
                .expect("add task")
                .expect("add works after the writer rolls back");
            assert_eq!(store.get(added.mac_address).await.unwrap(), Some(added));
        }

        let connection = Connection::open(&path).expect("open the database");
        let version: u32 = connection
            .query_row("SELECT user_version FROM pragma_user_version", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            version, 1,
            "the rolled-back future schema version is not applied"
        );
    }

    #[tokio::test]
    #[should_panic(expected = "did not reach its transaction-boundary test point within")]
    async fn a_missing_operation_times_out_with_an_explicit_test_point_error() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("missing-operation.sqlite");
        let mut gate = test_point::pause_at(&path);
        gate.entered_within(Duration::from_millis(20)).await;
    }

    #[tokio::test]
    async fn missing_record_storage_not_found_maps_to_saved_device_not_found() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("database.sqlite");
        legacy_fixture(&path);
        let store = SavedDevicesStore::new(&path);
        let removed = store.remove(MISSING_MAC.into()).await;
        let updated = store
            .update(
                MISSING_MAC.into(),
                device(MISSING_MAC, DeviceModel::SoundcoreA3954, false),
            )
            .await;
        assert!(
            matches!(removed, Err(SavedDevicesError::NotFound)),
            "removing a missing row maps storage NotFound to saved-device NotFound"
        );
        assert!(
            matches!(updated, Err(SavedDevicesError::NotFound)),
            "updating a missing row maps storage NotFound to saved-device NotFound"
        );
    }

    #[tokio::test]
    async fn reads_work_on_a_read_only_database_without_writing() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("readonly.sqlite");
        legacy_fixture(&path);
        let before = fs::read(&path).expect("read the read-only database");
        let guard = ReadOnlyFile::new(&path);
        let store = SavedDevicesStore::new(&path);
        assert_eq!(
            store.list().await.expect("list a read-only database").len(),
            3
        );
        assert_eq!(
            store.get(real_record().mac_address).await.unwrap(),
            Some(real_record())
        );
        assert_eq!(
            fs::read(&path).expect("read the read-only database again"),
            before,
            "reading does not write the read-only database"
        );
        drop(guard);
    }

    #[tokio::test]
    async fn missing_database_and_missing_records_keep_the_existing_read_behaviour() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let missing_path = directory.path().join("absent").join("database.sqlite");
        let absent = SavedDevicesStore::new(&missing_path);

        assert!(
            absent
                .list()
                .await
                .expect("list a missing database")
                .is_empty()
        );
        assert_eq!(absent.get(REAL_MAC.into()).await.unwrap(), None);
        assert!(matches!(
            absent.update(REAL_MAC.into(), real_record()).await,
            Err(SavedDevicesError::NotFound)
        ));
        assert!(matches!(
            absent.remove(REAL_MAC.into()).await,
            Err(SavedDevicesError::NotFound)
        ));
        assert!(
            !missing_path.exists(),
            "reading does not create the database"
        );
        assert!(
            !missing_path.parent().expect("a parent").exists(),
            "reading does not create the database directory"
        );

        let path = directory.path().join("database.sqlite");
        legacy_fixture(&path);
        let before = fs::read(&path).expect("read the database before reading it");
        let store = SavedDevicesStore::new(&path);
        assert_eq!(store.list().await.unwrap().len(), 3);
        assert_eq!(store.get(MISSING_MAC.into()).await.unwrap(), None);
        assert_eq!(
            fs::read(&path).expect("read the database after reading it"),
            before,
            "reading does not write the database"
        );

        let added = device(MISSING_MAC, DeviceModel::SoundcoreA3954, false);
        absent
            .add(added)
            .await
            .expect("the first add creates the database");
        assert!(missing_path.exists());
        assert_eq!(absent.get(added.mac_address).await.unwrap(), Some(added));
    }

    #[tokio::test]
    async fn keeps_profiles_presets_and_the_retained_snapshot_through_repeat_runs_and_errors() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let source = directory.path().join("database.sqlite");
        let backup = directory.path().join("legacy-profiles.sqlite");
        let destination = directory.path().join("profiles.json");
        legacy_fixture(&source);

        assert_eq!(
            migrate_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMigrationOutcome::Imported
        );
        let snapshot_bytes = fs::read(&backup).expect("read the retained snapshot");
        let migrated = ProfileStore::new(&destination).load().unwrap().unwrap();
        let profiles = profile_rows(&source);
        let presets = preset_rows(&source);

        let store = SavedDevicesStore::new(&source);
        let added = device(MISSING_MAC, DeviceModel::SoundcoreA3954, false);
        store.add(added).await.expect("add a record");
        let changed = PairedDevice {
            model: DeviceModel::SoundcoreA3955,
            is_demo: true,
            ..real_record()
        };
        store
            .update(real_record().mac_address, changed)
            .await
            .expect("update a record");
        assert!(matches!(
            store.update(real_record().mac_address, demo_record()).await,
            Err(SavedDevicesError::TargetMismatch)
        ));
        assert!(matches!(
            store
                .update(
                    ABSENT_MAC.into(),
                    device(ABSENT_MAC, DeviceModel::SoundcoreA3954, false)
                )
                .await,
            Err(SavedDevicesError::NotFound)
        ));
        store
            .remove(demo_record().mac_address)
            .await
            .expect("remove a record");

        assert_eq!(
            profile_rows(&source),
            profiles,
            "profiles stay as they were"
        );
        assert_eq!(
            preset_rows(&source),
            presets,
            "quick presets stay as they were"
        );
        assert_eq!(
            fs::read(&backup).expect("read the retained snapshot"),
            snapshot_bytes,
            "saved-device writes do not change the retained migration snapshot"
        );
        assert_eq!(
            ProfileStore::new(&destination).load().unwrap().unwrap(),
            migrated
        );

        assert_eq!(
            migrate_legacy_profiles(&source, &backup, &destination).unwrap(),
            ProfileMigrationOutcome::AlreadyActive,
            "a repeated migration run is idempotent"
        );
        assert_eq!(fs::read(&backup).unwrap(), snapshot_bytes);
        assert_eq!(
            ProfileStore::new(&destination).load().unwrap().unwrap(),
            migrated
        );
        assert_eq!(profile_rows(&source), profiles);
        assert_eq!(preset_rows(&source), presets);
        assert_eq!(store.get(added.mac_address).await.unwrap(), Some(added));

        let corrupt = directory.path().join("corrupt.sqlite");
        let corrupt_bytes = b"not a sqlite database: synthetic fixture".to_vec();
        fs::write(&corrupt, &corrupt_bytes).expect("write the corrupt database");
        let broken = SavedDevicesStore::new(&corrupt);
        assert!(matches!(
            broken.list().await,
            Err(SavedDevicesError::Storage(_))
        ));
        assert!(matches!(
            broken.get(REAL_MAC.into()).await,
            Err(SavedDevicesError::Storage(_))
        ));
        assert!(matches!(
            broken.remove(REAL_MAC.into()).await,
            Err(SavedDevicesError::Storage(_))
        ));
        assert!(matches!(
            broken.update(REAL_MAC.into(), real_record()).await,
            Err(SavedDevicesError::Storage(_))
        ));
        assert!(matches!(
            broken.add(real_record()).await,
            Err(SavedDevicesError::Storage(_))
        ));
        assert!(matches!(
            broken.initialize().await,
            Err(SavedDevicesError::Storage(_))
        ));
        assert_eq!(
            fs::read(&corrupt).expect("read the corrupt database"),
            corrupt_bytes,
            "a read or write failure does not rewrite the original file"
        );
        let connection = Connection::open(&source).expect("open the source database");
        connection
            .execute_batch(
                "CREATE TRIGGER synthetic_write_failure BEFORE DELETE ON paired_device
                 BEGIN SELECT RAISE(ABORT, 'synthetic write failure'); END;",
            )
            .expect("install a synthetic write failure");
        drop(connection);
        assert!(matches!(
            store.remove(real_record().mac_address).await,
            Err(SavedDevicesError::Storage(_))
        ));
        assert_eq!(
            store.list().await.unwrap().len(),
            3,
            "a failed write keeps every saved record"
        );
        assert_eq!(
            store.get(real_record().mac_address).await.unwrap(),
            Some(changed)
        );
        assert_eq!(profile_rows(&source), profiles);
        assert_eq!(preset_rows(&source), presets);
        assert_eq!(fs::read(&backup).unwrap(), snapshot_bytes);
    }

    #[tokio::test]
    async fn an_undecodable_row_is_skipped_and_left_in_place() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("database.sqlite");
        legacy_fixture(&path);
        let connection = Connection::open(&path).expect("open the database");
        connection
            .execute(
                "INSERT INTO paired_device (mac_address, model, is_demo) VALUES (?1, ?2, ?3)",
                params![
                    MacAddr6::from(UNKNOWN_MAC).to_string(),
                    "SoundcoreUnknown",
                    false
                ],
            )
            .expect("insert a row this build cannot decode");

        let store = SavedDevicesStore::new(&path);
        let listed = store.list().await.expect("list the readable records");
        assert_eq!(listed.len(), 3);
        assert!(
            !listed
                .iter()
                .any(|record| record.mac_address == MacAddr6::from(UNKNOWN_MAC))
        );
        assert_eq!(
            store.get(UNKNOWN_MAC.into()).await.unwrap(),
            None,
            "the legacy read skips a record it cannot decode"
        );
        let count: i64 = connection
            .query_row("SELECT count(*) FROM paired_device", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 4, "reading leaves the undecodable row in place");
    }

    #[tokio::test]
    async fn missing_records_and_target_substitution_leave_every_record_unchanged() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("database.sqlite");
        legacy_fixture(&path);
        let store = SavedDevicesStore::new(&path);
        let before = store.list().await.expect("list the records");

        assert!(matches!(
            store
                .update(
                    MISSING_MAC.into(),
                    device(MISSING_MAC, DeviceModel::SoundcoreA3954, false)
                )
                .await,
            Err(SavedDevicesError::NotFound)
        ));
        assert!(matches!(
            store.update(MISSING_MAC.into(), real_record()).await,
            Err(SavedDevicesError::TargetMismatch)
        ));
        assert!(matches!(
            store.update(real_record().mac_address, demo_record()).await,
            Err(SavedDevicesError::TargetMismatch)
        ));
        assert!(matches!(
            store.remove(MISSING_MAC.into()).await,
            Err(SavedDevicesError::NotFound)
        ));

        assert_eq!(
            store.list().await.unwrap(),
            before,
            "no record changed or appeared"
        );
        assert_eq!(
            store.get(real_record().mac_address).await.unwrap(),
            Some(real_record())
        );
        assert_eq!(
            store.get(demo_record().mac_address).await.unwrap(),
            Some(demo_record())
        );
    }

    #[derive(Clone)]
    struct CaptureLines(Arc<Mutex<Vec<String>>>);

    impl fmt::Debug for CaptureLines {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter
                .debug_struct("CaptureLines")
                .finish_non_exhaustive()
        }
    }

    impl tracing::field::Visit for CaptureLines {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
            self.0
                .lock()
                .expect("capture lock")
                .push(format!("{}={value:?}", field.name()));
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            self.0
                .lock()
                .expect("capture lock")
                .push(format!("{}={value}", field.name()));
        }
    }

    impl tracing::Subscriber for CaptureLines {
        fn enabled(&self, _metadata: &tracing::Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, attributes: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            self.0
                .lock()
                .expect("capture lock")
                .push(format!("span={}", attributes.metadata().name()));
            attributes.record(&mut self.clone());
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, values: &tracing::span::Record<'_>) {
            values.record(&mut self.clone());
        }

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            event.record(&mut self.clone());
        }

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
                let _ = tracing::subscriber::set_global_default(CaptureLines(lines.clone()));
                lines
            })
            .clone()
    }

    fn identifier_forms(marker: MacAddr6) -> Vec<String> {
        let colon = marker.to_string().to_lowercase();
        let bytes = marker.into_array();
        let decimal = bytes
            .iter()
            .map(u8::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let hex_array = format!(
            "[{}]",
            bytes
                .iter()
                .map(|byte| format!("0x{byte:02x}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        vec![
            colon.clone(),
            colon.replace(':', ""),
            colon.replace(':', "-"),
            colon.replace(':', " "),
            format!("{marker:?}").to_lowercase(),
            decimal,
            hex_array,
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

    fn assert_error_is_safe(error: &SavedDevicesError, marker: MacAddr6) {
        assert_no_identifier(&error.to_string(), marker);
        assert_no_identifier(&format!("{error:?}"), marker);
        let mut source = std::error::Error::source(error);
        while let Some(error) = source {
            assert_no_identifier(&error.to_string(), marker);
            assert_no_identifier(&format!("{error:?}"), marker);
            source = error.source();
        }
    }

    #[tokio::test]
    async fn errors_and_logs_name_no_raw_identifiers() {
        let logs = capture_logs();
        let marker = MacAddr6::from(MARKER_MAC);
        {
            let _guard = tracing::info_span!("capture_probe", marker = ?marker).entered();
        }
        let probe = logs.lock().expect("capture lock").join("\n");
        assert!(
            probe
                .to_lowercase()
                .contains(&format!("{marker:?}").to_lowercase()),
            "the capture observes recorded span fields: {probe:?}"
        );
        logs.lock().expect("capture lock").clear();

        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("database.sqlite");
        legacy_fixture(&path);
        let store = SavedDevicesStore::new(&path);
        let marker_record = device(MARKER_MAC, DeviceModel::SoundcoreA3954, false);

        store
            .add(marker_record)
            .await
            .expect("add a synthetic record");
        assert_eq!(store.get(marker).await.unwrap(), Some(marker_record));
        let legacy = OpenSCQ30Database::new_file(path.clone()).await.unwrap();
        assert_eq!(
            legacy.fetch_paired_device(marker).await.unwrap(),
            Some(marker_record),
            "the legacy API logs no raw address either"
        );
        drop(legacy);

        let mismatch = store
            .update(real_record().mac_address, marker_record)
            .await
            .expect_err("a changed target must be refused");
        assert_error_is_safe(&mismatch, marker);
        store
            .remove(marker)
            .await
            .expect("remove the synthetic record");
        let missing = store
            .remove(marker)
            .await
            .expect_err("a missing record is an error");
        assert_error_is_safe(&missing, marker);

        let corrupt = directory.path().join("corrupt.sqlite");
        fs::write(&corrupt, b"not a sqlite database: synthetic fixture")
            .expect("write the corrupt file");
        let storage = SavedDevicesStore::new(&corrupt)
            .list()
            .await
            .expect_err("a corrupt database is a storage error");
        assert_error_is_safe(&storage, marker);
        let storage_add = SavedDevicesStore::new(&corrupt)
            .add(marker_record)
            .await
            .expect_err("adding to a corrupt database is a storage error");
        assert_error_is_safe(&storage_add, marker);

        let undecodable = directory.path().join("undecodable.sqlite");
        legacy_fixture(&undecodable);
        {
            let connection = Connection::open(&undecodable).expect("open the undecodable database");
            connection
                .execute(
                    "INSERT INTO paired_device (mac_address, model, is_demo) VALUES (?1, ?2, ?3)",
                    params![marker.to_string(), "SoundcoreUnknown", false],
                )
                .expect("insert an undecodable marker row");
        }
        let undecodable_store = SavedDevicesStore::new(&undecodable);
        let listed = undecodable_store
            .list()
            .await
            .expect("list over an undecodable row");
        assert!(
            !listed.iter().any(|record| record.mac_address == marker),
            "the undecodable marker row is skipped"
        );
        assert_eq!(
            undecodable_store.get(marker).await.unwrap(),
            None,
            "the undecodable marker row is skipped by get as well"
        );

        let insert_failure = directory.path().join("insert-failure.sqlite");
        legacy_fixture(&insert_failure);
        {
            let connection =
                Connection::open(&insert_failure).expect("open the insert failure database");
            connection
                .execute_batch(
                    "CREATE TRIGGER synthetic_insert_failure BEFORE INSERT ON paired_device
                     BEGIN SELECT RAISE(ABORT, 'synthetic insert failure'); END;",
                )
                .expect("install a synthetic insert failure");
        }
        let insert_store = SavedDevicesStore::new(&insert_failure);
        let insert_error = insert_store
            .add(marker_record)
            .await
            .expect_err("a failed insert is a storage error");
        assert!(matches!(insert_error, SavedDevicesError::Storage(_)));
        assert_error_is_safe(&insert_error, marker);
        assert_eq!(insert_store.list().await.unwrap().len(), 3);
        assert_eq!(insert_store.get(marker).await.unwrap(), None);

        let update_failure = directory.path().join("update-failure.sqlite");
        legacy_fixture(&update_failure);
        let update_store = SavedDevicesStore::new(&update_failure);
        update_store
            .add(marker_record)
            .await
            .expect("seed the update failure record");
        {
            let connection =
                Connection::open(&update_failure).expect("open the update failure database");
            connection
                .execute_batch(
                    "CREATE TRIGGER synthetic_update_failure BEFORE UPDATE ON paired_device
                     BEGIN SELECT RAISE(ABORT, 'synthetic update failure'); END;",
                )
                .expect("install a synthetic update failure");
        }
        let updated_marker = PairedDevice {
            model: DeviceModel::SoundcoreA3955,
            is_demo: true,
            ..marker_record
        };
        let update_error = update_store
            .update(marker, updated_marker)
            .await
            .expect_err("a failed update is a storage error");
        assert!(matches!(update_error, SavedDevicesError::Storage(_)));
        assert_error_is_safe(&update_error, marker);
        assert_eq!(
            update_store.get(marker).await.unwrap(),
            Some(marker_record),
            "a failed update keeps the record"
        );

        let captured = logs.lock().expect("capture lock").join("\n");
        assert_no_identifier(&captured, marker);
    }
}
