use std::{fs, io, path::Path};

use openscl4_models::registry;
use openscl4_profiles::{
    EqualizerProfile, ProfileKey, ProfileLibrary, ProfileSnapshot, ProfileStore, ProfileStoreError,
    QuickPreset,
};
use rusqlite::{Connection, MAIN_DB, OpenFlags};
use tempfile::NamedTempFile;
use thiserror::Error;

/// Which snapshot is active after migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileMigrationOutcome {
    Imported,
    AlreadyActive,
}

/// How many 1.x records a merge added to the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProfileMergeOutcome {
    /// The records whose model and name were not in the store yet. A record the store already has is kept as
    /// the store has it, so it is not counted here.
    pub imported: usize,
}

#[derive(Debug, Error)]
pub enum ProfileMigrationError {
    #[error("legacy database, retained backup, and destination must be distinct files")]
    OverlappingPaths,
    #[error("legacy profile migration I/O failed")]
    Io(#[from] io::Error),
    #[error("legacy profile database could not be read or backed up")]
    Sqlite(#[from] rusqlite::Error),
    #[error("a legacy profile or preset contains invalid data")]
    InvalidRecord(#[from] serde_json::Error),
    #[error(transparent)]
    Store(#[from] ProfileStoreError),
}

/// Imports 1.x profiles from a caller-selected SQLite database into a versioned store.
///
/// The backup path is owned by this migration. A retained backup from an interrupted attempt supplies the
/// exact snapshot on retry, even when the source has since gone. Publishing the complete destination file
/// activates the imported snapshot; the caller records its own migration completion marker, because a store
/// can also exist before the migration (see [`merge_legacy_profiles`]). This function performs blocking
/// filesystem and database operations.
///
/// The signature is the one #180 published, but the imported keys deliberately changed with the shared
/// versioned store: they name a model by the public code both clients resolve through [`registry::by_code`],
/// so a 1.x storage name of a known model is mapped to that code (`SoundcoreA3954` -> `A3954`), while an
/// unrecognized value is kept verbatim instead of being renamed. [`merge_legacy_profiles`] writes the same
/// key contract, so both entry points produce resolvable records; the Android migration (#274) merges on
/// this contract after #273.
pub fn migrate_legacy_profiles(
    source: &Path,
    backup: &Path,
    destination: &Path,
) -> Result<ProfileMigrationOutcome, ProfileMigrationError> {
    ensure_distinct(source, backup, destination)?;

    let store = ProfileStore::new(destination);
    if store.load()?.is_some() {
        return Ok(ProfileMigrationOutcome::AlreadyActive);
    }

    let snapshot = get_or_create_backup(source, backup)?;
    if store.create_if_absent(&snapshot)? {
        Ok(ProfileMigrationOutcome::Imported)
    } else {
        // Another process completed the migration while this one was preparing the snapshot.
        store
            .load()?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(ProfileMigrationOutcome::AlreadyActive)
    }
}

/// Merges the 1.x profiles and presets into the versioned store, keeping the records it already has.
///
/// The first start of a client that is upgraded from OpenSCL4 1.x can find a store an earlier 2.0 build wrote
/// before this migration existed. Such a store is not a completed migration: this function adds the 1.x
/// records whose model and name are missing and keeps every record the store already has, so the 2.0 data
/// wins a conflict and stays resolvable. The merged store is validated and published atomically; the source
/// and the retained snapshot are only read.
///
/// The merged keys follow the same model-code contract as [`migrate_legacy_profiles`]. A retained backup
/// supplies the snapshot when an earlier attempt was interrupted before the source was copied, or when the
/// source has since gone. This function performs blocking filesystem and database operations and must be
/// called off the UI thread. Concurrent writers of the destination file are serialized by the store itself
/// within one process: the source and its retained snapshot are read outside that lock, and the merge
/// re-reads the latest committed library inside the store's serialized read-modify-write instead of
/// publishing a library read earlier. The publication replaces the file atomically, so a failed write
/// leaves the committed file as it was; there is no rollback of an earlier step. A second process writing
/// the same file is outside this contract.
pub fn merge_legacy_profiles(
    source: &Path,
    backup: &Path,
    destination: &Path,
) -> Result<ProfileMergeOutcome, ProfileMigrationError> {
    ensure_distinct(source, backup, destination)?;

    let store = ProfileStore::new(destination);
    // The store is read before the source so a store that cannot be read is reported as its own cause and
    // neither the source nor a retained copy is touched. The merge below re-reads the latest committed
    // library inside the store's serialized read-modify-write instead of relying on this earlier read.
    store.load_library()?;
    // The source is read and retained outside the store lock so a slow database copy does not block
    // clients that change the destination store.
    let legacy = get_or_create_backup(source, backup)?;
    let mut imported = 0;
    store.update_library(|current| {
        let mut merged = current
            .map(|versioned| versioned.library.clone())
            .unwrap_or_default();
        imported = merge_missing(&mut merged, legacy);
        if imported > 0 || current.is_none() {
            Some(merged)
        } else {
            None
        }
    })?;
    Ok(ProfileMergeOutcome { imported })
}

/// Rejects paths that would make the migration read or overwrite its own files.
fn ensure_distinct(
    source: &Path,
    backup: &Path,
    destination: &Path,
) -> Result<(), ProfileMigrationError> {
    if source == backup || source == destination || backup == destination {
        return Err(ProfileMigrationError::OverlappingPaths);
    }
    Ok(())
}

/// Adds the 1.x records whose model and name the store does not have yet, and counts them.
///
/// A record whose key the store already carries — live or deleted through the
/// 2.0 store — is left alone: a repeated merge neither overwrites newer values
/// nor resurrects a deleted profile or preset.
fn merge_missing(library: &mut ProfileLibrary, legacy: ProfileSnapshot) -> usize {
    let mut imported = 0;
    for profile in legacy.equalizer_profiles {
        if library
            .snapshot
            .equalizer_profiles
            .iter()
            .all(|stored| !same_profile_key(&stored.key, &profile.key))
            && !library
                .deleted_equalizer_profiles
                .iter()
                .any(|deleted| same_profile_key(deleted, &profile.key))
        {
            library.snapshot.equalizer_profiles.push(profile);
            imported += 1;
        }
    }
    for preset in legacy.quick_presets {
        if library
            .snapshot
            .quick_presets
            .iter()
            .all(|stored| !same_profile_key(&stored.key, &preset.key))
            && !library
                .deleted_quick_presets
                .iter()
                .any(|deleted| same_profile_key(deleted, &preset.key))
        {
            library.snapshot.quick_presets.push(preset);
            imported += 1;
        }
    }
    imported
}

/// Whether two stored keys name the same model and record, including 1.x model spellings.
///
/// A store can still carry a key written with the raw 1.x spelling (`SoundcoreA3954`)
/// while a merge normalizes the legacy key to the public code (`A3954`). Both name
/// the same record, so a live or deleted raw key blocks the merge exactly like the
/// normalized key does.
fn same_profile_key(left: &ProfileKey, right: &ProfileKey) -> bool {
    left.name == right.name && stored_model_code(&left.model) == stored_model_code(&right.model)
}

fn get_or_create_backup(
    source: &Path,
    backup: &Path,
) -> Result<ProfileSnapshot, ProfileMigrationError> {
    if backup.try_exists()? {
        let retained = fs::canonicalize(backup)?;
        if fs::canonicalize(source).is_ok_and(|source| source == retained) {
            return Err(ProfileMigrationError::OverlappingPaths);
        }
        return read_snapshot(backup);
    }

    let directory = backup
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let staged = NamedTempFile::new_in(directory)?;
    let source = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.backup(MAIN_DB, staged.path(), None)?;

    let snapshot = read_snapshot(staged.path())?;
    staged.as_file().sync_all()?;
    match staged.persist_noclobber(backup) {
        Ok(_) => Ok(snapshot),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => read_snapshot(backup),
        Err(error) => Err(error.error.into()),
    }
}

fn read_snapshot(path: &Path) -> Result<ProfileSnapshot, ProfileMigrationError> {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    checked_profile_snapshot(&connection)
}

/// Validate the complete set of public model keys before either publishing a
/// snapshot or merging a retained one. Two different SQLite keys can normalize
/// to the same profile or preset; merge_missing must not silently pick one.
pub(super) fn checked_profile_snapshot(
    connection: &Connection,
) -> Result<ProfileSnapshot, ProfileMigrationError> {
    let mut snapshot = ProfileSnapshot::default();
    let mut profiles = connection.prepare(
        "SELECT device_model, name, volume_adjustments FROM equalizer_profile ORDER BY device_model, name",
    )?;
    let mut profile_rows = profiles.query([])?;
    while let Some(row) = profile_rows.next()? {
        snapshot.equalizer_profiles.push(EqualizerProfile {
            key: ProfileKey {
                model: model_key(row.get(0)?),
                name: row.get(1)?,
            },
            volume_adjustments: serde_json::from_str(&row.get::<_, String>(2)?)?,
        });
    }

    let mut presets = connection.prepare(
        "SELECT device_model, name, json(fields) FROM quick_preset ORDER BY device_model, name",
    )?;
    let mut preset_rows = presets.query([])?;
    while let Some(row) = preset_rows.next()? {
        snapshot.quick_presets.push(QuickPreset {
            key: ProfileKey {
                model: model_key(row.get(0)?),
                name: row.get(1)?,
            },
            fields: serde_json::from_str(&row.get::<_, String>(2)?)?,
        });
    }
    snapshot.validate()?;
    Ok(snapshot)
}

/// The store names a model by the public code both clients resolve through [`registry::by_code`], while 1.x
/// kept the storage enum name with its `Soundcore` prefix. Only a known model gets that code; a value the
/// registry does not resolve is kept verbatim, so a record of a model this build does not know is not renamed
/// or dropped.
///
/// This is the same rule for every caller that persisted a model spelling: the import below writes its keys
/// with it, and a client that stored a model name (the Android Room quick-preset slot) resolves that name
/// against the store with it. Stripping the prefix is idempotent, so a key written before or after the
/// normalization resolves the same way.
pub fn stored_model_code(model: &str) -> &str {
    let Some(code) = model.strip_prefix("Soundcore") else {
        return model;
    };
    if registry::by_code(code).is_some() {
        code
    } else {
        model
    }
}

/// The store key of a model spelling read from the legacy database.
fn model_key(model: String) -> String {
    stored_model_code(&model).to_owned()
}
