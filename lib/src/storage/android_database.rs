//! Android's own application-data directory has one active saved-device database.
//! A publication marker travels inside the SQLite snapshot, so an interrupted
//! rename cannot leave two databases without knowing which is authoritative.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use rusqlite::{Connection, MAIN_DB, OpenFlags, OptionalExtension};
use tempfile::NamedTempFile;
use thiserror::Error;

use super::migration;

const ACTIVE: &str = "openscl4.sqlite";
const RECOVERED: &str = "openscl4-recovered.sqlite";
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

/// A validated, still-unconfirmed source. The UI shows only the filename and counts;
/// the opaque fingerprint binds an explicit choice to the checked row contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AndroidDatabaseCandidate {
    pub name: String,
    pub devices: u64,
    pub profiles: u64,
    pub presets: u64,
    pub fingerprint: u64,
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

// Equivalent historical schema SQL can differ in casing, comments and spacing.
fn normalize_schema(sql: &str) -> String {
    let mut result = String::new();
    let mut quoted = false;
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            quoted = !quoted;
            result.push(c);
        } else if quoted {
            result.push(c);
        } else if c == '-' && chars.peek() == Some(&'-') {
            for next in chars.by_ref() {
                if next == '\n' {
                    break;
                }
            }
        } else if !c.is_whitespace() {
            result.push(c.to_ascii_lowercase());
        }
    }
    result
}

type SchemaEntry = (String, String, String, Option<String>);
fn saved_schema(connection: &Connection) -> rusqlite::Result<Vec<SchemaEntry>> {
    let mut query = connection.prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema WHERE substr(name, 1, 7) != 'sqlite_' AND name != ?1 ORDER BY type, name")?;
    query
        .query_map([MARKER], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get::<_, Option<String>>(3)?
                    .map(|sql| normalize_schema(&sql)),
            ))
        })?
        .collect()
}

fn has_saved_schema(connection: &Connection) -> rusqlite::Result<bool> {
    if !migration::is_current_schema(connection)? {
        return Ok(false);
    }
    let mut expected = Connection::open_in_memory()?;
    migration::initialize(&mut expected)?;
    // Compare the actual tables, column types, defaults and required constraints/indexes,
    // including the UNIQUE key on which the catalog's ON CONFLICT relies.
    Ok(saved_schema(connection)? == saved_schema(&expected)?)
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
    // Control-read typed rows, rather than a count or a reader which skips malformed rows.
    // A nonempty model code not registered in this build is still valid persisted data.
    let mut devices =
        connection.prepare("SELECT mac_address, model, is_demo, created_at FROM paired_device")?;
    let mut rows = devices.query([])?;
    let mut addresses = std::collections::HashSet::new();
    let mut counts = [0, 0, 0];
    while let Some(row) = rows.next()? {
        let address = row
            .get::<_, String>(0)?
            .parse::<macaddr::MacAddr6>()
            .map_err(|_| AndroidDatabaseError::InvalidDatabase)?;
        if !addresses.insert(address)
            || row.get::<_, String>(1)?.is_empty()
            || !matches!(row.get::<_, i64>(2)?, 0 | 1)
        {
            return Err(AndroidDatabaseError::InvalidDatabase);
        }
        let _: i64 = row.get(3)?;
        counts[0] += 1;
    }
    let mut presets = connection
        .prepare("SELECT device_model, name, json(fields), created_at FROM quick_preset")?;
    let mut rows = presets.query([])?;
    while let Some(row) = rows.next()? {
        let fields = serde_json::from_str::<Vec<openscl4_profiles::QuickPresetField>>(
            &row.get::<_, String>(2)?,
        )
        .map_err(|_| AndroidDatabaseError::InvalidDatabase)?;
        let snapshot = openscl4_profiles::ProfileSnapshot {
            quick_presets: vec![openscl4_profiles::QuickPreset {
                key: openscl4_profiles::ProfileKey {
                    model: row.get(0)?,
                    name: row.get(1)?,
                },
                fields,
            }],
            ..Default::default()
        };
        snapshot
            .validate()
            .map_err(|_| AndroidDatabaseError::InvalidDatabase)?;
        let _: i64 = row.get(3)?;
        counts[1] += 1;
    }
    let mut profiles = connection.prepare(
        "SELECT device_model, name, volume_adjustments, created_at FROM equalizer_profile",
    )?;
    let mut rows = profiles.query([])?;
    while let Some(row) = rows.next()? {
        let _: String = row.get(1)?;
        if row.get::<_, String>(0)?.is_empty()
            || serde_json::from_str::<Vec<i16>>(&row.get::<_, String>(2)?).is_err()
        {
            return Err(AndroidDatabaseError::InvalidDatabase);
        }
        let _: i64 = row.get(3)?;
        counts[2] += 1;
    }
    publication_marker(connection)?;
    Ok(counts)
}

