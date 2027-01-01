//! The first-start import of the OpenSCL4 1.x equalizer profiles and quick presets.
//!
//! The 1.x client kept them in its own SQLite database next to the configuration; the window keeps
//! them in a versioned `profiles.json`. The first desktop start imports the former into the latter through the
//! shared atomic migration (`openscl4_lib::storage`, decided in #139/#180): the source is copied with
//! SQLite's backup API without being changed, the retained copy is written before the store is activated, and
//! the complete store file is published in one rename.
//!
//! A completed import is recorded by [`MARKER_FILE`], which is separate from the store: the window wrote
//! `profiles.json` before this import existed, so an existing store is not proof that the 1.x data was
//! carried over. While the marker is absent the import merges into the store: 1.x records whose model and
//! name are missing are added, and a record the 2.0 store already has wins the conflict and stays exactly as
//! the user saved it, so an update never replaces newer data. The merged store is validated and published
//! atomically; the marker is written after it through a temporary file and one rename, and its version is read
//! before its shape, so a marker a newer build wrote is reported as unsupported instead of being taken for a
//! partial one and overwritten. A start interrupted before the marker repeats the merge, which adds nothing
//! that exists. The store is published before the marker and never removed to undo it, so a marker that could
//! not be written leaves an unfinished import: the published records are kept, the library is not activated,
//! and the next start records the marker after the idempotent merge. A retained snapshot from an interrupted
//! start finishes the import even when the source has since gone.
//!
//! A failed import activates nothing: the source and any retained copy stay as they are, the reason becomes
//! the library's stable code on the card, and the profile and preset areas stay read-only until the next
//! start retries. No 1.x file is deleted or rewritten.
//!
//! Only profiles and presets move. The saved devices stay in the same `database.sqlite` and the theme,
//! scale, window behaviour and card order stay in the release client's own configuration file, which this
//! module never opens for writing: the platform client keeps owning them ([ADR-0003], #139).
//!
//! [ADR-0003]: https://github.com/SckraT/OpenSCL4/blob/master/docs/adr/0003-separate-application-identity.md

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use openscl4_lib::storage::{ProfileMigrationError, merge_legacy_profiles};
use openscl4_profiles::ProfileStore;
use serde::Serialize;

/// The SQLite database the 1.x client keeps its saved devices, equalizer profiles and quick presets in,
/// under the configuration directory. The desktop client keeps reading its devices from it.
pub(super) const DATABASE_FILE: &str = "database.sqlite";

/// The unmodified 1.x snapshot the import retains before it activates the store, for recovery and retry.
pub(super) const BACKUP_FILE: &str = "legacy-profiles.sqlite";

/// The versioned 2.0 store the window's save/apply path opens after the import.
pub(super) const STORE_FILE: &str = "profiles.json";

/// The marker that records a completed import. It is separate from the store because the window wrote
/// `profiles.json` before the import existed, so the store alone cannot say whether the 1.x data was carried
/// over.
pub(super) const MARKER_FILE: &str = "profiles-migration.json";

/// The marker format this build completes and understands.
const MARKER_SCHEMA_VERSION: u32 = 1;

/// What the first start did with the 1.x data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// There is no 1.x database and no retained snapshot: a fresh installation, so there is nothing to carry
    /// over and no file is created.
    NoSource,
    /// The 1.x profiles and presets were merged into the store and the import is marked complete.
    Imported,
    /// An earlier start completed the import, so neither the source nor the store is read again.
    AlreadyActive,
}

/// Why the first start could not activate the imported store. The variant is the stable code the card shows;
/// [`run`] logs the detailed cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    /// The fixed source, retained copy and store paths overlapped. The caller cannot construct this, so it is
    /// reported instead of treated as a success.
    OverlappingPaths,
    /// The retained copy could not be created, or a fixed path could not be checked.
    Io,
    /// The completion marker is unreadable, or from a newer format. It is kept; removing it repeats the
    /// import, which adds only the records the store does not have.
    Marker,
    /// The merged store was published atomically, but its completion marker could not be written. The import
    /// is unfinished: the library is not activated, the published records are kept, and the next start repeats
    /// the idempotent merge and records the marker.
    Incomplete,
    /// The 1.x database could not be cached and read.
    Sqlite,
    /// The retained snapshot cannot be read or contains invalid data, so the import waits instead of replacing
    /// it. Removing the corrupt `legacy-profiles.sqlite` lets the next start copy the source again; the source
    /// itself is untouched.
    RetainedSnapshot,
    /// A 1.x record contains data the versioned store cannot represent.
    InvalidRecord,
    /// The versioned store could not be read or written.
    Store,
}

impl Error {
    /// The stable code the card shows, matching the window's other library failure codes.
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::OverlappingPaths => "ProfileMigration(OverlappingPaths)",
            Self::Io => "ProfileMigration(Io)",
            Self::Marker => "ProfileMigration(Marker)",
            Self::Incomplete => "ProfileMigration(Incomplete)",
            Self::Sqlite => "ProfileMigration(Sqlite)",
            Self::RetainedSnapshot => "ProfileMigration(RetainedSnapshot)",
            Self::InvalidRecord => "ProfileMigration(InvalidRecord)",
            Self::Store => "ProfileMigration(Store)",
        }
    }
}

/// The versioned store the window opens, whether or not the import ran.
pub(super) fn destination(config_dir: &Path) -> PathBuf {
    config_dir.join(STORE_FILE)
}

