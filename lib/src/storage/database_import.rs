//! Explicit, no-clobber import of the CLI SQLite database.
//!
//! This path is independent of Desktop's versioned profile migration. The
//! source is never migrated, and a complete SQLite backup is validated before
//! it can become the database used by the CLI.

use std::{fs, io, path::Path};

use macaddr::MacAddr6;
use rusqlite::{Connection, MAIN_DB, OpenFlags};
use tempfile::NamedTempFile;
use thiserror::Error;

use super::migration;

#[derive(Debug, Error)]
pub enum DatabaseImportError {
    #[error("source and destination must be different database files")]
    SameFile,
    #[error("the destination database already exists; it was not replaced")]
    DestinationExists,
    #[error("the destination has an existing SQLite journal sidecar; no files were replaced")]
    DestinationSidecarExists,
    #[error("the source is not an existing regular database file")]
    SourceNotFile,
    #[error("unsupported source database schema version {0}")]
    UnsupportedSchema(u32),
    #[error("the source database schema does not match the supported SQLite schema")]
    InvalidSchema,
    #[error("the source database contains invalid {0}")]
    InvalidData(&'static str),
    #[error("database import I/O failed")]
    Io(#[from] io::Error),
    #[error("the source database could not be backed up or validated")]
    Sqlite(#[from] rusqlite::Error),
}

/// Copies a user-selected 1.x SQLite database to a new CLI path. The source
/// and its committed WAL records are read via SQLite's online backup API.
/// The staged file is kept on the destination filesystem, so publication can
/// never replace a file created concurrently or expose an incomplete backup.
/// A retry is refused once the destination exists, including after later edits.
/// This operation performs blocking I/O.
pub fn import_cli_database(source: &Path, destination: &Path) -> Result<(), DatabaseImportError> {
    if !source.is_file() {
        return Err(DatabaseImportError::SourceNotFile);
    }
    let source = fs::canonicalize(source)?;
    if fs::canonicalize(destination).is_ok_and(|path| path == source) {
        return Err(DatabaseImportError::SameFile);
    }
    ensure_vacant(destination)?;
    let directory = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(directory)?;
    let staged = prepare_snapshot(&source, directory)?;
    publish_snapshot(staged, destination)
}

fn path_present(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn ensure_vacant(destination: &Path) -> Result<(), DatabaseImportError> {
    if path_present(destination)? {
        return Err(DatabaseImportError::DestinationExists);
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut sidecar = destination.as_os_str().to_os_string();
        sidecar.push(suffix);
        if path_present(Path::new(&sidecar))? {
            return Err(DatabaseImportError::DestinationSidecarExists);
        }
    }
    Ok(())
}

fn prepare_snapshot(source: &Path, directory: &Path) -> Result<NamedTempFile, DatabaseImportError> {
    let staged = NamedTempFile::new_in(directory)?;
    let source = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.backup(MAIN_DB, staged.path(), None)?;
    drop(source);
    {
        // Make the staged database a self-contained main file; do not publish
        // an SQLite database that depends on a differently named WAL sidecar.
        let connection =
            Connection::open_with_flags(staged.path(), OpenFlags::SQLITE_OPEN_READ_WRITE)?;
        let version = migration::schema_version(&connection)?;
        if version != migration::current_schema_version() {
            return Err(DatabaseImportError::UnsupportedSchema(version));
        }
        validate_schema(&connection)?;
        validate_records(&connection)?;
        let mode: String =
            connection.query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))?;
        if mode != "delete" {
            return Err(DatabaseImportError::InvalidData("journal mode"));
        }
    }
    staged.as_file().sync_all()?;
    Ok(staged)
}

fn publish_snapshot(staged: NamedTempFile, destination: &Path) -> Result<(), DatabaseImportError> {
    // Recheck sidecars and conflicts after the potentially slow snapshot. The
    // final no-clobber publication is what closes the destination-file race.
    ensure_vacant(destination)?;
    match staged.persist_noclobber(destination) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
            Err(DatabaseImportError::DestinationExists)
        }
        Err(error) => Err(error.error.into()),
    }
}