const CONTENT_QUERIES: [&str; 3] = [
    "SELECT mac_address, model, is_demo, created_at FROM paired_device ORDER BY rowid",
    "SELECT device_model, name, fields, created_at FROM quick_preset ORDER BY rowid",
    "SELECT device_model, name, volume_adjustments, created_at FROM equalizer_profile ORDER BY rowid",
];

fn candidate(
    connection: &Connection,
    path: &Path,
) -> Result<AndroidDatabaseCandidate, AndroidDatabaseError> {
    let old_empty = empty_pre_schema(connection, path)?;
    let counts = if old_empty {
        [0, 0, 0]
    } else {
        checked_counts(connection)?
    };
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or(AndroidDatabaseError::InvalidDatabase)?
        .to_owned();
    let mut hash = DefaultHasher::new();
    name.hash(&mut hash);
    old_empty.hash(&mut hash);
    counts.hash(&mut hash);
    publication_marker(connection)?.hash(&mut hash);
    if !old_empty {
        for query in CONTENT_QUERIES {
            query.hash(&mut hash);
            let mut statement = connection.prepare(query)?;
            let mut rows = statement.query([])?;
            while let Some(row) = rows.next()? {
                for column in 0..4 {
                    use rusqlite::types::ValueRef;
                    let value = row.get_ref(column)?;
                    std::mem::discriminant(&value).hash(&mut hash);
                    match value {
                        ValueRef::Null => {}
                        ValueRef::Integer(value) => value.hash(&mut hash),
                        ValueRef::Real(value) => value.to_bits().hash(&mut hash),
                        ValueRef::Text(value) | ValueRef::Blob(value) => value.hash(&mut hash),
                    }
                }
            }
        }
    }
    Ok(AndroidDatabaseCandidate {
        name,
        devices: counts[0] as u64,
        presets: counts[1] as u64,
        profiles: counts[2] as u64,
        fingerprint: hash.finish(),
    })
}

/// Compare every stored value without decoding it into a model or JSON type;
/// migration must keep even records this build does not know how to present.
fn same_contents(source: &Connection, target: &Connection) -> rusqlite::Result<bool> {
    for query in CONTENT_QUERIES {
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
            || [ACTIVE, RECOVERED, LEGACY, PROFILE_BACKUP]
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
        let known_tables: i64 = connection.query_row("SELECT count(*) FROM sqlite_schema WHERE type='table' AND name IN ('paired_device','quick_preset','equalizer_profile')", [], |row| row.get(0))?;
        if known_tables > 0 {
            checked_counts(&connection)?;
            candidates.push(path);
        }
    }
    Ok(candidates)
}

// The recovery slot is written only after explicit choice. It never replaces an existing
// database by name, and a restored competing publication marker is not silently selected.
fn recovered_authority(
    directory: &Path,
) -> Result<Option<AndroidDatabaseSelection>, AndroidDatabaseError> {
    let path = directory.join(RECOVERED);
    if !regular_file(&path)? {
        return Ok(None);
    }
    let connection = read_only(&path)?;
    checked_counts(&connection)?;
    let Some(legacy_profiles) = publication_marker(&connection)? else {
        return Err(AndroidDatabaseError::InvalidDatabase);
    };
    let active = directory.join(ACTIVE);
    if regular_file(&active)? && publication_marker(&read_only(&active)?)?.is_some() {
        return Err(AndroidDatabaseError::Ambiguous);
    }
    Ok(Some(AndroidDatabaseSelection {
        path,
        legacy_profiles,
    }))
}