/// The import state of the completion marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Completion {
    /// No marker, or one an interrupted write left partial: the merge runs again, adding only what is missing.
    Pending,
    /// This build completed the import.
    Completed,
    /// A marker of a newer format: it is reported instead of being overwritten or ignored.
    Unsupported(u64),
}

/// Imports the 1.x profiles and quick presets on the first start under `config_dir`.
///
/// A missing marker means the import has not completed, so it merges into the store: a store an earlier 2.0
/// build wrote keeps its records and gains only the missing 1.x ones. The source is opened read-only; the
/// retained copy is written before the store is published, and the store is published atomically by the
/// shared merge. The completion marker is recorded only after that publication, so a store whose marker could
/// not be written is an incomplete import: the records stay published and the next start repeats the
/// idempotent merge and records the marker. A source that has gone together with a retained snapshot still
/// completes an interrupted import; only when neither exists is this a fresh installation. A completed marker
/// is verified against the store it records: a missing store is repaired from the retained snapshot, while a
/// store that cannot be read is reported and never replaced. This performs blocking filesystem and database
/// work, so the client calls it once before showing the window.
pub(super) fn run(config_dir: &Path) -> Result<Outcome, Error> {
    run_with(config_dir, record_completion)
}

/// [`run`] with the completion record as a parameter, so a test can make the marker publication fail after
/// the store is already active. Production always passes [`record_completion`].
pub(super) fn run_with(
    config_dir: &Path,
    record: impl FnOnce(&Path) -> io::Result<()>,
) -> Result<Outcome, Error> {
    let marker = config_dir.join(MARKER_FILE);
    match completion(&marker)? {
        Completion::Completed => {
            // The marker records that the store held the imported records, but the store can have been removed
            // or damaged since. A completed import without a readable store is repaired from the retained
            // snapshot instead of opening an empty writable library that would block the import on its first
            // save. A store that exists but cannot be read is reported by the merge, which never replaces it.
            match ProfileStore::new(destination(config_dir)).load() {
                Ok(Some(_)) => return Ok(Outcome::AlreadyActive),
                Ok(None) => tracing::warn!(
                    "the completed 1.x profile import has no active store; repairing it from the retained snapshot"
                ),
                Err(error) => tracing::warn!(
                    "the completed 1.x profile import has an unreadable store; repairing it: {error}"
                ),
            }
        }
        Completion::Unsupported(version) => {
            tracing::warn!("the 1.x profile import marker has unsupported version {version}");
            return Err(Error::Marker);
        }
        Completion::Pending => {}
    }
    let source = config_dir.join(DATABASE_FILE);
    let backup = config_dir.join(BACKUP_FILE);
    let source_exists = match source.try_exists() {
        Ok(exists) => exists,
        Err(error) => {
            tracing::warn!("could not check for the 1.x database: {error}");
            return Err(Error::Io);
        }
    };
    let backup_exists = match backup.try_exists() {
        Ok(exists) => exists,
        Err(error) => {
            tracing::warn!("could not check for the retained snapshot: {error}");
            return Err(Error::Io);
        }
    };
    if !source_exists && !backup_exists {
        // Nothing to carry over: a fresh installation, or a store the window saved before the import existed
        // without a 1.x database. No store and no marker are created.
        return Ok(Outcome::NoSource);
    }
    match merge_legacy_profiles(&source, &backup, &destination(config_dir)) {
        Ok(merged) => {
            tracing::info!(
                imported = merged.imported,
                "merged the 1.x equalizer profiles and quick presets"
            );
            // The store is published atomically before its completion is recorded. A marker that cannot be
            // written therefore means the import is unfinished, not completed: the store is kept on disk and
            // the next start repeats the merge, which adds nothing that exists, and records the marker. The
            // library stays unavailable instead of opening records the completion does not cover.
            if let Err(error) = record(&marker) {
                tracing::warn!(
                    "could not record the completed 1.x profile import; the next start retries it: {error}"
                );
                return Err(Error::Incomplete);
            }
            Ok(Outcome::Imported)
        }
        Err(error) => {
            tracing::warn!(
                "the 1.x equalizer profiles and quick presets were not imported: {error}"
            );
            Err(cause(&error, backup_exists))
        }
    }
}

/// Reads the completion marker. A missing or partially written marker means the import is still pending.
///
/// The version is read before the rest of the marker's shape, so a marker a newer build wrote with a different
/// shape is reported as unsupported instead of being taken for a partial one and overwritten by the merge.
fn completion(marker: &Path) -> Result<Completion, Error> {
    let text = match fs::read_to_string(marker) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Completion::Pending),
        Err(error) => {
            tracing::warn!("could not read the 1.x profile import marker: {error}");
            return Err(Error::Marker);
        }
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        // A partial marker from an interrupted write says nothing: the merge is idempotent and rewrites it.
        return Ok(Completion::Pending);
    };
    let Some(version) = value
        .get("schema_version")
        .and_then(serde_json::Value::as_u64)
    else {
        // A marker of a shape this build cannot date is repaired like a partial one.
        return Ok(Completion::Pending);
    };
    if version == u64::from(MARKER_SCHEMA_VERSION) {
        Ok(Completion::Completed)
    } else {
        Ok(Completion::Unsupported(version))
    }
}

