//! The first-start import of the OpenSCL4 1.x equalizer profiles and quick presets.
//!
//! The 1.x client kept them in its own SQLite database next to the configuration; the closed pilot keeps
//! them in a versioned `profiles.json`. The first pilot start imports the former into the latter through the
//! shared atomic migration (`openscq30_lib::storage::migrate_legacy_profiles`, decided in #139/#180): the
//! source is copied with SQLite's backup API without being changed, the retained copy is written before the
//! store is activated, and the complete store file is published in one rename. A start interrupted between
//! the retained copy and the activation repeats the import from that copy, even when the 1.x database has
//! since gone; an existing store means the import already completed, so the source is not opened again.
//!
//! A failed import does not activate anything: the source and any retained copy stay as they are, the
//! reason becomes the library's stable code on the card, and the profile and preset areas stay read-only
//! until the next start retries. No 1.x file is deleted or rewritten.
//!
//! Only profiles and presets move. The saved devices stay in the same `database.sqlite` and the theme,
//! scale, window behaviour and card order stay in the release client's own configuration file, which this
//! module never opens for writing: the platform client keeps owning them ([ADR-0003], #139).
//!
//! [ADR-0003]: https://github.com/SckraT/OpenSCL4/blob/master/docs/adr/0003-separate-application-identity.md

use std::path::{Path, PathBuf};

use openscl4_profiles::ProfileStore;
use openscq30_lib::storage::{
    ProfileMigrationError, ProfileMigrationOutcome, migrate_legacy_profiles,
};

/// The SQLite database the 1.x client keeps its saved devices, equalizer profiles and quick presets in,
/// under the configuration directory. The release client and the pilot keep reading their devices from it.
pub(super) const DATABASE_FILE: &str = "database.sqlite";

/// The unmodified 1.x snapshot the import retains before it activates the store, for recovery and retry.
pub(super) const BACKUP_FILE: &str = "legacy-profiles.sqlite";

/// The versioned 2.0 store the pilot's save/apply path opens after the import.
pub(super) const STORE_FILE: &str = "profiles.json";

/// What the first start did with the 1.x data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// There is no 1.x database: a fresh installation, so there was nothing to carry over.
    NoSource,
    /// The 1.x profiles and presets were imported into a new store.
    Imported,
    /// The store was already active from an earlier start, so the source was not opened.
    AlreadyActive,
}

/// Why the first start could not activate the imported store. The variant is the stable code the card shows;
/// [`run`] logs the detailed cause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    /// The fixed source, retained copy and store paths overlapped. The caller cannot construct this, so it is
    /// reported instead of treated as a success.
    OverlappingPaths,
    /// The retained copy could not be created, or the paths could not be checked.
    Io,
    /// The 1.x database could not be cached and read.
    Sqlite,
    /// A 1.x record contains data the versioned store cannot represent.
    InvalidRecord,
    /// The versioned store could not be read or written.
    Store,
}

impl Error {
    /// The stable code the card shows, matching the pilot's other library failure codes.
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::OverlappingPaths => "ProfileMigration(OverlappingPaths)",
            Self::Io => "ProfileMigration(Io)",
            Self::Sqlite => "ProfileMigration(Sqlite)",
            Self::InvalidRecord => "ProfileMigration(InvalidRecord)",
            Self::Store => "ProfileMigration(Store)",
        }
    }
}

/// The versioned store the pilot opens, whether or not the import ran.
pub(super) fn destination(config_dir: &Path) -> PathBuf {
    config_dir.join(STORE_FILE)
}

