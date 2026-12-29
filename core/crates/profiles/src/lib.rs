//! Versioned storage for equalizer profiles and quick presets.

#![forbid(unsafe_code)]

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use thiserror::Error;

/// The schema version this build publishes.
///
/// Version 2 adds the version of every stored quick preset record. A version 1
/// store still loads: its records carry no version yet and receive one with the
/// first committed change of that record.
const SCHEMA_VERSION: u32 = 2;

/// The schema version that stored no per-record version.
const LEGACY_SCHEMA_VERSION: u32 = 1;

/// Keys are scoped to a model so devices can use the same profile or preset name.
#[derive(Clone, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileKey {
    pub model: String,
    pub name: String,
}

/// The named gain values for one model's equalizer.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct EqualizerProfile {
    pub key: ProfileKey,
    pub volume_adjustments: Vec<i16>,
}

/// A saved setting value in the format used by OpenSCL4 1.x presets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum PresetValue {
    Bool(bool),
    U16(u16),
    U16Vec(Vec<u16>),
    OptionalU16(Option<u16>),
    I16Vec(Vec<i16>),
    I32(i32),
    F32(f32),
    String(String),
    StringVec(Vec<String>),
    OptionalString(Option<String>),
    ModifiableSelectCommand(ModifiableSelectCommand),
    MultiSelectWithRemoveCommand(MultiSelectWithRemoveCommand),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "name", rename_all = "camelCase")]
pub enum ModifiableSelectCommand {
    Add(String),
    Remove(String),
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "name", rename_all = "camelCase")]
pub enum MultiSelectWithRemoveCommand {
    Remove(String),
}

/// Retains the value and whether it is selected for application.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QuickPresetField {
    pub setting_id: String,
    pub value: PresetValue,
    pub is_enabled: bool,
}

/// A preset preserves field order, including repeated IDs from older data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct QuickPreset {
    pub key: ProfileKey,
    pub fields: Vec<QuickPresetField>,
}

/// The profiles and presets that belong to a single committed file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ProfileSnapshot {
    pub equalizer_profiles: Vec<EqualizerProfile>,
    pub quick_presets: Vec<QuickPreset>,
}

impl ProfileSnapshot {
    /// Looks up an equalizer profile by model and exact name.
    pub fn equalizer_profile(&self, model: &str, name: &str) -> Option<&EqualizerProfile> {
        self.equalizer_profiles
            .iter()
            .find(|profile| profile.key.model == model && profile.key.name == name)
    }

    /// Looks up a quick preset by model and exact name.
    pub fn quick_preset(&self, model: &str, name: &str) -> Option<&QuickPreset> {
        self.quick_presets
            .iter()
            .find(|preset| preset.key.model == model && preset.key.name == name)
    }

    /// Checks the snapshot before it is accepted for persistence.
    pub fn validate(&self) -> Result<(), ProfileStoreError> {
        validate_keys(self.equalizer_profiles.iter().map(|profile| &profile.key))?;
        validate_keys(self.quick_presets.iter().map(|preset| &preset.key))?;
        for field in self.quick_presets.iter().flat_map(|preset| &preset.fields) {
            if field.setting_id.is_empty()
                || matches!(field.value, PresetValue::F32(value) if !value.is_finite())
            {
                return Err(ProfileStoreError::InvalidPresetField);
            }
        }
        Ok(())
    }
}