/// Records that the store now holds the imported records.
///
/// The marker is written through a temporary file and published with one rename, like the store it records,
/// so a crash leaves either the previous marker or the complete one, never a half-written file.
fn record_completion(marker: &Path) -> io::Result<()> {
    let text = serde_json::to_string(&Marker {
        schema_version: MARKER_SCHEMA_VERSION,
    })
    .map_err(io::Error::other)?;
    let directory = marker
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(directory)?;
    temporary.write_all(text.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(marker).map_err(|error| error.error)?;
    Ok(())
}

/// The version of the completion marker this build writes.
#[derive(Serialize)]
struct Marker {
    schema_version: u32,
}

/// The shared merge's typed cause, reduced to the stable variant the card shows.
///
/// The shared import reads the retained snapshot before the source, so an unreadable database or an invalid
/// record with a retained snapshot on disk is that snapshot: the source is left untouched and the reason names
/// the retained copy. Without a retained snapshot the cause is the source or the store it could not read.
fn cause(error: &ProfileMigrationError, retained_exists: bool) -> Error {
    match error {
        ProfileMigrationError::OverlappingPaths => Error::OverlappingPaths,
        ProfileMigrationError::Io(_) => Error::Io,
        ProfileMigrationError::Sqlite(_) if retained_exists => Error::RetainedSnapshot,
        ProfileMigrationError::Sqlite(_) => Error::Sqlite,
        ProfileMigrationError::InvalidRecord(_) if retained_exists => Error::RetainedSnapshot,
        ProfileMigrationError::InvalidRecord(_) => Error::InvalidRecord,
        ProfileMigrationError::Store(_) => Error::Store,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, io};

    use openscl4_lib::{
        DeviceModel,
        storage::{ProfileMigrationError, SqliteDatabase, merge_legacy_profiles},
    };
    use openscl4_profiles::{PresetValue, ProfileStore, ProfileStoreError};

    use super::fixture::{PRESET, PRESET_GAINS, PROFILE, PROFILE_GAINS, legacy_database};
    use super::*;
    use crate::config::{AppTheme, Config, ContentScale};
    use crate::model::overview::OverviewLayout;
    use crate::presentation::Presentation;

    /// The configuration file the release client keeps its platform settings in.
    fn write_platform_settings(config_dir: &Path) -> std::path::PathBuf {
        let path = config_dir.join("openscl4-config.toml");
        fs::write(
            &path,
            "theme = \"dark\"\n\
             accent = \"rose\"\n\
             contentScale = \"125\"\n\
             overviewLayout = \"equalizer,soundMode,!quickPresets\"\n\
             quickToggles = { SoundcoreA3954 = [\"ldac\"] }\n\
             lastDevice = \"00:00:00:00:00:01\"\n\
             tray = false\n\
             closeToTray = false\n",
        )
        .expect("write the platform settings");
        path
    }

    fn completion_marker(directory: &Path) -> std::path::PathBuf {
        directory.join(MARKER_FILE)
    }

    /// A store the window saved before the import existed, as the base release wrote it.
    fn pre_import_store(directory: &Path) -> ProfileStore {
        let store = ProfileStore::new(destination(directory));
        let mut snapshot = openscl4_profiles::ProfileSnapshot::default();
        snapshot
            .equalizer_profiles
            .push(openscl4_profiles::EqualizerProfile {
                key: openscl4_profiles::ProfileKey {
                    model: "A3954".to_owned(),
                    name: PROFILE.to_owned(),
                },
                volume_adjustments: vec![9],
            });
        snapshot
            .equalizer_profiles
            .push(openscl4_profiles::EqualizerProfile {
                key: openscl4_profiles::ProfileKey {
                    model: "A3004".to_owned(),
                    name: "Другое".to_owned(),
                },
                volume_adjustments: vec![1],
            });
        store
            .replace(&snapshot)
            .expect("write the pre-import store");
        store
    }

    #[test]
    fn a_fresh_installation_has_nothing_to_import_and_creates_no_file() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");

        assert_eq!(run(directory.path()), Ok(Outcome::NoSource));
        assert_eq!(
            fs::read_dir(directory.path())
                .expect("the configuration directory is readable")
                .count(),
            0,
            "a fresh installation must not create the store, the retained copy or the marker"
        );
        assert_eq!(run(directory.path()), Ok(Outcome::NoSource));
    }

    #[test]
    fn the_first_start_imports_the_1_x_profiles_and_presets_without_touching_the_source() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&source));
        let original = fs::read(&source).expect("read the 1.x database");

        assert_eq!(run(directory.path()), Ok(Outcome::Imported));

        assert_eq!(
            fs::read(&source).expect("the 1.x database is still there"),
            original,
            "the import copies the source and never rewrites it"
        );
        assert!(
            directory.path().join(BACKUP_FILE).exists(),
            "the unmodified 1.x snapshot is retained for recovery"
        );
        assert!(
            completion_marker(directory.path()).exists(),
            "the completed import is recorded separately from the store"
        );
        let snapshot = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("read the imported store")
            .expect("the imported store is active");
        assert_eq!(
            (
                snapshot.equalizer_profiles.len(),
                snapshot.quick_presets.len()
            ),
            (2, 1),
            "one import writes every record exactly once"
        );
        // the store names a model by the public code both clients use, not by the 1.x enum name
        let profile = snapshot
            .equalizer_profile("A3954", PROFILE)
            .expect("the imported equalizer profile");
        assert_eq!(profile.volume_adjustments, PROFILE_GAINS.to_vec());
        let preset = snapshot
            .quick_preset("A3954", PRESET)
            .expect("the imported quick preset");
        assert_eq!(preset.fields[0].setting_id, "ambientSoundMode");
        assert_eq!(
            preset.fields[0].value,
            PresetValue::String("Normal".to_owned())
        );
        assert_eq!(preset.fields[1].setting_id, "manualNoiseCanceling");
        assert_eq!(preset.fields[1].value, PresetValue::I32(3));
        assert_eq!(preset.fields[2].setting_id, "volumeAdjustments");
        assert_eq!(
            preset.fields[2].value,
            PresetValue::I16Vec(PRESET_GAINS.to_vec())
        );
        assert!(
            snapshot
                .equalizer_profile("SoundcoreA3954", PROFILE)
                .is_none(),
            "the 1.x storage name is not the store's model key"
        );

        // the saved device stays available in the same database the release client keeps reading
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime");
        let records = runtime.block_on(async {
            let database = SqliteDatabase::new_file(source.clone())
                .await
                .expect("open the 1.x database after the import");
            database
                .fetch_all_paired_devices()
                .await
                .expect("read the saved devices after the import")
        });
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].model, DeviceModel::SoundcoreA3954);
    }

    #[test]
    fn a_store_written_before_the_import_still_gains_the_1_x_records() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        // the window wrote this store before the import existed: it is not proof of a completed import
        let store = pre_import_store(directory.path());

        assert_eq!(run(directory.path()), Ok(Outcome::Imported));

        let merged = store
            .load()
            .expect("read the merged store")
            .expect("active");
        assert_eq!(
            merged
                .equalizer_profile("A3954", PROFILE)
                .expect("the saved 2.0 profile is still there")
                .volume_adjustments,
            [9],
            "the record the 2.0 store already had wins the same model and name"
        );
        assert_eq!(
            merged
                .equalizer_profile("A3004", "Другое")
                .expect("the other 2.0 record is still there")
                .volume_adjustments,
            [1]
        );
        assert_eq!(
            merged
                .equalizer_profile("A3062", PROFILE)
                .expect("the missing 1.x profile was added")
                .volume_adjustments,
            [0, 25]
        );
        assert!(
            merged.quick_preset("A3954", PRESET).is_some(),
            "the missing 1.x quick preset was added"
        );
        assert_eq!(
            (merged.equalizer_profiles.len(), merged.quick_presets.len()),
            (3, 1),
            "only the missing records were added, without duplicates"
        );
        assert!(completion_marker(directory.path()).exists());
    }

    #[test]
    fn a_partial_marker_is_retried_and_repaired() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        fs::write(completion_marker(directory.path()), b"{").expect("write a partial marker");

        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        let marker = fs::read_to_string(completion_marker(directory.path()))
            .expect("the marker was repaired");
        assert!(
            marker.contains("\"schema_version\":1"),
            "a partial marker from an interrupted write is replaced: {marker}"
        );
        assert_eq!(
            ProfileStore::new(destination(directory.path()))
                .load()
                .expect("read the imported store")
                .expect("active")
                .equalizer_profiles
                .len(),
            2
        );
        let leftovers = fs::read_dir(directory.path())
            .expect("the configuration directory is readable")
            .map(|entry| {
                entry
                    .expect("a directory entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .filter(|name| name.starts_with(".tmp"))
            .collect::<Vec<_>>();
        assert!(
            leftovers.is_empty(),
            "the atomic marker write leaves no temporary file: {leftovers:?}"
        );
        assert_eq!(run(directory.path()), Ok(Outcome::AlreadyActive));
    }

    #[test]
    fn a_marker_of_an_unknown_shape_is_repaired() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        // valid JSON, but no version this build can date: a partial/foreign marker is retried and replaced
        fs::write(
            completion_marker(directory.path()),
            br#"{"format":"future"}"#,
        )
        .expect("write a marker of an unknown shape");

        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        let marker = fs::read_to_string(completion_marker(directory.path()))
            .expect("the marker was repaired");
        assert!(marker.contains("\"schema_version\":1"), "{marker}");
        assert_eq!(run(directory.path()), Ok(Outcome::AlreadyActive));
    }

    #[test]
    fn a_completed_marker_with_unknown_fields_is_still_completed() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        let marker = completion_marker(directory.path());
        // this build's version with a field it does not know: the version decides, the field is ignored
        fs::write(&marker, br#"{"schema_version":1,"future":true}"#)
            .expect("write a forward-compatible marker");
        let bytes = fs::read(&marker).expect("read the marker");

        assert_eq!(run(directory.path()), Ok(Outcome::AlreadyActive));
        assert_eq!(
            fs::read(&marker).expect("the marker is kept"),
            bytes,
            "a completed marker is never rewritten by a later start"
        );
    }

    #[test]
    fn a_completed_marker_without_its_store_is_repaired_from_the_retained_snapshot() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&source));
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        let marker = fs::read(completion_marker(directory.path())).expect("read the marker");

        // the store the marker records is gone, and so is the source: the retained snapshot is enough
        fs::remove_file(destination(directory.path())).expect("remove the store");
        fs::remove_file(&source).expect("remove the source");
        assert_eq!(
            run(directory.path()),
            Ok(Outcome::Imported),
            "a completed marker without its store is repaired instead of opening an empty library"
        );

        let snapshot = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("read the repaired store")
            .expect("the repaired store is active");
        assert_eq!(
            snapshot
                .equalizer_profile("A3954", PROFILE)
                .expect("the profile was restored from the retained snapshot")
                .volume_adjustments,
            PROFILE_GAINS.to_vec()
        );
        assert_eq!(
            fs::read(completion_marker(directory.path())).expect("the marker is still there"),
            marker,
            "the completed marker is kept"
        );
        assert_eq!(run(directory.path()), Ok(Outcome::AlreadyActive));
    }

    #[test]
    fn a_completed_marker_with_a_corrupt_store_is_reported_instead_of_activated() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&source));
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        let store = destination(directory.path());
        fs::write(&store, b"{").expect("corrupt the store");
        let marker = fs::read(completion_marker(directory.path())).expect("read the marker");

        assert_eq!(run(directory.path()), Err(Error::Store));
        assert_eq!(
            fs::read(&store).expect("the corrupt store is kept"),
            b"{",
            "a store the marker records is never replaced while it cannot be read"
        );
        assert_eq!(
            fs::read(completion_marker(directory.path())).expect("the marker is kept"),
            marker
        );
        assert_eq!(
            run(directory.path()),
            Err(Error::Store),
            "the repair is retried on every start until the store is fixed"
        );
    }

    /// A mark that cannot be written after the store was published leaves the import incomplete: it is never
    /// reported as imported, the library stays unavailable, and the next start records the missing mark.
    #[test]
    fn a_marker_write_failure_is_an_incomplete_import_instead_of_a_completed_one() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&source));
        let original_source = fs::read(&source).expect("read the 1.x database");

        assert_eq!(
            run_with(directory.path(), |_| Err(io::Error::other(
                "the completion marker cannot be written"
            ))),
            Err(Error::Incomplete),
            "a marker write failure must not be reported as a completed import"
        );
        assert_eq!(Error::Incomplete.code(), "ProfileMigration(Incomplete)");

        // the store was published atomically before the mark, so its data survives the failed start
        let snapshot = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("read the published store")
            .expect("the store was published before the mark");
        assert_eq!(
            (
                snapshot.equalizer_profiles.len(),
                snapshot.quick_presets.len()
            ),
            (2, 1),
            "the merged records are on disk even though the import is not recorded"
        );
        assert!(
            directory.path().join(BACKUP_FILE).exists(),
            "the retained snapshot is kept for recovery and retry"
        );
        assert!(
            !completion_marker(directory.path()).exists(),
            "a failed marker write records nothing"
        );
        assert_eq!(
            fs::read(&source).expect("the source is still there"),
            original_source,
            "a failed marker write neither deletes nor rewrites the source"
        );

        // the next start finishes the import; the published store is not rewritten and stays idempotent
        let published = fs::read(destination(directory.path())).expect("read the published store");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        assert!(
            fs::read_to_string(completion_marker(directory.path()))
                .expect("the completion marker was written on the next start")
                .contains("\"schema_version\":1")
        );
        assert_eq!(
            fs::read(destination(directory.path())).expect("the active store is still there"),
            published,
            "completing the import must not rewrite the already published records"
        );
        assert_eq!(
            run(directory.path()),
            Ok(Outcome::AlreadyActive),
            "a repeat after the completion is idempotent"
        );
        assert_eq!(
            fs::read(&source).expect("the source is still there"),
            original_source
        );
    }

    /// An incomplete import keeps the store a previous 2.0 build wrote, adds only the missing 1.x records and
    /// finishes on the next start without duplicates or a rewrite of the active data.
    #[test]
    fn an_incomplete_import_keeps_the_existing_store_and_its_2_0_records() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&source));
        // the window wrote this store before the import existed; it is not proof of a completed import
        let store = pre_import_store(directory.path());

        assert_eq!(
            run_with(directory.path(), |_| Err(io::Error::other(
                "the completion marker cannot be written"
            ))),
            Err(Error::Incomplete)
        );
        let merged = store
            .load()
            .expect("read the merged store")
            .expect("the merged store is published");
        assert_eq!(
            merged
                .equalizer_profile("A3954", PROFILE)
                .expect("the saved 2.0 profile is still there")
                .volume_adjustments,
            [9],
            "the 2.0 record wins the same model and name"
        );
        assert_eq!(
            merged
                .equalizer_profile("A3004", "Другое")
                .expect("the other 2.0 record is still there")
                .volume_adjustments,
            [1]
        );
        assert!(
            merged.equalizer_profile("A3062", PROFILE).is_some(),
            "the missing 1.x profile was added before the mark"
        );
        assert!(merged.quick_preset("A3954", PRESET).is_some());
        assert_eq!(
            (merged.equalizer_profiles.len(), merged.quick_presets.len()),
            (3, 1),
            "only the missing records were added, without duplicates"
        );
        assert!(
            !completion_marker(directory.path()).exists(),
            "the import is not recorded as complete"
        );

        let published = fs::read(destination(directory.path())).expect("read the published store");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        assert!(completion_marker(directory.path()).exists());
        assert_eq!(
            fs::read(destination(directory.path())).expect("the active store is still there"),
            published,
            "finishing the import must not rewrite the records the 2.0 store had"
        );
        let reopened = store
            .load()
            .expect("read the active store")
            .expect("active");
        assert_eq!(
            (
                reopened.equalizer_profiles.len(),
                reopened.quick_presets.len()
            ),
            (3, 1),
            "the next start adds neither a duplicate nor a rewrite"
        );
    }

    /// An incomplete import whose source and store have gone is rebuilt from the retained snapshot, which the
    /// published store was copied from before the marker failed.
    #[test]
    fn an_incomplete_import_recovers_from_the_retained_snapshot() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&source));
        assert_eq!(
            run_with(directory.path(), |_| Err(io::Error::other(
                "the completion marker cannot be written"
            ))),
            Err(Error::Incomplete)
        );

        // the store and the source have gone since the failed start; the retained snapshot still finishes it
        fs::remove_file(destination(directory.path())).expect("remove the published store");
        fs::remove_file(&source).expect("remove the source");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));

        let snapshot = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("read the repaired store")
            .expect("the repaired store is active");
        assert_eq!(
            snapshot
                .equalizer_profile("A3954", PROFILE)
                .expect("the profile came from the retained snapshot")
                .volume_adjustments,
            PROFILE_GAINS.to_vec()
        );
        assert_eq!(
            snapshot
                .quick_preset("A3954", PRESET)
                .expect("the preset came from the retained snapshot")
                .key
                .name,
            PRESET
        );
        assert!(completion_marker(directory.path()).exists());
        assert_eq!(run(directory.path()), Ok(Outcome::AlreadyActive));
    }

    #[test]
    fn an_unsupported_marker_version_is_reported_and_kept() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));
        let marker = completion_marker(directory.path());
        // a newer build's marker: a different shape and a version this build does not understand
        fs::write(
            &marker,
            br#"{"schema_version":2,"source":"database.sqlite","records":{"profiles":2}}"#,
        )
        .expect("write a newer marker");
        let bytes = fs::read(&marker).expect("read the newer marker");

        assert_eq!(run(directory.path()), Err(Error::Marker));
        assert_eq!(
            fs::read(&marker).expect("the newer marker is kept"),
            bytes,
            "a marker this build does not understand is neither overwritten nor ignored"
        );
        assert!(
            !destination(directory.path()).exists(),
            "an unsupported marker must not activate anything"
        );

        // removing the marker repeats the import, which keeps the store's records and adds what is missing
        fs::remove_file(&marker).expect("remove the newer marker");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        assert!(destination(directory.path()).exists());
    }

    #[test]
    fn the_platform_settings_stay_where_the_release_client_keeps_them() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let settings_path = write_platform_settings(directory.path());
        let settings = fs::read(&settings_path).expect("read the platform settings");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));

        assert_eq!(run(directory.path()), Ok(Outcome::Imported));

        assert_eq!(
            fs::read(&settings_path).expect("the platform settings are still there"),
            settings,
            "the import must not rewrite the release client's settings"
        );
        let loaded = Config::load(settings_path);
        assert_eq!(loaded.settings.theme, AppTheme::Dark);
        assert_eq!(loaded.settings.content_scale, ContentScale::Percent125);
        assert_eq!(
            loaded.settings.overview_layout.as_deref(),
            Some("equalizer,soundMode,!quickPresets"),
            "the user's card order is kept"
        );
        assert_eq!(
            loaded.settings.quick_toggles.get("SoundcoreA3954"),
            Some(&vec!["ldac".to_owned()])
        );
        assert_eq!(
            loaded.settings.last_device.as_deref(),
            Some("00:00:00:00:00:01")
        );
        assert!(!loaded.settings.tray && !loaded.settings.close_to_tray);

        // the saved file the import left untouched resolves to the window presentation a user chose, so the
        // AppWindow entry applies the theme and card order instead of the defaults; the actual application to
        // the window is covered by `crate::presentation`.
        let presentation = Presentation::resolve(&loaded.settings, || false);
        assert!(presentation.dark(), "theme = \"dark\" survives the import");
        assert_eq!(
            presentation.layout(),
            &OverviewLayout::parse(Some("equalizer,soundMode,!quickPresets")),
            "the saved card order resolves to the overview layout"
        );
    }

    #[test]
    fn a_corrupt_source_is_kept_and_retried_after_it_is_fixed() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        fs::write(&source, b"this is not a sqlite database").expect("corrupt the source");
        let original = fs::read(&source).expect("read the corrupt source");

        assert_eq!(run(directory.path()), Err(Error::Sqlite));
        assert_eq!(
            fs::read(&source).expect("the corrupt source is kept"),
            original,
            "a corrupt source is never deleted or rewritten"
        );
        assert!(
            !directory.path().join(BACKUP_FILE).exists(),
            "no retained copy is published for a source that could not be read"
        );
        assert!(
            !destination(directory.path()).exists(),
            "a corrupt source must not activate an empty store"
        );
        assert!(
            !completion_marker(directory.path()).exists(),
            "a failed import must not be recorded as complete"
        );

        // the user fixes the source, and the next start retries the import
        fs::remove_file(&source).expect("remove the corrupt source");
        drop(legacy_database(&source));
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        assert!(destination(directory.path()).exists());
        assert!(completion_marker(directory.path()).exists());
    }

    #[test]
    fn an_interrupted_activation_retries_from_the_retained_copy() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        let backup = directory.path().join(BACKUP_FILE);
        drop(legacy_database(&source));

        // an earlier start retained the snapshot but could not publish the store
        let missing_parent = directory.path().join("not-a-directory");
        assert!(matches!(
            merge_legacy_profiles(&source, &backup, &missing_parent.join(STORE_FILE)),
            Err(ProfileMigrationError::Store(ProfileStoreError::Io(_)))
        ));
        assert!(backup.exists());
        assert!(!destination(directory.path()).exists());

        // even if the source is damaged after the interruption, the retry uses the retained snapshot
        fs::write(&source, b"damaged after the interruption").expect("damage the source");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        let snapshot = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("read the imported store")
            .expect("the imported store is active");
        assert_eq!(
            snapshot
                .equalizer_profile("A3954", PROFILE)
                .expect("the profile came from the retained snapshot")
                .volume_adjustments,
            PROFILE_GAINS.to_vec()
        );
    }

    #[test]
    fn an_interrupted_activation_completes_without_the_source() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        let backup = directory.path().join(BACKUP_FILE);
        drop(legacy_database(&source));

        // an earlier start retained the snapshot but could not publish the store
        let missing_parent = directory.path().join("not-a-directory");
        assert!(matches!(
            merge_legacy_profiles(&source, &backup, &missing_parent.join(STORE_FILE)),
            Err(ProfileMigrationError::Store(ProfileStoreError::Io(_)))
        ));
        assert!(backup.exists());

        // the source has since gone, but the retained snapshot still completes the import: without it the start
        // would report a fresh installation, open a writable empty library and lose the import on the first save
        fs::remove_file(&source).expect("remove the source");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        let snapshot = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("read the imported store")
            .expect("the imported store is active");
        assert_eq!(
            snapshot
                .equalizer_profile("A3954", PROFILE)
                .expect("the profile came from the retained snapshot")
                .volume_adjustments,
            PROFILE_GAINS.to_vec()
        );
        assert_eq!(
            snapshot
                .quick_preset("A3954", PRESET)
                .expect("the preset came from the retained snapshot")
                .key
                .name,
            PRESET
        );
    }

    #[test]
    fn a_second_start_keeps_the_active_store_and_later_changes() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&source));
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        let marker = fs::read(completion_marker(directory.path())).expect("read the marker");

        let store = ProfileStore::new(destination(directory.path()));
        let mut saved = store
            .load()
            .expect("read the imported store")
            .expect("the imported store is active");
        saved
            .equalizer_profiles
            .push(openscl4_profiles::EqualizerProfile {
                key: openscl4_profiles::ProfileKey {
                    model: "A3062".to_owned(),
                    name: "Новое".to_owned(),
                },
                volume_adjustments: vec![25],
            });
        store.replace(&saved).expect("save a newer profile");
        let active = fs::read(destination(directory.path())).expect("read the active store");

        // after a completed import the marker wins: the source is not read, even when it is gone
        fs::remove_file(&source).expect("remove the migrated source");
        assert_eq!(run(directory.path()), Ok(Outcome::AlreadyActive));
        assert_eq!(
            fs::read(destination(directory.path())).expect("the active store is still there"),
            active,
            "a later start must not overwrite data saved into the active store"
        );
        assert_eq!(
            fs::read(completion_marker(directory.path())).expect("the marker is still there"),
            marker
        );
        let reopened = store
            .load()
            .expect("read the active store")
            .expect("active");
        assert!(
            reopened.equalizer_profile("A3062", "Новое").is_some(),
            "the newer data of another model is kept"
        );
    }

    #[test]
    fn a_corrupt_store_is_reported_and_retried_after_it_is_removed() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        drop(legacy_database(&source));
        let store = destination(directory.path());
        fs::write(&store, b"{").expect("write a corrupt store");

        assert_eq!(run(directory.path()), Err(Error::Store));
        assert_eq!(
            fs::read(&store).expect("the corrupt store is kept"),
            b"{",
            "a store that could not be read is never silently replaced"
        );
        assert!(
            !directory.path().join(BACKUP_FILE).exists(),
            "the corrupt store is detected before the source is copied"
        );
        assert!(
            !completion_marker(directory.path()).exists(),
            "a failed import must not be recorded as complete"
        );

        fs::remove_file(&store).expect("remove the corrupt store");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        assert!(completion_marker(directory.path()).exists());
    }

    #[test]
    fn a_corrupt_retained_copy_is_reported_and_retried_after_it_is_removed() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        let backup = directory.path().join(BACKUP_FILE);
        drop(legacy_database(&source));
        fs::write(&backup, b"not the retained snapshot").expect("corrupt the retained copy");
        let original = fs::read(&backup).expect("read the corrupt retained copy");

        let source_original = fs::read(&source).expect("read the source before the import");
        // a corrupt retained snapshot is reported as its own cause, not as an unreadable source
        assert_eq!(run(directory.path()), Err(Error::RetainedSnapshot));
        assert_eq!(
            Error::RetainedSnapshot.code(),
            "ProfileMigration(RetainedSnapshot)"
        );
        assert!(
            !destination(directory.path()).exists(),
            "a corrupt retained copy must not activate a store"
        );
        assert_eq!(
            fs::read(&backup).expect("the corrupt retained copy is kept"),
            original,
            "the retained copy is never silently replaced"
        );
        assert_eq!(
            fs::read(&source).expect("the source is kept"),
            source_original,
            "a corrupt retained copy does not make the import touch the source"
        );

        // the user removes the broken retained snapshot and the next start copies the source again
        fs::remove_file(&backup).expect("remove the corrupt retained copy");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        assert!(destination(directory.path()).exists());
    }

    #[test]
    fn the_saved_device_stays_openable_after_the_import() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));

        assert_eq!(run(directory.path()), Ok(Outcome::Imported));

        // the window's own catalog loads the saved device from the same database after the import
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime");
        let catalog = runtime.block_on(super::super::devices::load(directory.path()));
        assert_eq!(catalog.error_code(), "");
        let entries = catalog.entries();
        assert_eq!(entries.len(), 2, "the virtual entry, then the saved one");
        assert!(entries[0].demo);
        assert!(!entries[1].demo);
        assert_eq!(entries[1].label, "Liberty 4 Pro");
        assert_eq!(entries[1].model.code(), "A3954");
    }

    #[test]
    fn the_shared_cause_becomes_a_stable_card_code() {
        assert_eq!(
            cause(&ProfileMigrationError::OverlappingPaths, false),
            Error::OverlappingPaths
        );
        assert_eq!(
            cause(
                &ProfileMigrationError::Io(io::Error::other("retained copy")),
                false
            ),
            Error::Io
        );
        assert_eq!(
            cause(
                &ProfileMigrationError::InvalidRecord(
                    serde_json::from_str::<Vec<i16>>("{").expect_err("invalid record json")
                ),
                false
            ),
            Error::InvalidRecord
        );
        assert_eq!(
            cause(
                &ProfileMigrationError::InvalidRecord(
                    serde_json::from_str::<Vec<i16>>("{").expect_err("invalid record json")
                ),
                true
            ),
            Error::RetainedSnapshot,
            "invalid data with a retained snapshot on disk is that snapshot"
        );
        assert_eq!(
            cause(
                &ProfileMigrationError::Store(ProfileStoreError::MissingModel),
                false
            ),
            Error::Store
        );
        assert_eq!(
            cause(
                &ProfileMigrationError::Store(ProfileStoreError::MissingModel),
                true
            ),
            Error::Store,
            "a store failure is not blamed on the retained snapshot"
        );
        // the Sqlite -> Sqlite/RetainedSnapshot split is exercised end to end: a corrupt source without a
        // retained snapshot is reported as Sqlite, a corrupt retained snapshot as RetainedSnapshot.
        assert_eq!(Error::Marker.code(), "ProfileMigration(Marker)");
        assert_eq!(Error::Sqlite.code(), "ProfileMigration(Sqlite)");
        assert_eq!(
            Error::RetainedSnapshot.code(),
            "ProfileMigration(RetainedSnapshot)"
        );
    }
}