/// Imports the 1.x profiles and quick presets on the first start under `config_dir`.
///
/// A missing source is a fresh installation only when no retained snapshot exists either: a retained snapshot
/// left by an interrupted start finishes the import even when the source has since gone. The source is opened
/// read-only; the store is published atomically by the shared import after the retained copy exists. This
/// performs blocking filesystem and database work, so the pilot calls it once before showing its window.
pub(super) fn run(config_dir: &Path) -> Result<Outcome, Error> {
    let source = config_dir.join(DATABASE_FILE);
    let backup = config_dir.join(BACKUP_FILE);
    let destination = destination(config_dir);
    // The completed import is the active store: it wins even when the 1.x database is gone, so a later start
    // neither imports again nor reports a fresh installation.
    match ProfileStore::new(&destination).load() {
        Ok(Some(_)) => return Ok(Outcome::AlreadyActive),
        Ok(None) => {}
        // A store file that cannot be read is reported by the import below with its typed cause, together with
        // the source check, instead of being silently treated as a fresh installation.
        Err(_) => {}
    }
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
    // A retained snapshot is enough to finish an interrupted import: the shared import reads it and never needs
    // the source it was copied from. Only when neither exists is this a fresh installation.
    if !source_exists && !backup_exists {
        // A store file exists but is unreadable: let the import name the typed store cause.
        if !destination.exists() {
            return Ok(Outcome::NoSource);
        }
    }
    match migrate_legacy_profiles(&source, &backup, &destination) {
        Ok(ProfileMigrationOutcome::Imported) => {
            tracing::info!("imported the 1.x equalizer profiles and quick presets");
            Ok(Outcome::Imported)
        }
        Ok(ProfileMigrationOutcome::AlreadyActive) => Ok(Outcome::AlreadyActive),
        Err(error) => {
            tracing::warn!(
                "the 1.x equalizer profiles and quick presets were not imported: {error}"
            );
            Err(cause(&error))
        }
    }
}

/// The shared import's typed cause, reduced to the stable variant the card shows.
fn cause(error: &ProfileMigrationError) -> Error {
    match error {
        ProfileMigrationError::OverlappingPaths => Error::OverlappingPaths,
        ProfileMigrationError::Io(_) => Error::Io,
        ProfileMigrationError::Sqlite(_) => Error::Sqlite,
        ProfileMigrationError::InvalidRecord(_) => Error::InvalidRecord,
        ProfileMigrationError::Store(_) => Error::Store,
    }
}

#[cfg(test)]
mod tests {
    use std::{fs, io};

    use openscl4_profiles::{PresetValue, ProfileStore, ProfileStoreError};
    use openscq30_lib::{
        DeviceModel,
        storage::{OpenSCQ30Database, ProfileMigrationError},
    };

    use super::fixture::{PRESET, PRESET_GAINS, PROFILE, PROFILE_GAINS, legacy_database};
    use super::*;
    use crate::config::{AppTheme, Config, ContentScale};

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

    #[test]
    fn a_fresh_installation_has_nothing_to_import_and_creates_no_file() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");