fn validate_keys<'a>(keys: impl Iterator<Item = &'a ProfileKey>) -> Result<(), ProfileStoreError> {
    let mut seen = HashSet::new();
    for key in keys {
        if key.model.is_empty() {
            return Err(ProfileStoreError::MissingModel);
        }
        if !seen.insert(key) {
            return Err(ProfileStoreError::DuplicateKey);
        }
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredProfiles<T> {
    schema_version: u32,
    snapshot: T,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deleted_equalizer_profiles: Vec<ProfileKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    deleted_quick_presets: Vec<ProfileKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    quick_preset_revisions: Vec<QuickPresetRevision>,
    #[serde(default, skip_serializing_if = "is_zero")]
    revision_clock: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// One committed profile store together with the records deleted in it.
///
/// The delete markers keep a repeated 1.x merge from resurrecting a record the
/// user deleted in the 2.0 store. They live in the same versioned file as the
/// snapshot, so activating the snapshot and recording a deletion is one atomic
/// replacement. A live record always wins: replacing a snapshot drops every
/// marker whose key the snapshot contains again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileLibrary {
    pub snapshot: ProfileSnapshot,
    pub deleted_equalizer_profiles: Vec<ProfileKey>,
    pub deleted_quick_presets: Vec<ProfileKey>,
}

/// The version of one stored quick preset record.
///
/// A version identifies one committed state of that record: it changes with
/// every committed edit of the record, and a record created again under the
/// same name never receives a version an earlier record of that name carried.
/// Reading the same committed file twice reports the same versions.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuickPresetRevision {
    /// The record this version belongs to.
    pub key: ProfileKey,
    /// The version of that record.
    pub revision: u64,
}

/// One committed library together with the version of every stored quick preset.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VersionedLibrary {
    /// The committed records and their deletion markers.
    pub library: ProfileLibrary,
    /// The version of every stored quick preset.
    pub quick_preset_revisions: Vec<QuickPresetRevision>,
    /// The highest version this store has ever assigned.
    pub revision_clock: u64,
}

impl VersionedLibrary {
    /// Resolve a displayed preset against the version being read or mutated.
    /// Call inside `ProfileStore::update_library` to avoid a check-then-write race.
    pub fn quick_preset_at_revision(
        &self,
        key: &ProfileKey,
        revision: u64,
    ) -> Option<&QuickPreset> {
        (self.quick_preset_revision(key) == Some(revision))
            .then(|| self.library.snapshot.quick_preset(&key.model, &key.name))?
    }

    /// The version of one stored quick preset, or `None` when the library holds no such record.
    pub fn quick_preset_revision(&self, key: &ProfileKey) -> Option<u64> {
        self.quick_preset_revisions
            .iter()
            .find(|stored| stored.key == *key)
            .map(|stored| stored.revision)
    }
}

/// Per-file mutation locks shared by every `ProfileStore` in this process.
///
/// The key is the store file's canonical path, so two store values pointing at
/// one file serialize their read-modify-write operations. Entries are kept for
/// the life of the process, so an operation never removes a lock another
/// thread holds.
///
/// The registry covers the spellings a canonical path resolves: relative
/// paths, `.` components and symlinked directories. Two names that no
/// canonicalization resolves to one path — hard links to one file, or a
/// case-variant name of a file that does not exist yet on a case-insensitive
/// file system — are outside this contract, as is a second process writing the
/// same file.
static MUTATION_LOCKS: LazyLock<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Opens and atomically replaces a versioned profile snapshot at a caller-owned path.
///
/// Mutations of one file are serialized between the stores of this process; a
/// second process writing the same file is outside this contract.
pub struct ProfileStore {
    path: PathBuf,
}

impl ProfileStore {
    /// Selects a destination in an existing application configuration directory.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Returns `None` for a missing store and reports unreadable or invalid data as an error.
    pub fn load(&self) -> Result<Option<ProfileSnapshot>, ProfileStoreError> {
        Ok(self.load_library()?.map(|library| library.snapshot))
    }

    /// Returns the committed snapshot and the deleted-record markers, if the store exists.
    pub fn load_library(&self) -> Result<Option<ProfileLibrary>, ProfileStoreError> {
        Ok(self
            .load_versioned_library()?
            .map(|versioned| versioned.library))
    }