/// The 1.x data both the import's tests and the window's end-to-end test start from: a saved Liberty 4 Pro,
/// one equalizer profile and one quick preset of the window's model, with the 1.x storage spelling and values.
#[cfg(test)]
pub(super) mod fixture {
    use std::{borrow::Cow, path::Path};

    use macaddr::MacAddr6;
    use openscl4_lib::{
        DeviceModel,
        settings::{SettingId, Value},
        storage::{PairedDevice, QuickPreset, QuickPresetField, SqliteDatabase},
    };

    pub(in crate::bindings) const PROFILE: &str = "В дороге";
    pub(in crate::bindings) const PRESET: &str = "Работа";
    // The AppWindow test applies this profile, so its extreme gains stay within the measured writable range.
    pub(in crate::bindings) const PROFILE_GAINS: [i16; 10] = [-120, 0, 134, 0, 0, 0, 0, 0, 0, 0];
    pub(in crate::bindings) const PRESET_GAINS: [i16; 10] =
        [60, 0, -30, 15, 0, 45, -60, 30, 0, -15];

    /// Creates the 1.x database at `path` as the release client of the previous version left it.
    pub(in crate::bindings) fn legacy_database(path: &Path) -> SqliteDatabase {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime");
        let database = runtime
            .block_on(SqliteDatabase::new_file(path.to_path_buf()))
            .expect("create the 1.x database");
        runtime.block_on(async {
            database
                .upsert_paired_device(PairedDevice {
                    mac_address: MacAddr6::from([0, 0, 0, 0, 0, 1]),
                    model: DeviceModel::SoundcoreA3954,
                    is_demo: false,
                })
                .await
                .expect("save a 1.x device");
            database
                .upsert_equalizer_profile(
                    DeviceModel::SoundcoreA3954,
                    PROFILE.to_owned(),
                    PROFILE_GAINS.to_vec(),
                )
                .await
                .expect("save a 1.x equalizer profile");
            database
                .upsert_equalizer_profile(
                    DeviceModel::SoundcoreA3062,
                    PROFILE.to_owned(),
                    vec![0, 25],
                )
                .await
                .expect("save a 1.x equalizer profile of another model");
            database
                .upsert_quick_preset(
                    DeviceModel::SoundcoreA3954,
                    QuickPreset {
                        name: PRESET.to_owned(),
                        fields: preset_fields(),
                    },
                )
                .await
                .expect("save a 1.x quick preset");
        });
        database
    }

    fn preset_fields() -> Vec<QuickPresetField> {
        let field = |setting_id, value| QuickPresetField {
            setting_id,
            value,
            is_enabled: true,
        };
        vec![
            field(
                SettingId::AmbientSoundMode,
                // the 1.x client stored the selected variant's name; the older lower-case captures are
                // normalized by the shared saved-preset conversion of #274, which the combined client reuses
                Value::String(Cow::Borrowed("Normal")),
            ),
            field(SettingId::ManualNoiseCanceling, Value::I32(3)),
            field(
                SettingId::VolumeAdjustments,
                Value::I16Vec(PRESET_GAINS.to_vec()),
            ),
        ]
    }
}