fn unconfirmed_sources(directory: &Path) -> Result<Vec<PathBuf>, AndroidDatabaseError> {
    if recovered_authority(directory)?.is_some() {
        return Err(AndroidDatabaseError::Ambiguous);
    }
    let mut sources = candidates(directory)?;
    let active = directory.join(ACTIVE);
    if regular_file(&active)? {
        let connection = read_only(&active)?;
        checked_counts(&connection)?;
        if publication_marker(&connection)?.is_some() {
            return Err(AndroidDatabaseError::Ambiguous);
        }
        sources.push(active);
    }
    sources.sort();
    if sources.len() < 2 {
        return Err(AndroidDatabaseError::Ambiguous);
    }
    Ok(sources)
}

/// Enumerate only validated ambiguous candidates from the app's own directory.
pub fn android_database_candidates(
    directory: &Path,
) -> Result<Vec<AndroidDatabaseCandidate>, AndroidDatabaseError> {
    let _guard = SELECT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    unconfirmed_sources(directory)?
        .into_iter()
        .map(|path| {
            let connection = read_only(&path)?;
            connection.execute_batch("BEGIN")?;
            candidate(&connection, &path)
        })
        .collect()
}

/// Publish only the source the user explicitly confirmed. The original databases
/// stay untouched, even when the ordinary active name is occupied.
pub fn recover_android_database(
    directory: &Path,
    choice: &AndroidDatabaseCandidate,
) -> Result<AndroidDatabaseSelection, AndroidDatabaseError> {
    let _guard = SELECT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    recover(directory, choice, || Ok(()))
}

fn recover(
    directory: &Path,
    choice: &AndroidDatabaseCandidate,
    before_publish: fn() -> io::Result<()>,
) -> Result<AndroidDatabaseSelection, AndroidDatabaseError> {
    let sources = unconfirmed_sources(directory)?;
    let source = sources
        .iter()
        .find(|source| {
            source.file_name().and_then(|name| name.to_str()) == Some(choice.name.as_str())
        })
        .ok_or(AndroidDatabaseError::Ambiguous)?;
    let destination = if regular_file(&directory.join(ACTIVE))? {
        directory.join(RECOVERED)
    } else {
        directory.join(ACTIVE)
    };
    publish(
        directory,
        &destination,
        Some(source),
        Some(choice),
        before_publish,
    )
}

fn select(
    directory: &Path,
    before_publish: fn() -> io::Result<()>,
) -> Result<AndroidDatabaseSelection, AndroidDatabaseError> {
    if let Some(selected) = recovered_authority(directory)? {
        return Ok(selected);
    }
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
    publish(
        directory,
        &destination,
        sources.first().map(PathBuf::as_path),
        None,
        before_publish,
    )
}