    /// Returns the committed library together with the version of every stored quick preset.
    ///
    /// The versions come from the committed file, so two reads of one file report
    /// the same version for the same record. A store written before per-record
    /// versions existed keeps every record and reports version `0` for each of
    /// them until one changes.
    pub fn load_versioned_library(&self) -> Result<Option<VersionedLibrary>, ProfileStoreError> {
        self.load_versioned_library_unlocked()
    }

    /// Runs one serialized read-modify-write against the store.
    ///
    /// The closure receives the latest committed library, or `None` when the
    /// store does not exist yet. Returning a library publishes it atomically
    /// under the same per-file lock; returning `None` leaves the store
    /// unchanged. The lock is held from the read until the publication, so no
    /// other mutation of the file in this process can interleave between them,
    /// and every mutation observes the changes committed by earlier ones. The
    /// closure must not call a mutating method on a store for the same file.
    pub fn update_library(
        &self,
        update: impl FnOnce(Option<&VersionedLibrary>) -> Option<ProfileLibrary>,
    ) -> Result<(), ProfileStoreError> {
        self.with_mutation_lock(|| {
            let existing = self.load_versioned_library_unlocked()?;
            let Some(library) = update(existing.as_ref()) else {
                return Ok(());
            };
            self.commit_locked(&library, existing.as_ref())
        })
    }

