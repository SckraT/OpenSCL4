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

use super::{
    migration,
    profile_migration::{ProfileMigrationError, checked_profile_snapshot},
    snapshot::{self, InvalidSnapshot},
};

const ACTIVE: &str = "openscl4.sqlite";
const RECOVERED: &str = "openscl4-recovered.sqlite";
const SELECTED: &str = "openscl4-selected.sqlite";
const LEGACY: &str = "openscq30_lib.sqlite";
const PROFILE_BACKUP: &str = "legacy-profiles.sqlite";
const PROFILE_STORE: &str = "profiles.json";
const PROFILE_MARKER: &str = "profiles-migration.json";
const MARKER: &str = "openscl4_saved_devices_migration";
static SELECT_LOCK: Mutex<()> = Mutex::new(());

/// The selected file and whether it contains the retained 1.x profile source.
#[derive(Debug, PartialEq, Eq)]
pub struct AndroidDatabaseSelection {
    pub path: PathBuf,
    pub legacy_profiles: bool,
}

/// A validated source awaiting a decision. The UI shows only the filename and counts;
/// the opaque fingerprint binds an explicit choice to the checked row contents.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AndroidDatabaseCandidate {
    pub name: String,
    pub devices: u64,
    pub profiles: u64,
    pub presets: u64,
    pub fingerprint: u64,
}

impl AndroidDatabaseCandidate {
    /// Label the deployed source by its role in the UI while retaining its exact recovery key.
    pub fn has_legacy_filename(&self) -> bool {
        self.name == LEGACY
    }
}

/// Safe, path-free failure causes for the Android recovery UI.
#[derive(Debug, Error)]
pub enum AndroidDatabaseError {
    #[error("multiple saved-device databases require a choice")]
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

fn checked_counts(connection: &Connection) -> Result<[i64; 3], AndroidDatabaseError> {
    if !migration::is_current_schema(connection)? {
        return Err(AndroidDatabaseError::InvalidDatabase);
    }
    let counts =
        snapshot::checked_counts(connection, Some(MARKER)).map_err(|error| match error {
            InvalidSnapshot::Sqlite(error) => AndroidDatabaseError::from(error),
            InvalidSnapshot::Schema | InvalidSnapshot::Data(_) => {
                AndroidDatabaseError::InvalidDatabase
            }
        })?;
    publication_marker(connection)?;
    Ok(counts)
}

/// The profile coordinator and catalog must agree which imports are complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LegacyMigrationMarkerState {
    Absent,
    Complete { imported: bool },
    Incomplete,
    Unsupported { version: i32 },
    Invalid,
}

/// Read the marker written by Android. The first format could activate an
/// existing store without merging it. In version 2 a merge adding zero records
/// is also complete, and the Kotlin writer omits the default false flag.
pub fn read_android_profile_marker(path: &Path) -> LegacyMigrationMarkerState {
    use LegacyMigrationMarkerState as State;

    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Marker {
        schema_version: i32,
        #[serde(default)]
        imported: bool,
    }

    match regular_file(path) {
        Ok(false) => return State::Absent,
        Err(_) => return State::Invalid,
        Ok(true) => {}
    }
    let Ok(bytes) = fs::read(path) else {
        return State::Invalid;
    };
    // Serde also accepts positional arrays for structs. Only the object
    // format written by Android is evidence of a completed import.
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return State::Invalid;
    }
    let Ok(marker) = serde_json::from_slice::<Marker>(&bytes) else {
        return State::Invalid;
    };
    match marker.schema_version {
        1 if !marker.imported => State::Incomplete,
        1 | 2 => State::Complete {
            imported: marker.imported,
        },
        version => State::Unsupported { version },
    }
}

