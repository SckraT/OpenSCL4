//! Android's own application-data directory has one active saved-device database.
//! A publication marker travels inside the SQLite snapshot, so an interrupted
//! rename cannot leave two databases without knowing which is authoritative.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use rusqlite::{Connection, MAIN_DB, OpenFlags, OptionalExtension};
use tempfile::NamedTempFile;
use thiserror::Error;

use super::migration;

const ACTIVE: &str = "openscl4.sqlite";
const LEGACY: &str = "openscq30_lib.sqlite";
const PROFILE_BACKUP: &str = "legacy-profiles.sqlite";
const MARKER: &str = "openscl4_saved_devices_migration";
static SELECT_LOCK: Mutex<()> = Mutex::new(());

/// The selected file and whether it contains the retained 1.x profile source.
#[derive(Debug, PartialEq, Eq)]
pub struct AndroidDatabaseSelection {
    pub path: PathBuf,
    pub legacy_profiles: bool,
}

/// Safe, path-free failure causes for the Android recovery UI.
#[derive(Debug, Error)]
pub enum AndroidDatabaseError {
    #[error("multiple unconfirmed saved-device databases")]
    Ambiguous,
    #[error("invalid saved-device database schema or contents")]
    InvalidDatabase,
    #[error("saved-device database I/O failed")]
    Io(#[from] io::Error),
    #[error("saved-device database SQLite operation failed")]
    Sqlite(#[source] rusqlite::Error),
}

impl From<rusqlite::Error> for AndroidDatabaseError {
    fn from(error: rusqlite::Error) -> Self {
        use rusqlite::ErrorCode;
        if matches!(
            error.sqlite_error_code(),
            Some(
                ErrorCode::PermissionDenied
                    | ErrorCode::DatabaseBusy
                    | ErrorCode::DatabaseLocked
                    | ErrorCode::ReadOnly
                    | ErrorCode::SystemIoFailure
                    | ErrorCode::DiskFull
                    | ErrorCode::CannotOpen
                    | ErrorCode::FileLockingProtocolFailed
            )
        ) {
            Self::Io(io::Error::other(error))
        } else {
            Self::Sqlite(error)
        }
    }
}

/// Selects and, if necessary, publishes the active SQLite file before any consumer opens it.
/// The application owns this directory. A successful marker inside the destination is authoritative;
/// the previous database is never removed, overwritten or used for subsequent saved-device writes.
pub fn select_android_database(
    directory: &Path,
) -> Result<AndroidDatabaseSelection, AndroidDatabaseError> {
    let _guard = SELECT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    select(directory, || Ok(()))
}

fn regular_file(path: &Path) -> Result<bool, AndroidDatabaseError> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(AndroidDatabaseError::InvalidDatabase),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn read_only(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
}

fn has_saved_schema(connection: &Connection) -> rusqlite::Result<bool> {
    // Identify the supported SQLite storage by its own tables and columns, not by a filename alone.
    if !migration::is_current_schema(connection)? {
        return Ok(false);
    }
    let tables: i64 = connection.query_row("SELECT count(*) FROM pragma_table_list WHERE schema='main' AND type='table' AND strict=1 AND name IN ('paired_device','quick_preset','equalizer_profile')", [], |row| row.get(0))?;
    if tables != 3 {
        return Ok(false);
    }
    for query in [
        "SELECT mac_address, model, is_demo, created_at FROM paired_device LIMIT 0",
        "SELECT device_model, name, fields, created_at FROM quick_preset LIMIT 0",
        "SELECT device_model, name, volume_adjustments, created_at FROM equalizer_profile LIMIT 0",
    ] {
        if connection.prepare(query).is_err() {
            return Ok(false);
        }
    }
    Ok(true)
}

fn checked_counts(connection: &Connection) -> Result<[i64; 3], AndroidDatabaseError> {
    if !has_saved_schema(connection)? {
        return Err(AndroidDatabaseError::InvalidDatabase);
    }
    let mut statement = connection.prepare("PRAGMA integrity_check")?;
    let integrity = statement
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if integrity != ["ok"] {
        return Err(AndroidDatabaseError::InvalidDatabase);
    }
    Ok([
        connection.query_row("SELECT count(*) FROM paired_device", [], |row| row.get(0))?,
        connection.query_row("SELECT count(*) FROM quick_preset", [], |row| row.get(0))?,
        connection.query_row("SELECT count(*) FROM equalizer_profile", [], |row| {
            row.get(0)
        })?,
    ])
}

/// Compare every stored value without decoding it into a model or JSON type;
/// migration must keep even records this build does not know how to present.
fn same_contents(source: &Connection, target: &Connection) -> rusqlite::Result<bool> {
    for query in [
        "SELECT mac_address, model, is_demo, created_at FROM paired_device ORDER BY rowid",
        "SELECT device_model, name, fields, created_at FROM quick_preset ORDER BY rowid",
        "SELECT device_model, name, volume_adjustments, created_at FROM equalizer_profile ORDER BY rowid",
    ] {
        let mut source_statement = source.prepare(query)?;
        let mut target_statement = target.prepare(query)?;
        let mut source_rows = source_statement.query([])?;
        let mut target_rows = target_statement.query([])?;
        loop {
            match (source_rows.next()?, target_rows.next()?) {
                (None, None) => break,
                (Some(left), Some(right)) => {
                    for column in 0..4 {
                        if left.get_ref(column)? != right.get_ref(column)? {
                            return Ok(false);
                        }
                    }
                }
                _ => return Ok(false),
            }
        }
    }
    Ok(true)
}

/// The only older supported schema is a genuinely initialized, empty SQLite
/// file at schema version zero (before migration 0). A zero-byte or unrelated
/// file is not proof of an earlier install.
fn empty_pre_schema(connection: &Connection, path: &Path) -> Result<bool, AndroidDatabaseError> {
    if fs::metadata(path)?.len() < 100 || migration::schema_version(connection)? != 0 {
        return Ok(false);
    }
    let objects: i64 = connection.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%'",
        [],
        |row| row.get(0),
    )?;
    if objects != 0 {
        return Ok(false);
    }
    let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    Ok(integrity == "ok")
}

fn publication_marker(connection: &Connection) -> Result<Option<bool>, AndroidDatabaseError> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1)",
        [MARKER],
        |row| row.get(0),
    )?;
    if !exists {
        return Ok(None);
    }
    let value = connection
        .query_row(
            "SELECT imported_legacy FROM openscl4_saved_devices_migration WHERE schema_version=1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .optional()?;
    let rows: i64 = connection.query_row(
        "SELECT count(*) FROM openscl4_saved_devices_migration",
        [],
        |row| row.get(0),
    )?;
    match (rows, value) {
        (1, Some(0)) => Ok(Some(false)),
        (1, Some(1)) => Ok(Some(true)),
        _ => Err(AndroidDatabaseError::InvalidDatabase),
    }
}