        assert_eq!(run(directory.path()), Ok(Outcome::NoSource));
        assert_eq!(
            fs::read_dir(directory.path())
                .expect("the configuration directory is readable")
                .count(),
            0,
            "a fresh installation must not create the retained copy or the store"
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
        let snapshot = ProfileStore::new(destination(directory.path()))
            .load()
            .expect("read the imported store")
            .expect("the imported store is active");
        assert_eq!(
            (
                snapshot.equalizer_profiles.len(),
                snapshot.quick_presets.len()
            ),
            (1, 1),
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
            PresetValue::String("noiseCanceling".to_owned())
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
            let database = OpenSCQ30Database::new_file(source.clone())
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

        // the user fixes the source, and the next start retries the import
        fs::remove_file(&source).expect("remove the corrupt source");
        drop(legacy_database(&source));
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        assert!(destination(directory.path()).exists());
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
            migrate_legacy_profiles(&source, &backup, &missing_parent.join(STORE_FILE)),
            Err(ProfileMigrationError::Store(ProfileStoreError::Io(_)))
        ));
        assert!(backup.exists());
        assert!(!destination(directory.path()).exists());
        let retained = fs::read(&backup).expect("read the retained snapshot");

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
        assert_eq!(
            fs::read(&backup).expect("the retained snapshot is still there"),
            retained,
            "a retry reads the retained copy and does not rewrite it"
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
            migrate_legacy_profiles(&source, &backup, &missing_parent.join(STORE_FILE)),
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
                    name: PROFILE.to_owned(),
                },
                volume_adjustments: vec![25],
            });
        store.replace(&saved).expect("save a newer profile");
        let active = fs::read(destination(directory.path())).expect("read the active store");

        // after a successful import later starts use the active store: the source is not read, even when missing
        fs::remove_file(&source).expect("remove the migrated source");
        assert_eq!(run(directory.path()), Ok(Outcome::AlreadyActive));
        assert_eq!(
            fs::read(destination(directory.path())).expect("the active store is still there"),
            active,
            "a later start must not overwrite data saved into the active store"
        );
        let reopened = store
            .load()
            .expect("read the active store")
            .expect("active");
        assert!(
            reopened.equalizer_profile("A3062", PROFILE).is_some(),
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

        fs::remove_file(&store).expect("remove the corrupt store");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
    }

    #[test]
    fn the_saved_device_stays_openable_after_the_import() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        drop(legacy_database(&directory.path().join(DATABASE_FILE)));

        assert_eq!(run(directory.path()), Ok(Outcome::Imported));

        // the pilot's own catalog loads the saved device from the same database after the import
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
        assert_eq!(entries[1].profile(), "Liberty 4 Pro (A3954)");
    }

    #[test]
    fn a_corrupt_retained_copy_is_reported_and_retried_after_it_is_removed() {
        let directory = tempfile::tempdir().expect("temporary configuration directory");
        let source = directory.path().join(DATABASE_FILE);
        let backup = directory.path().join(BACKUP_FILE);
        drop(legacy_database(&source));
        fs::write(&backup, b"not the retained snapshot").expect("corrupt the retained copy");
        let original = fs::read(&backup).expect("read the corrupt retained copy");

        assert_eq!(run(directory.path()), Err(Error::Sqlite));
        assert!(
            !destination(directory.path()).exists(),
            "a corrupt retained copy must not activate a store"
        );
        assert_eq!(
            fs::read(&backup).expect("the corrupt retained copy is kept"),
            original,
            "the retained copy is never silently replaced"
        );

        // the user removes the broken retained snapshot and the next start copies the source again
        fs::remove_file(&backup).expect("remove the corrupt retained copy");
        assert_eq!(run(directory.path()), Ok(Outcome::Imported));
        assert!(destination(directory.path()).exists());
    }

    #[test]
    fn the_shared_cause_becomes_a_stable_card_code() {
        assert_eq!(
            cause(&ProfileMigrationError::OverlappingPaths),
            Error::OverlappingPaths
        );
        assert_eq!(
            cause(&ProfileMigrationError::Io(io::Error::other(
                "retained copy"
            ))),
            Error::Io
        );
        assert_eq!(
            cause(&ProfileMigrationError::InvalidRecord(
                serde_json::from_str::<Vec<i16>>("{").expect_err("invalid record json")
            )),
            Error::InvalidRecord
        );
        assert_eq!(
            cause(&ProfileMigrationError::Store(
                ProfileStoreError::MissingModel
            )),
            Error::Store
        );
        assert_eq!(
            Error::Sqlite.code(),
            "ProfileMigration(Sqlite)",
            "the card code names the stable variant only"
        );
    }
}

/// The 1.x data both the import's tests and the pilot's end-to-end test start from: a saved Liberty 4 Pro,
/// one equalizer profile and one quick preset of the pilot's model, with the 1.x storage spelling and values.
#[cfg(test)]
pub(super) mod fixture {
    use std::{borrow::Cow, path::Path};

    use macaddr::MacAddr6;
    use openscq30_lib::{
        DeviceModel,
        settings::{SettingId, Value},
        storage::{OpenSCQ30Database, PairedDevice, QuickPreset, QuickPresetField},
    };

    pub(in crate::pilot) const PROFILE: &str = "В дороге";
    pub(in crate::pilot) const PRESET: &str = "Работа";
    pub(in crate::pilot) const PROFILE_GAINS: [i16; 10] = [-120, 0, 135, 0, 0, 0, 0, 0, 0, 0];
    pub(in crate::pilot) const PRESET_GAINS: [i16; 10] = [60, 0, -30, 15, 0, 45, -60, 30, 0, -15];

    /// Creates the 1.x database at `path` as the release client of the previous version left it.
    pub(in crate::pilot) fn legacy_database(path: &Path) -> OpenSCQ30Database {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a current-thread test runtime");
        let database = runtime
            .block_on(OpenSCQ30Database::new_file(path.to_path_buf()))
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
                Value::String(Cow::Borrowed("noiseCanceling")),
            ),
            field(SettingId::ManualNoiseCanceling, Value::I32(3)),
            field(
                SettingId::VolumeAdjustments,
                Value::I16Vec(PRESET_GAINS.to_vec()),
            ),
        ]
    }
}