/// Before making a new catalog authoritative, check the exact profile input
/// the Android merge will use. A retained 1.x snapshot takes priority on retry.
/// Reopening an existing publication does not restart a completed profile merge.
fn check_profile_input(
    directory: &Path,
    catalog: &Connection,
    legacy_profiles: bool,
) -> Result<(), AndroidDatabaseError> {
    // A missing store still needs the retained snapshot to repair a completed
    // import. A store on its own can predate the first 1.x merge.
    if matches!(
        read_android_profile_marker(&directory.join(PROFILE_MARKER)),
        LegacyMigrationMarkerState::Complete { .. }
    ) && matches!(
        openscl4_profiles::ProfileStore::new(directory.join(PROFILE_STORE)).load(),
        Ok(Some(_))
    ) {
        return Ok(());
    }
    let backup = directory.join(PROFILE_BACKUP);
    let retained;
    let source = if regular_file(&backup)? {
        retained = read_only(&backup)?;
        &retained
    } else if legacy_profiles {
        catalog
    } else {
        return Ok(());
    };
    checked_profile_snapshot(source).map_err(|error| match error {
        ProfileMigrationError::Sqlite(error) => AndroidDatabaseError::from(error),
        ProfileMigrationError::Io(error) => AndroidDatabaseError::Io(error),
        _ => AndroidDatabaseError::InvalidDatabase,
    })?;
    Ok(())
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
            || [ACTIVE, RECOVERED, SELECTED, LEGACY, PROFILE_BACKUP]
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

// The same decision drives startup, the list shown to the user and confirmation.
// Make it again on confirmation, in case another caller has already recovered.
enum DatabasePlan {
    Open(AndroidDatabaseSelection),
    Adopt(PathBuf),
    Publish {
        destination: PathBuf,
        source: Option<PathBuf>,
    },
    Choose {
        destination: PathBuf,
        sources: Vec<PathBuf>,
    },
}

// An interrupted transaction can leave pages that SQLite must roll back before
// the first read. Only existing app-owned slots may run that recovery. No CREATE.
fn open_existing(path: &Path) -> rusqlite::Result<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
}

fn plan(directory: &Path) -> Result<DatabasePlan, AndroidDatabaseError> {
    let active = directory.join(ACTIVE);
    let recovered = directory.join(RECOVERED);
    let selected = directory.join(SELECTED);
    if regular_file(&selected)? {
        let connection = open_existing(&selected)?;
        checked_counts(&connection)?;
        // An ordinary published database restored under this name is not
        // evidence of an explicit decision between competing publications.
        if !has_explicit_choice(&connection)? {
            return Err(AndroidDatabaseError::InvalidDatabase);
        }
        let legacy_profiles =
            publication_marker(&connection)?.ok_or(AndroidDatabaseError::InvalidDatabase)?;
        return Ok(DatabasePlan::Open(AndroidDatabaseSelection {
            path: selected,
            legacy_profiles,
        }));
    }

    let has_active = regular_file(&active)?;
    if regular_file(&recovered)? {
        let connection = open_existing(&recovered)?;
        checked_counts(&connection)?;
        let legacy_profiles =
            publication_marker(&connection)?.ok_or(AndroidDatabaseError::InvalidDatabase)?;
        if has_active {
            let original = open_existing(&active)?;
            if publication_marker(&original)?.is_some() {
                // Advertise a choice only if both publications can be listed.
                // An invalid copy must never make the other one win silently.
                checked_counts(&original)?;
                return Ok(DatabasePlan::Choose {
                    destination: selected,
                    sources: vec![active, recovered],
                });
            }
        }
        return Ok(DatabasePlan::Open(AndroidDatabaseSelection {
            path: recovered,
            legacy_profiles,
        }));
    }

    if has_active {
        let connection = open_existing(&active)?;
        checked_counts(&connection)?;
        if let Some(legacy_profiles) = publication_marker(&connection)? {
            return Ok(DatabasePlan::Open(AndroidDatabaseSelection {
                path: active,
                legacy_profiles,
            }));
        }
    }

    let mut sources = candidates(directory)?;
    if has_active {
        if sources.is_empty() {
            return Ok(DatabasePlan::Adopt(active));
        }
        sources.push(active);
    } else if sources.len() <= 1 {
        return Ok(DatabasePlan::Publish {
            destination: active,
            source: sources.pop(),
        });
    }
    sources.sort();
    Ok(DatabasePlan::Choose {
        destination: directory.join(if has_active { RECOVERED } else { ACTIVE }),
        sources,
    })
}

fn has_explicit_choice(connection: &Connection) -> Result<bool, AndroidDatabaseError> {
    let has_column: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('openscl4_saved_devices_migration')
                       WHERE name='explicit_choice')",
        [],
        |row| row.get(0),
    )?;
    if !has_column {
        return Ok(false);
    }
    let choice: i64 = connection.query_row(
        "SELECT explicit_choice FROM openscl4_saved_devices_migration WHERE schema_version=1",
        [],
        |row| row.get(0),
    )?;
    if choice != 1 {
        return Err(AndroidDatabaseError::InvalidDatabase);
    }
    Ok(true)
}