fn publish(
    directory: &Path,
    destination: &Path,
    source: Option<&Path>,
    choice: Option<&AndroidDatabaseCandidate>,
    before_publish: fn() -> io::Result<()>,
) -> Result<AndroidDatabaseSelection, AndroidDatabaseError> {
    let staged = NamedTempFile::new_in(directory)?;
    let legacy_profiles = if let Some(source) = source {
        let connection = read_only(source)?;
        connection.execute_batch("BEGIN")?;
        if let Some(choice) = choice
            && &candidate(&connection, source)? != choice
        {
            return Err(AndroidDatabaseError::Ambiguous);
        }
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
        publication_marker(&connection)?.unwrap_or(!old_empty)
    } else {
        migration::initialize(&mut Connection::open(staged.path())?)?;
        false
    };
    {
        let connection = Connection::open(staged.path())?;
        // The entire marker and data must be in the file that is published (not a sidecar).
        connection.pragma_update(None, "journal_mode", "DELETE")?;
        if publication_marker(&connection)?.is_none() {
            mark_publication(&connection, legacy_profiles)?;
        }
        checked_counts(&connection)?;
        if publication_marker(&connection)? != Some(legacy_profiles) {
            return Err(AndroidDatabaseError::InvalidDatabase);
        }
    }
    staged.as_file().sync_all()?;
    before_publish()?;
    // A dangling journal at the new name is not part of this snapshot.
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut path = destination.as_os_str().to_os_string();
        path.push(suffix);
        match fs::symlink_metadata(Path::new(&path)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
            Ok(_) => return Err(AndroidDatabaseError::InvalidDatabase),
        }
    }
    match staged.persist_noclobber(destination) {
        Ok(_) => {
            #[cfg(unix)]
            fs::File::open(directory)?.sync_all()?;
            Ok(AndroidDatabaseSelection {
                path: destination.to_owned(),
                legacy_profiles,
            })
        }
        // Explicit recovery must never silently select a different winner.
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
            if choice.is_some() {
                Err(AndroidDatabaseError::Ambiguous)
            } else {
                select(directory, || Ok(()))
            }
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
    fn confirmed_recovery_preserves_both_originals_and_publishes_once() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let legacy = dir.join(LEGACY);
        let active = dir.join(ACTIVE);
        insert(&fixture(&legacy), "SoundcoreA3954");
        insert(&fixture(&active), "SoundcoreD1202C");
        let before = [fs::read(&legacy).unwrap(), fs::read(&active).unwrap()];
        let choices = android_database_candidates(dir).unwrap();
        assert_eq!(choices.len(), 2);
        assert!(choices.iter().all(|choice| choice.devices == 1));
        let choice = choices.iter().find(|choice| choice.name == LEGACY).unwrap();
        assert!(matches!(
            recover(dir, choice, || Err(io::Error::from(
                io::ErrorKind::StorageFull
            ))),
            Err(AndroidDatabaseError::Io(_))
        ));
        assert!(!dir.join(RECOVERED).exists());
        assert!(matches!(
            select_android_database(dir),
            Err(AndroidDatabaseError::Ambiguous)
        ));
        let selected = recover_android_database(dir, choice).unwrap();
        assert_eq!(selected.path, dir.join(RECOVERED));
        assert_eq!(model(&selected.path), "SoundcoreA3954");
        assert_eq!(
            [fs::read(&legacy).unwrap(), fs::read(&active).unwrap()],
            before
        );
        let (one, two) = std::thread::scope(|scope| {
            let one = scope.spawn(|| select_android_database(dir).unwrap());
            let two = scope.spawn(|| select_android_database(dir).unwrap());
            (one.join().unwrap(), two.join().unwrap())
        });
        assert_eq!(one, selected);
        assert_eq!(two, selected);
        assert!(matches!(
            recover_android_database(dir, choice),
            Err(AndroidDatabaseError::Ambiguous)
        ));
        assert_eq!(model(&active), "SoundcoreD1202C");
        // If a conflicting marked active file is restored, neither authority wins silently.
        mark_publication(&Connection::open(&active).unwrap(), true).unwrap();
        assert!(matches!(
            select_android_database(dir),
            Err(AndroidDatabaseError::Ambiguous)
        ));
    }

    #[test]
    fn recovery_rechecks_the_exact_choice_even_when_counts_are_unchanged() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let first = dir.join(LEGACY);
        let second = dir.join("restored.sqlite");
        insert(&fixture(&first), "SoundcoreA3954");
        insert(&fixture(&second), "SoundcoreD1202C");
        let choices = android_database_candidates(dir).unwrap();
        let choice = choices.iter().find(|choice| choice.name == LEGACY).unwrap();
        Connection::open(&first)
            .unwrap()
            .execute("UPDATE paired_device SET model='SoundcoreA3953'", [])
            .unwrap();
        assert!(matches!(
            recover_android_database(dir, choice),
            Err(AndroidDatabaseError::Ambiguous)
        ));
        assert!(!dir.join(ACTIVE).exists());
        let current = android_database_candidates(dir).unwrap();
        let choice = current
            .iter()
            .find(|choice| choice.name == "restored.sqlite")
            .unwrap();
        let selected = recover_android_database(dir, choice).unwrap();
        assert_eq!(selected.path, dir.join(ACTIVE));
        assert_eq!(model(&selected.path), "SoundcoreD1202C");
        assert_eq!(model(&first), "SoundcoreA3953");
        assert_eq!(model(&second), "SoundcoreD1202C");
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
    fn rejects_same_named_tables_without_required_unique_constraint() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        let connection = Connection::open(&source).unwrap();
        let incomplete =
            include_str!("migrations/0.sql").replace("TEXT NOT NULL UNIQUE", "TEXT NOT NULL");
        connection.execute_batch(&incomplete).unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        insert(&connection, "SoundcoreA3954");
        drop(connection);
        let before = fs::read(&source).unwrap();
        assert!(matches!(
            select_android_database(root.path()),
            Err(AndroidDatabaseError::InvalidDatabase)
        ));
        assert!(!root.path().join(ACTIVE).exists());
        assert_eq!(fs::read(&source).unwrap(), before);
    }

    #[test]
    fn restored_candidate_with_wrong_column_type_is_not_a_fresh_install() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("restored.sqlite");
        let connection = Connection::open(&source).unwrap();
        let wrong_type = include_str!("migrations/0.sql")
            .replace("model TEXT NOT NULL", "model INTEGER NOT NULL");
        connection.execute_batch(&wrong_type).unwrap();
        connection.pragma_update(None, "user_version", 1).unwrap();
        connection.execute("INSERT INTO paired_device(mac_address,model,is_demo) VALUES ('12:34:56:78:90:12',123,0)", []).unwrap();
        drop(connection);
        let before = fs::read(&source).unwrap();
        assert!(matches!(
            select_android_database(root.path()),
            Err(AndroidDatabaseError::InvalidDatabase)
        ));
        assert!(!root.path().join(ACTIVE).exists());
        assert_eq!(fs::read(&source).unwrap(), before);
    }

    #[test]
    fn validates_legacy_profile_rows_without_rewriting_unknown_preset_fields() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        let connection = fixture(&source);
        let invalid = r#"[{"settingId":"","value":{"type":"bool","value":true},"isEnabled":true}]"#;
        connection.execute("INSERT INTO quick_preset(device_model,name,fields) VALUES ('unknown','future',jsonb(?1))", [invalid]).unwrap();
        assert!(matches!(
            select_android_database(root.path()),
            Err(AndroidDatabaseError::InvalidDatabase)
        ));
        assert!(!root.path().join(ACTIVE).exists());
        let valid = r#"[{"settingId":"future","value":{"type":"bool","value":true},"isEnabled":true},{"settingId":"future","value":{"type":"bool","value":false},"isEnabled":false}]"#;
        connection
            .execute("UPDATE quick_preset SET fields=jsonb(?1)", [valid])
            .unwrap();
        drop(connection);
        let before = fs::read(&source).unwrap();
        let selected = select_android_database(root.path()).unwrap();
        let copied: String = read_only(&selected.path)
            .unwrap()
            .query_row("SELECT json(fields) FROM quick_preset", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(copied, valid);
        assert_eq!(fs::read(&source).unwrap(), before);
    }

    #[test]
    fn rejects_malformed_records_but_preserves_unknown_model_codes() {
        for (mac, model, demo) in [
            ("invalid", "SoundcoreA3954", 0),
            ("12:34:56:78:90:12", "", 0),
            ("12:34:56:78:90:12", "SoundcoreA3954", 2),
        ] {
            let root = tempfile::tempdir().unwrap();
            let source = root.path().join(LEGACY);
            let connection = fixture(&source);
            connection
                .execute(
                    "INSERT INTO paired_device(mac_address,model,is_demo) VALUES (?1,?2,?3)",
                    rusqlite::params![mac, model, demo],
                )
                .unwrap();
            drop(connection);
            let before = fs::read(&source).unwrap();
            assert!(matches!(
                select_android_database(root.path()),
                Err(AndroidDatabaseError::InvalidDatabase)
            ));
            assert!(!root.path().join(ACTIVE).exists());
            assert_eq!(fs::read(&source).unwrap(), before);
        }
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        insert(&fixture(&source), "future-unsupported-model");
        let selected = select_android_database(root.path()).unwrap();
        assert_eq!(model(&selected.path), "future-unsupported-model");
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