/// Stored schema SQL differs in insignificant whitespace and comments between
/// equivalent 1.x builds. Keep SQL literal bytes, but ignore casing, whitespace
/// and line comments outside them.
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

fn schema(connection: &Connection) -> rusqlite::Result<Vec<SchemaEntry>> {
    let mut query = connection.prepare("SELECT type, name, tbl_name, sql FROM sqlite_schema WHERE substr(name, 1, 7) != 'sqlite_' ORDER BY type, name")?;
    query
        .query_map([], |row| {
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

fn validate_schema(connection: &Connection) -> Result<(), DatabaseImportError> {
    let mut expected = Connection::open_in_memory()?;
    migration::initialize(&mut expected)?;
    if schema(connection)? != schema(&expected)? {
        return Err(DatabaseImportError::InvalidSchema);
    }
    let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err(DatabaseImportError::InvalidData("SQLite integrity"));
    }
    Ok(())
}

fn validate_records(connection: &Connection) -> Result<(), DatabaseImportError> {
    // Preserve raw model codes and profile keys, even if a model is no longer
    // registered. The data is not reserialized or rewritten during import.
    let mut devices =
        connection.prepare("SELECT mac_address, model, is_demo FROM paired_device")?;
    let mut rows = devices.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>(0)?.parse::<MacAddr6>().is_err()
            || row.get::<_, String>(1)?.is_empty()
            || !matches!(row.get::<_, i64>(2)?, 0 | 1)
        {
            return Err(DatabaseImportError::InvalidData("saved device record"));
        }
    }
    let mut profiles =
        connection.prepare("SELECT device_model, volume_adjustments FROM equalizer_profile")?;
    let mut rows = profiles.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>(0)?.is_empty()
            || serde_json::from_str::<Vec<i16>>(&row.get::<_, String>(1)?).is_err()
        {
            return Err(DatabaseImportError::InvalidData("equalizer profile"));
        }
    }
    let mut presets =
        connection.prepare("SELECT device_model, name, json(fields) FROM quick_preset")?;
    let mut rows = presets.query([])?;
    while let Some(row) = rows.next()? {
        // Validate the same semantic rules as the shared profile store. The SQLite
        // primary key already guarantees uniqueness; unknown nonempty setting IDs
        // and duplicate fields are intentionally retained without reserialization.
        let fields = serde_json::from_str::<Vec<openscl4_profiles::QuickPresetField>>(
            &row.get::<_, String>(2)?,
        )
        .map_err(|_| DatabaseImportError::InvalidData("quick preset"))?;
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
            .map_err(|_| DatabaseImportError::InvalidData("quick preset"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interruption_before_publication_and_concurrent_destination_do_not_replace_data() {
        let directory = tempfile::tempdir().expect("isolated database directory");
        let source = directory.path().join("source.sqlite");
        let destination = directory.path().join("destination.sqlite");
        let mut connection = Connection::open(&source).expect("source database");
        migration::initialize(&mut connection).expect("source schema");
        drop(connection);
        let staged = prepare_snapshot(&source, directory.path()).expect("complete snapshot");
        assert!(!destination.exists());
        let path = staged.path().to_owned();
        drop(staged); // cancellation before publication cannot activate the staged file
        assert!(!path.exists());
        assert!(!destination.exists());
        let staged = prepare_snapshot(&source, directory.path()).expect("retry backup");
        fs::write(&destination, b"newer data").expect("another process publishes its database");
        assert!(matches!(
            publish_snapshot(staged, &destination),
            Err(DatabaseImportError::DestinationExists)
        ));
        assert_eq!(
            fs::read(&destination).expect("existing content unchanged"),
            b"newer data"
        );
    }
}
