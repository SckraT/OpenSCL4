//! Versioned storage for equalizer profiles and quick presets.

#![forbid(unsafe_code)]

use std::{
    collections::HashSet,
    fs::File,
    io::{self, BufReader},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use thiserror::Error;

const SCHEMA_VERSION: u32 = 1;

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

/// Opens and atomically replaces a versioned profile snapshot at a caller-owned path.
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
        if stored.schema_version != SCHEMA_VERSION {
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
        Ok(Some(library))
    }

    /// Validates and syncs a new snapshot before atomically replacing the previous file.
    pub fn replace(&self, snapshot: &ProfileSnapshot) -> Result<(), ProfileStoreError> {
        // Reading an existing store is part of replacing it: an unreadable or
        // unknown-format store must surface its cause instead of being treated
        // as absent and overwritten along with its deletion markers.
        let existing = self.load_library()?;
        let library = ProfileLibrary {
            snapshot: snapshot.clone(),
            deleted_equalizer_profiles: existing
                .as_ref()
                .map(|library| library.deleted_equalizer_profiles.clone())
                .unwrap_or_default(),
            deleted_quick_presets: existing
                .as_ref()
                .map(|library| library.deleted_quick_presets.clone())
                .unwrap_or_default(),
        };
        self.replace_library(&library)
    }

    /// Validates and atomically replaces the snapshot and its deletion markers.
    pub fn replace_library(&self, library: &ProfileLibrary) -> Result<(), ProfileStoreError> {
        let mut library = library.clone();
        normalize_deletions(&mut library);
        validate_deletions(&library)?;
        self.stage(&library)?
            .persist(&self.path)
            .map_err(|error| error.error)?;
        Ok(())
    }

    /// Installs the snapshot if the store is absent. Returns whether it was installed.
    pub fn create_if_absent(&self, snapshot: &ProfileSnapshot) -> Result<bool, ProfileStoreError> {
        let library = ProfileLibrary {
            snapshot: snapshot.clone(),
            deleted_equalizer_profiles: Vec::new(),
            deleted_quick_presets: Vec::new(),
        };
        match self.stage(&library)?.persist_noclobber(&self.path) {
            Ok(_) => Ok(true),
            Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(error.error.into()),
        }
    }

    fn stage(&self, library: &ProfileLibrary) -> Result<NamedTempFile, ProfileStoreError> {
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
        };
        serde_json::to_writer(temporary.as_file_mut(), &stored)?;
        temporary.as_file().sync_all()?;
        Ok(temporary)
    }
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
}