/// Enumerate only validated ambiguous candidates from the app's own directory.
pub fn android_database_candidates(
    directory: &Path,
) -> Result<Vec<AndroidDatabaseCandidate>, AndroidDatabaseError> {
    let _guard = SELECT_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let DatabasePlan::Choose { sources, .. } = plan(directory)? else {
        return Err(AndroidDatabaseError::Ambiguous);
    };
    sources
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
    let DatabasePlan::Choose {
        destination,
        sources,
    } = plan(directory)?
    else {
        return Err(AndroidDatabaseError::Ambiguous);
    };
    let source = sources
        .iter()
        .find(|source| {
            source.file_name().and_then(|name| name.to_str()) == Some(choice.name.as_str())
        })
        .ok_or(AndroidDatabaseError::Ambiguous)?;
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
    match plan(directory)? {
        DatabasePlan::Open(selected) => Ok(selected),
        DatabasePlan::Choose { .. } => Err(AndroidDatabaseError::Ambiguous),
        DatabasePlan::Publish {
            destination,
            source,
        } => publish(
            directory,
            &destination,
            source.as_deref(),
            None,
            before_publish,
        ),
        DatabasePlan::Adopt(path) => {
            // A single unmarked database may have been restored under the new
            // filename. Recheck it under the transaction that adds the marker.
            let mut connection = open_existing(&path)?;
            let transaction =
                connection.transaction_with_behavior(rusqlite::TransactionBehavior::Exclusive)?;
            checked_counts(&transaction)?;
            let legacy_profiles = match publication_marker(&transaction)? {
                Some(legacy_profiles) => legacy_profiles,
                None => {
                    check_profile_input(directory, &transaction, true)?;
                    mark_publication(&transaction, true)?;
                    true
                }
            };
            transaction.commit()?;
            Ok(AndroidDatabaseSelection {
                path,
                legacy_profiles,
            })
        }
    }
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
        check_profile_input(directory, &connection, legacy_profiles)?;
        if publication_marker(&connection)?.is_none() {
            mark_publication(&connection, legacy_profiles)?;
        }
        if destination == directory.join(SELECTED) && !has_explicit_choice(&connection)? {
            // Stamp only the staged copy. Both inputs already have a publication
            // marker, so the ordinary marker alone cannot prove this choice.
            connection.execute_batch(
                "ALTER TABLE openscl4_saved_devices_migration
                 ADD COLUMN explicit_choice INTEGER NOT NULL DEFAULT 1 CHECK(explicit_choice=1)",
            )?;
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
    fn published_database_recovers_after_an_interrupted_write() {
        for name in [ACTIVE, RECOVERED] {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join(name);
            interrupted_transaction(&path, true);
            let selected = select_android_database(root.path()).expect("recover the hot journal");
            assert_eq!(selected.path, path);
            assert_eq!(model(&selected.path), "SoundcoreA3954");
            assert_eq!(select_android_database(root.path()).unwrap(), selected);
        }
    }

    #[test]
    fn an_interrupted_legacy_source_is_never_recovered_in_place() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join(LEGACY);
        interrupted_transaction(&source, false);
        let journal = root.path().join(format!("{LEGACY}-journal"));
        let before = [fs::read(&source).unwrap(), fs::read(&journal).unwrap()];
        assert!(matches!(
            select_android_database(root.path()),
            Err(AndroidDatabaseError::Io(_))
        ));
        assert_eq!(
            [fs::read(&source).unwrap(), fs::read(&journal).unwrap()],
            before
        );
        assert!(!root.path().join(ACTIVE).exists());
    }

    // Capture the files at a real mid-transaction flush, before SQLite can roll
    // back on close. The independent copy has the same state as a crashed writer.
    fn interrupted_transaction(path: &Path, published: bool) {
        let writer = tempfile::tempdir().unwrap();
        let db = writer.path().join("live.sqlite");
        let connection = fixture(&db);
        connection
            .pragma_update(None, "journal_mode", "DELETE")
            .unwrap();
        if published {
            mark_publication(&connection, false).unwrap();
        }
        insert(&connection, "SoundcoreA3954");
        connection
            .execute_batch("BEGIN IMMEDIATE; UPDATE paired_device SET model='SoundcoreA3953'")
            .unwrap();
        connection.cache_flush().unwrap();
        fs::copy(&db, path).unwrap();
        fs::copy(
            writer.path().join("live.sqlite-journal"),
            path.with_extension("sqlite-journal"),
        )
        .unwrap();
        let read =
            read_only(path)
                .unwrap()
                .query_row("SELECT model FROM paired_device", [], |row| {
                    row.get::<_, String>(0)
                });
        assert_eq!(
            read.unwrap_err().sqlite_error_code(),
            Some(rusqlite::ErrorCode::ReadOnly)
        );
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
    fn conflicting_publications_can_be_resolved_without_changing_either_original() {
        for (chosen, expected, legacy_profiles) in [
            (ACTIVE, "SoundcoreA3954", false),
            (RECOVERED, "SoundcoreD1202C", true),
        ] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path();
            let active = dir.join(ACTIVE);
            let recovered = dir.join(RECOVERED);
            for (file, model, legacy) in [
                (&active, "SoundcoreA3954", false),
                (&recovered, "SoundcoreD1202C", true),
            ] {
                let db = fixture(file);
                insert(&db, model);
                mark_publication(&db, legacy).unwrap();
            }
            // A retained 1.x source must not compete with the two current publications.
            insert(&fixture(&dir.join(LEGACY)), "SoundcoreA3953");
            let before = [fs::read(&active).unwrap(), fs::read(&recovered).unwrap()];
            assert!(matches!(
                select_android_database(dir),
                Err(AndroidDatabaseError::Ambiguous)
            ));
            let choices =
                android_database_candidates(dir).expect("choose between published copies");
            assert_eq!(choices.len(), 2);
            let choice = choices.iter().find(|item| item.name == chosen).unwrap();
            assert!(matches!(
                recover(dir, choice, || Err(io::Error::from(
                    io::ErrorKind::StorageFull
                ))),
                Err(AndroidDatabaseError::Io(_))
            ));
            assert!(!dir.join(SELECTED).exists());
            assert_eq!(android_database_candidates(dir).unwrap(), choices);
            let selected = recover_android_database(dir, choice).unwrap();
            assert_eq!(selected.path, dir.join(SELECTED));
            assert_eq!(model(&selected.path), expected);
            assert_eq!(selected.legacy_profiles, legacy_profiles);
            assert_eq!(
                [fs::read(&active).unwrap(), fs::read(&recovered).unwrap()],
                before
            );
            assert_eq!(select_android_database(dir).unwrap(), selected);
            assert!(matches!(
                recover_android_database(dir, choice),
                Err(AndroidDatabaseError::Ambiguous)
            ));
        }
    }

    #[test]
    fn either_damaged_publication_reports_invalid_instead_of_an_empty_choice() {
        for damaged in [ACTIVE, RECOVERED] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path();
            for name in [ACTIVE, RECOVERED] {
                let db = fixture(&dir.join(name));
                insert(&db, "SoundcoreA3954");
                mark_publication(&db, true).unwrap();
            }
            let stale_choice = android_database_candidates(dir).unwrap().remove(0);
            Connection::open(dir.join(damaged))
                .unwrap()
                .execute(
                    "UPDATE paired_device SET mac_address='02:00:00:00:00:aa'",
                    [],
                )
                .unwrap();
            let originals = || [ACTIVE, RECOVERED].map(|name| fs::read(dir.join(name)).unwrap());
            let before = originals();
            assert!(
                matches!(
                    select_android_database(dir),
                    Err(AndroidDatabaseError::InvalidDatabase)
                ),
                "{damaged}"
            );
            assert!(matches!(
                android_database_candidates(dir),
                Err(AndroidDatabaseError::InvalidDatabase)
            ));
            assert!(matches!(
                recover_android_database(dir, &stale_choice),
                Err(AndroidDatabaseError::InvalidDatabase)
            ));
            assert_eq!(originals(), before);
            assert!(!dir.join(SELECTED).exists());
        }
    }

    #[test]
    fn an_unconfirmed_copy_in_the_choice_slot_cannot_override_the_active_database() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let active = select_android_database(dir).unwrap().path;
        let selected = dir.join(SELECTED);
        fs::copy(&active, &selected).unwrap();
        let db = Connection::open(&selected).unwrap();
        insert(&db, "SoundcoreA3954");
        assert!(matches!(
            select_android_database(dir),
            Err(AndroidDatabaseError::InvalidDatabase)
        ));
        db.execute_batch(
            "ALTER TABLE openscl4_saved_devices_migration
                          ADD COLUMN explicit_choice INTEGER NOT NULL DEFAULT 0",
        )
        .unwrap();
        assert!(matches!(
            select_android_database(dir),
            Err(AndroidDatabaseError::InvalidDatabase)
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

    const PROFILE_COLLISION: &str =
        "INSERT INTO equalizer_profile(device_model,name,volume_adjustments)
         VALUES ('SoundcoreA3954','Дом','[1]'), ('A3954','Дом','[2]')";
    const PRESET_COLLISION: &str = "INSERT INTO quick_preset(device_model,name,fields)
         VALUES ('SoundcoreA3954','Дом',jsonb('[]')), ('A3954','Дом',jsonb('[]'))";

    #[test]
    fn conflicting_normalized_profile_keys_do_not_publish_or_adopt_a_database() {
        for (conflict, table) in [
            (PROFILE_COLLISION, "equalizer_profile"),
            (PRESET_COLLISION, "quick_preset"),
        ] {
            for name in [LEGACY, ACTIVE] {
                let root = tempfile::tempdir().unwrap();
                let dir = root.path();
                let path = dir.join(name);
                fixture(&path).execute(conflict, []).unwrap();
                let before = fs::read(&path).unwrap();
                assert!(
                    matches!(
                        select_android_database(dir),
                        Err(AndroidDatabaseError::InvalidDatabase)
                    ),
                    "{name} {table}"
                );
                assert_eq!(fs::read(&path).unwrap(), before);
                assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
                assert_eq!(
                    publication_marker(&read_only(&path).unwrap()).unwrap(),
                    None
                );

                // A user correction preserves both profiles and allows a full retry.
                Connection::open(&path)
                    .unwrap()
                    .execute(
                        &format!("UPDATE {table} SET name='Офис' WHERE device_model='A3954'"),
                        [],
                    )
                    .unwrap();
                let selected = select_android_database(dir).unwrap();
                let merged = crate::storage::merge_legacy_profiles(
                    &selected.path,
                    &dir.join(PROFILE_BACKUP),
                    &dir.join("profiles.json"),
                )
                .unwrap();
                assert_eq!(merged.imported, 2);
            }
        }
    }

    #[test]
    fn explicit_choice_checks_profile_keys_only_for_a_migration_source() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        for (name, legacy) in [(ACTIVE, true), (RECOVERED, false)] {
            let db = fixture(&dir.join(name));
            db.execute(PROFILE_COLLISION, []).unwrap();
            mark_publication(&db, legacy).unwrap();
        }
        let originals = || [ACTIVE, RECOVERED].map(|name| fs::read(dir.join(name)).unwrap());
        let before = originals();
        let choices = android_database_candidates(dir).unwrap();
        let choice = |name| choices.iter().find(|item| item.name == name).unwrap();
        assert!(matches!(
            recover_android_database(dir, choice(ACTIVE)),
            Err(AndroidDatabaseError::InvalidDatabase)
        ));
        assert_eq!(originals(), before);
        assert!(!dir.join(SELECTED).exists());
        let selected = recover_android_database(dir, choice(RECOVERED)).unwrap();
        assert!(!selected.legacy_profiles);
        assert_eq!(originals(), before);
        assert_eq!(select_android_database(dir).unwrap(), selected);
    }

    #[test]
    fn retained_profile_keys_are_checked_before_publication_and_before_merge() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let source = dir.join(LEGACY);
        let backup = dir.join(PROFILE_BACKUP);
        let target = dir.join("profiles.json");
        insert(&fixture(&source), "SoundcoreA3954");
        fixture(&backup).execute(PRESET_COLLISION, []).unwrap();
        let before = fs::read(&backup).unwrap();
        assert!(matches!(
            crate::storage::merge_legacy_profiles(&source, &backup, &target),
            Err(crate::storage::ProfileMigrationError::Store(
                openscl4_profiles::ProfileStoreError::DuplicateKey
            ))
        ));
        assert!(matches!(
            select_android_database(dir),
            Err(AndroidDatabaseError::InvalidDatabase)
        ));
        assert_eq!(fs::read(&backup).unwrap(), before);
        assert!(!dir.join(ACTIVE).exists());
        assert!(!target.exists());
    }

    #[test]
    fn a_valid_retained_snapshot_takes_priority_and_reopening_skips_the_merge() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let backup = dir.join(PROFILE_BACKUP);
        fixture(&dir.join(LEGACY))
            .execute(PROFILE_COLLISION, [])
            .unwrap();
        fixture(&backup).execute_batch(
            "INSERT INTO equalizer_profile(device_model,name,volume_adjustments)
             VALUES ('SoundcoreA3954','Дом','[1]');
             INSERT INTO quick_preset(device_model,name,fields) VALUES ('A3954','Дом',jsonb('[]'));",
        ).unwrap();
        let before = fs::read(&backup).unwrap();
        let selected = select_android_database(dir).unwrap();
        let merged = crate::storage::merge_legacy_profiles(
            &selected.path,
            &backup,
            &dir.join("profiles.json"),
        )
        .unwrap();
        assert_eq!(
            merged.imported, 2,
            "profiles and presets have distinct keys"
        );
        assert_eq!(fs::read(&backup).unwrap(), before);
        // A later restore of a damaged backup must not invalidate an already
        // published catalog. Android decides when a profile retry is needed.
        fs::write(&backup, b"interrupted restore").unwrap();
        assert_eq!(select_android_database(dir).unwrap(), selected);
    }

    #[test]
    fn a_completed_profile_import_does_not_depend_on_the_backup_on_first_catalog_use() {
        for marker in [
            r#"{"schemaVersion":1,"imported":true}"#,
            r#"{"schemaVersion":2,"imported":true}"#,
            r#"{"schemaVersion":2}"#,
        ] {
            for name in [LEGACY, ACTIVE] {
                let root = tempfile::tempdir().unwrap();
                let dir = root.path();
                let source = dir.join(name);
                let backup = dir.join(PROFILE_BACKUP);
                let store = dir.join("profiles.json");
                let status = dir.join("profiles-migration.json");
                insert(&fixture(&source), "SoundcoreA3954");
                crate::storage::merge_legacy_profiles(&source, &backup, &store).unwrap();
                fs::write(&status, marker).unwrap();
                fs::write(&backup, b"truncated backup").unwrap();
                let profile_files =
                    || [&store, &status, &backup].map(|file| fs::read(file).unwrap());
                let before = profile_files();
                let selected = select_android_database(dir).expect("completed profile import");
                assert_eq!(model(&selected.path), "SoundcoreA3954");
                assert_eq!(select_android_database(dir).unwrap(), selected);
                assert_eq!(profile_files(), before);
            }
        }
    }

    #[test]
    fn profile_import_requires_a_complete_marker_and_a_readable_store_to_skip_validation() {
        let complete = Some(r#"{"schemaVersion":2,"imported":true}"#);
        for (marker, store_state) in [
            (None, "valid"),
            (Some("not json"), "valid"),
            (Some("[2,true]"), "valid"),
            (Some(r#"{"schemaVersion":2,"imported":null}"#), "valid"),
            (Some(r#"{"schemaVersion":1,"schemaVersion":2}"#), "valid"),
            (Some(r#"{"schemaVersion":1,"imported":false}"#), "valid"),
            (Some(r#"{"schemaVersion":3,"imported":true}"#), "valid"),
            (Some(r#"{"schemaVersion":2,"unknown":true}"#), "valid"),
            (complete, "missing"),
            (complete, "damaged"),
        ] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path();
            let source = dir.join(LEGACY);
            let original = fixture(&source);
            original.execute(PRESET_COLLISION, []).unwrap();
            drop(original);
            let before = fs::read(&source).unwrap();
            if let Some(marker) = marker {
                fs::write(dir.join("profiles-migration.json"), marker).unwrap();
            }
            let store = dir.join("profiles.json");
            if store_state == "valid" {
                openscl4_profiles::ProfileStore::new(&store)
                    .replace(&openscl4_profiles::ProfileSnapshot::default())
                    .unwrap();
            } else if store_state == "damaged" {
                fs::write(&store, b"{}").unwrap();
            }
            assert!(
                matches!(
                    select_android_database(dir),
                    Err(AndroidDatabaseError::InvalidDatabase)
                ),
                "{marker:?} {store_state}"
            );
            assert_eq!(fs::read(&source).unwrap(), before);
            assert!(!dir.join(ACTIVE).exists());
        }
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
            ("02:00:00:00:00:aa", "SoundcoreA3954", 0),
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