    fn load_versioned_library_unlocked(
        &self,
    ) -> Result<Option<VersionedLibrary>, ProfileStoreError> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let stored: StoredProfiles<serde_json::Value> =
            serde_json::from_reader(BufReader::new(file)).map_err(|error| {
                match error.io_error_kind() {
                    Some(kind) => ProfileStoreError::Io(io::Error::new(kind, error)),
                    None => ProfileStoreError::Json(error),
                }
            })?;
        if stored.schema_version != SCHEMA_VERSION && stored.schema_version != LEGACY_SCHEMA_VERSION
        {
            return Err(ProfileStoreError::UnsupportedVersion(stored.schema_version));
        }
        let snapshot: ProfileSnapshot = serde_json::from_value(stored.snapshot)?;
        snapshot.validate()?;
        let mut library = ProfileLibrary {
            snapshot,
            deleted_equalizer_profiles: stored.deleted_equalizer_profiles,
            deleted_quick_presets: stored.deleted_quick_presets,
        };
        normalize_deletions(&mut library);
        validate_deletions(&library)?;
        let revision_clock = stored.revision_clock.max(
            stored
                .quick_preset_revisions
                .iter()
                .map(|stored| stored.revision)
                .max()
                .unwrap_or(0),
        );
        // Every stored record reports a version: a record the file carries no
        // version for was written before versions existed and is version 0.
        let quick_preset_revisions = library
            .snapshot
            .quick_presets
            .iter()
            .map(|preset| QuickPresetRevision {
                key: preset.key.clone(),
                revision: stored
                    .quick_preset_revisions
                    .iter()
                    .find(|committed| committed.key == preset.key)
                    .map_or(0, |committed| committed.revision),
            })
            .collect();
        Ok(Some(VersionedLibrary {
            library,
            quick_preset_revisions,
            revision_clock,
        }))
    }

    /// Validates and syncs a new snapshot before atomically replacing the previous file.
    pub fn replace(&self, snapshot: &ProfileSnapshot) -> Result<(), ProfileStoreError> {
        self.with_mutation_lock(|| {
            // Reading an existing store is part of replacing it: an unreadable or
            // unknown-format store must surface its cause instead of being treated
            // as absent and overwritten along with its deletion markers.
            let existing = self.load_versioned_library_unlocked()?;
            let library = ProfileLibrary {
                snapshot: snapshot.clone(),
                deleted_equalizer_profiles: existing
                    .as_ref()
                    .map(|versioned| versioned.library.deleted_equalizer_profiles.clone())
                    .unwrap_or_default(),
                deleted_quick_presets: existing
                    .as_ref()
                    .map(|versioned| versioned.library.deleted_quick_presets.clone())
                    .unwrap_or_default(),
            };
            self.commit_locked(&library, existing.as_ref())
        })
    }

    /// Validates and atomically replaces the snapshot and its deletion markers.
    ///
    /// The versions of the stored quick presets follow the committed change: a
    /// record the previous file already holds keeps its version while it is
    /// unchanged, and every edited, new or re-created record receives the next
    /// version of the store. Reading the store is part of replacing it, so an
    /// unreadable or unknown-format store reports its cause and keeps its file.
    pub fn replace_library(&self, library: &ProfileLibrary) -> Result<(), ProfileStoreError> {
        self.with_mutation_lock(|| {
            let existing = self.load_versioned_library_unlocked()?;
            self.commit_locked(library, existing.as_ref())
        })
    }

    fn commit_locked(
        &self,
        library: &ProfileLibrary,
        existing: Option<&VersionedLibrary>,
    ) -> Result<(), ProfileStoreError> {
        let mut library = library.clone();
        normalize_deletions(&mut library);
        validate_deletions(&library)?;
        let (quick_preset_revisions, revision_clock) = next_revisions(existing, &library.snapshot)?;
        self.stage(&library, &quick_preset_revisions, revision_clock)?
            .persist(&self.path)
            .map_err(|error| error.error)?;
        Ok(())
    }

    /// Installs the snapshot if the store is absent. Returns whether it was installed.
    pub fn create_if_absent(&self, snapshot: &ProfileSnapshot) -> Result<bool, ProfileStoreError> {
        self.with_mutation_lock(|| {
            if self.load_versioned_library_unlocked()?.is_some() {
                return Ok(false);
            }
            let library = ProfileLibrary {
                snapshot: snapshot.clone(),
                deleted_equalizer_profiles: Vec::new(),
                deleted_quick_presets: Vec::new(),
            };
            // A store that never held a version starts every record at version 0,
            // exactly like a store written before per-record versions existed.
            let revisions = library
                .snapshot
                .quick_presets
                .iter()
                .map(|preset| QuickPresetRevision {
                    key: preset.key.clone(),
                    revision: 0,
                })
                .collect::<Vec<_>>();
            match self
                .stage(&library, &revisions, 0)?
                .persist_noclobber(&self.path)
            {
                Ok(_) => Ok(true),
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
                Err(error) => Err(error.error.into()),
            }
        })
    }

    /// Returns the lock shared by every store instance for this file.
    fn mutation_lock(&self) -> Arc<Mutex<()>> {
        let key = canonical_lock_path(&self.path);
        let mut locks = MUTATION_LOCKS
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Arc::clone(locks.entry(key).or_insert_with(|| Arc::new(Mutex::new(()))))
    }

    /// Runs one mutation while holding this file's shared lock.
    ///
    /// The registry lock is released before the file lock is acquired, so
    /// mutations of different files proceed independently and no lock ordering
    /// between files is introduced.
    fn with_mutation_lock<T>(&self, mutate: impl FnOnce() -> T) -> T {
        let lock = self.mutation_lock();
        let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
        mutate()
    }

    fn stage(
        &self,
        library: &ProfileLibrary,
        quick_preset_revisions: &[QuickPresetRevision],
        revision_clock: u64,
    ) -> Result<NamedTempFile, ProfileStoreError> {
        library.snapshot.validate()?;
        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut temporary = NamedTempFile::new_in(parent)?;
        let stored = StoredProfiles {
            schema_version: SCHEMA_VERSION,
            snapshot: &library.snapshot,
            deleted_equalizer_profiles: library.deleted_equalizer_profiles.clone(),
            deleted_quick_presets: library.deleted_quick_presets.clone(),
            quick_preset_revisions: quick_preset_revisions.to_vec(),
            revision_clock,
        };
        serde_json::to_writer(temporary.as_file_mut(), &stored)?;
        temporary.as_file().sync_all()?;
        Ok(temporary)
    }
}