fn mark_publication(connection: &Connection, legacy_profiles: bool) -> rusqlite::Result<()> {
    connection.execute_batch("CREATE TABLE openscl4_saved_devices_migration (schema_version INTEGER PRIMARY KEY CHECK(schema_version=1), imported_legacy INTEGER NOT NULL CHECK(imported_legacy IN (0,1))) STRICT;")?;
    connection.execute(
        "INSERT INTO openscl4_saved_devices_migration VALUES (1, ?1)",
        [legacy_profiles],
    )?;
    Ok(())
}

fn candidates(directory: &Path) -> Result<Vec<PathBuf>, AndroidDatabaseError> {
    let legacy = directory.join(LEGACY);
    let mut candidates = Vec::new();
    if regular_file(&legacy)? {
        let connection = read_only(&legacy)?;
        if !empty_pre_schema(&connection, &legacy)? {
            checked_counts(&connection)?;
        }
        candidates.push(legacy);
    }
    // Recognize a restored 1.x database under another SQLite filename, but only inside the
    // application's own directory. Ignore the profile-only retained copy and Room's subdirectory.
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if !entry.file_type()?.is_file()
            || [ACTIVE, LEGACY, PROFILE_BACKUP]
                .iter()
                .any(|name| entry.file_name() == *name)
            || !matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("sqlite" | "db" | "sqlite3")
            )
        {
            continue;
        }
        let connection = read_only(&path)?;
        if has_saved_schema(&connection)? {
            checked_counts(&connection)?;
            candidates.push(path);
        }
    }
    Ok(candidates)
}