/// The versions the next committed snapshot carries.
///
/// A record the committed file already holds keeps its version while it is
/// unchanged. Every other record — an edited one, a new one, and one created
/// again under a name whose earlier record was deleted — receives the next
/// version of the store, so one name never receives the same version twice.
fn next_revisions(
    existing: Option<&VersionedLibrary>,
    snapshot: &ProfileSnapshot,
) -> Result<(Vec<QuickPresetRevision>, u64), ProfileStoreError> {
    let mut clock = existing.map_or(0, |versioned| versioned.revision_clock);
    let mut revisions = Vec::with_capacity(snapshot.quick_presets.len());
    for preset in &snapshot.quick_presets {
        let committed = existing.and_then(|versioned| {
            versioned
                .library
                .snapshot
                .quick_presets
                .iter()
                .find(|stored| stored.key == preset.key)
        });
        let revision = match committed {
            Some(committed) if committed == preset => existing
                .and_then(|versioned| versioned.quick_preset_revision(&preset.key))
                .unwrap_or(0),
            _ => {
                // Android reads the same record identity as a signed Long, including in JSON.
                clock = clock
                    .checked_add(1)
                    .filter(|&revision| i64::try_from(revision).is_ok())
                    .ok_or(ProfileStoreError::RevisionExhausted)?;
                clock
            }
        };
        revisions.push(QuickPresetRevision {
            key: preset.key.clone(),
            revision,
        });
    }
    Ok((revisions, clock))
}

/// Drops deletion markers whose key is live again and deduplicates the rest.
fn normalize_deletions(library: &mut ProfileLibrary) {
    let live_profiles: HashSet<ProfileKey> = library
        .snapshot
        .equalizer_profiles
        .iter()
        .map(|profile| profile.key.clone())
        .collect();
    let live_presets: HashSet<ProfileKey> = library
        .snapshot
        .quick_presets
        .iter()
        .map(|preset| preset.key.clone())
        .collect();
    dedup_deletions(&mut library.deleted_equalizer_profiles, &live_profiles);
    dedup_deletions(&mut library.deleted_quick_presets, &live_presets);
}

fn dedup_deletions(keys: &mut Vec<ProfileKey>, live: &HashSet<ProfileKey>) {
    let mut seen = HashSet::new();
    keys.retain(|key| !live.contains(key) && seen.insert(key.clone()));
}

fn validate_deletions(library: &ProfileLibrary) -> Result<(), ProfileStoreError> {
    if library
        .deleted_equalizer_profiles
        .iter()
        .chain(&library.deleted_quick_presets)
        .any(|key| key.model.is_empty())
    {
        return Err(ProfileStoreError::MissingModel);
    }
    Ok(())
}

/// The canonical path that identifies one stored file to the mutation registry.
///
/// A store file that does not exist yet has no canonical path of its own, so
/// the canonical directory is joined with the file name. This resolves relative
/// path spellings and symlinked directories for a first write as well, as long
/// as the parent directory exists; when it does not, the path is kept as it was
/// given and the write itself reports the missing directory.
fn canonical_lock_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let canonical_parent = parent
        .canonicalize()
        .unwrap_or_else(|_| parent.to_path_buf());
    match path.file_name() {
        Some(name) => canonical_parent.join(name),
        None => canonical_parent,
    }
}

/// A profile snapshot could not be read or written.
#[derive(Debug, Error)]
pub enum ProfileStoreError {
    #[error("profile store I/O failed")]
    Io(#[from] io::Error),
    #[error("invalid profile store data")]
    Json(#[from] serde_json::Error),
    #[error("unsupported profile store schema version {0}")]
    UnsupportedVersion(u32),
    #[error("a profile or preset is missing its model")]
    MissingModel,
    #[error("duplicate model and name in profile store")]
    DuplicateKey,
    #[error("invalid quick preset field")]
    InvalidPresetField,
    #[error("profile store revision counter is exhausted")]
    RevisionExhausted,
}