fn select(
    directory: &Path,
    before_publish: fn() -> io::Result<()>,
) -> Result<AndroidDatabaseSelection, AndroidDatabaseError> {
    let destination = directory.join(ACTIVE);
    if regular_file(&destination)? {
        let connection = read_only(&destination)?;
        checked_counts(&connection)?;
        if let Some(legacy_profiles) = publication_marker(&connection)? {
            return Ok(AndroidDatabaseSelection {
                path: destination,
                legacy_profiles,
            });
        }
        // No marker proves publication. Do not silently adopt or overwrite two different databases.
        if !candidates(directory)?.is_empty() {
            return Err(AndroidDatabaseError::Ambiguous);
        }
        // The user may restore a single valid database under the new filename. Mark that
        // database in a transaction without replacing it, retaining all legacy profiles for
        // the separate import to decide with its own marker and backup.
        drop(connection);
        let mut connection = Connection::open(&destination)?;
        let transaction =
            connection.transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)?;
        checked_counts(&transaction)?;
        if let Some(legacy_profiles) = publication_marker(&transaction)? {
            return Ok(AndroidDatabaseSelection {
                path: destination,
                legacy_profiles,
            });
        }
        mark_publication(&transaction, true)?;
        transaction.commit()?;
        return Ok(AndroidDatabaseSelection {
            path: destination,
            legacy_profiles: true,
        });
    }

    let sources = candidates(directory)?;
    if sources.len() > 1 {
        return Err(AndroidDatabaseError::Ambiguous);
    }
    let staged = NamedTempFile::new_in(directory)?;
    let legacy_profiles = if let Some(source) = sources.first() {
        let connection = read_only(source)?;
        connection.execute_batch("BEGIN")?;
        let old_empty = empty_pre_schema(&connection, source)?;
        let counts = if old_empty {
            [0, 0, 0]
        } else {
            checked_counts(&connection)?
        };
        // SQLite's backup API copies committed pages including WAL, while the read transaction
        // pins the checked source snapshot. It never writes to the original database.
        connection.backup(MAIN_DB, staged.path(), None)?;
        if old_empty {
            migration::initialize(&mut Connection::open(staged.path())?)?;
        }
        let copy = read_only(staged.path())?;
        if checked_counts(&copy)? != counts || (!old_empty && !same_contents(&connection, &copy)?) {
            return Err(AndroidDatabaseError::InvalidDatabase);
        }
        !old_empty
    } else {
        migration::initialize(&mut Connection::open(staged.path())?)?;
        false
    };
    {
        let connection = Connection::open(staged.path())?;
        // The entire marker and data must be in the file that is published (not a sidecar).
        connection.pragma_update(None, "journal_mode", "DELETE")?;
        mark_publication(&connection, legacy_profiles)?;
        checked_counts(&connection)?;
        if publication_marker(&connection)? != Some(legacy_profiles) {
            return Err(AndroidDatabaseError::InvalidDatabase);
        }
    }
    staged.as_file().sync_all()?;
    before_publish()?;
    match staged.persist_noclobber(&destination) {
        Ok(_) => {
            #[cfg(unix)]
            fs::File::open(directory)?.sync_all()?;
            Ok(AndroidDatabaseSelection {
                path: destination,
                legacy_profiles,
            })
        }
        // Another process may have published while we copied; only a validated marker can win.
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
            select(directory, || Ok(()))
        }
        Err(error) => Err(error.error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(path: &Path) -> Connection {
        let mut connection = Connection::open(path).unwrap();
        migration::initialize(&mut connection).unwrap();
        connection
    }

    fn insert(connection: &Connection, model: &str) {
        connection.execute("INSERT INTO paired_device(mac_address,model,is_demo) VALUES ('12:34:56:78:90:12',?1,0)", [model]).unwrap();
    }

    fn model(path: &Path) -> String {
        read_only(path)
            .unwrap()
            .query_row("SELECT model FROM paired_device", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn fresh_install_creates_one_database_for_concurrent_consumers() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let (first, second) = std::thread::scope(|scope| {
            let first = scope.spawn(|| select_android_database(dir).unwrap());
            let second = select_android_database(dir).unwrap();
            (first.join().unwrap(), second)
        });
        assert_eq!(first, second);
        assert_eq!(first.path, dir.join(ACTIVE));
        assert!(!first.legacy_profiles);
        assert_eq!(
            checked_counts(&read_only(&first.path).unwrap()).unwrap(),
            [0, 0, 0]
        );
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    #[test]
    fn backup_includes_committed_wal_and_retains_source_after_publication() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        let writer = fixture(&source);
        writer.pragma_update(None, "journal_mode", "WAL").unwrap();
        writer.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
        insert(&writer, "SoundcoreA3954");
        assert!(
            root.path()
                .join(format!("{LEGACY}-wal"))
                .metadata()
                .unwrap()
                .len()
                > 0
        );
        let new = select_android_database(root.path()).unwrap();
        assert!(new.legacy_profiles);
        assert_eq!(model(&new.path), "SoundcoreA3954");
        Connection::open(&new.path)
            .unwrap()
            .execute("UPDATE paired_device SET model='SoundcoreD1202C'", [])
            .unwrap();
        assert_eq!(model(&source), "SoundcoreA3954");
        assert_eq!(select_android_database(root.path()).unwrap(), new);
        assert_eq!(model(&new.path), "SoundcoreD1202C");
    }

    #[test]
    fn before_publication_failure_leaves_source_and_retry_publishes_once() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        insert(&fixture(&source), "SoundcoreA3954");
        let result = select(root.path(), || {
            Err(io::Error::from(io::ErrorKind::StorageFull))
        });
        assert!(matches!(result, Err(AndroidDatabaseError::Io(_))));
        assert!(!root.path().join(ACTIVE).exists());
        assert_eq!(model(&source), "SoundcoreA3954");
        let retried = select_android_database(root.path()).unwrap();
        assert_eq!(model(&retried.path), "SoundcoreA3954");
        // A restart immediately after atomic publication uses the marker in the same file.
        assert_eq!(select_android_database(root.path()).unwrap(), retried);
    }

    #[test]
    fn refuses_two_unconfirmed_databases_without_overwriting_either() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        let destination = root.path().join(ACTIVE);
        insert(&fixture(&source), "SoundcoreA3954");
        insert(&fixture(&destination), "SoundcoreD1202C");
        assert!(matches!(
            select_android_database(root.path()),
            Err(AndroidDatabaseError::Ambiguous)
        ));
        assert_eq!(model(&source), "SoundcoreA3954");
        assert_eq!(model(&destination), "SoundcoreD1202C");
    }

    #[test]
    fn restored_legacy_filename_is_detected_but_profile_backup_and_room_are_not_sources() {
        let root = tempfile::tempdir().unwrap();
        insert(
            &fixture(&root.path().join(PROFILE_BACKUP)),
            "SoundcoreD1202C",
        );
        let room = root.path().join("databases");
        fs::create_dir(&room).unwrap();
        let room_db = room.join("room.sqlite");
        insert(&fixture(&room_db), "SoundcoreD1202C");
        let restored = root.path().join("restored.sqlite");
        insert(&fixture(&restored), "SoundcoreA3954");
        let second = root.path().join("another.sqlite");
        insert(&fixture(&second), "SoundcoreD1202C");
        assert!(matches!(
            select_android_database(root.path()),
            Err(AndroidDatabaseError::Ambiguous)
        ));
        fs::remove_file(second).unwrap();
        let selected = select_android_database(root.path()).unwrap();
        assert_eq!(model(&selected.path), "SoundcoreA3954");
        assert_eq!(model(&room_db), "SoundcoreD1202C");
        assert_eq!(model(&root.path().join(PROFILE_BACKUP)), "SoundcoreD1202C");
    }

    #[test]
    fn unsupported_legacy_schema_is_not_an_empty_install() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        let connection = fixture(&source);
        connection.pragma_update(None, "user_version", 10).unwrap();
        assert!(matches!(
            select_android_database(root.path()),
            Err(AndroidDatabaseError::InvalidDatabase)
        ));
        assert!(!root.path().join(ACTIVE).exists());
        assert_eq!(migration::schema_version(&connection).unwrap(), 10);
    }

    #[test]
    fn empty_older_schema_is_migrated_only_in_published_copy() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        let connection = Connection::open(&source).unwrap();
        connection.execute_batch("VACUUM").unwrap();
        let selected = select_android_database(root.path()).unwrap();
        assert_eq!(migration::schema_version(&connection).unwrap(), 0);
        assert!(!selected.legacy_profiles);
        assert_eq!(
            checked_counts(&read_only(&selected.path).unwrap()).unwrap(),
            [0, 0, 0]
        );
    }

    #[test]
    fn restoring_only_the_unmarked_destination_can_be_retried() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join(ACTIVE);
        insert(&fixture(&destination), "SoundcoreA3954");
        let selected = select_android_database(root.path()).unwrap();
        assert!(selected.legacy_profiles);
        assert_eq!(selected.path, destination);
        assert_eq!(model(&selected.path), "SoundcoreA3954");
        assert_eq!(select_android_database(root.path()).unwrap(), selected);
    }
}
