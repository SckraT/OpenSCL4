//! Profile library of the Android pilot: the 1.x migration and stored quick presets.
//!
//! The migration itself is owned by the shared storage layer
//! ([`openscq30_lib::storage::merge_legacy_profiles`]): it copies the source read-only through the
//! SQLite backup API, retains that snapshot beside the destination, merges the 1.x records whose model
//! and name the store does not have yet and publishes the complete versioned store with one atomic
//! rename. A store an earlier 2.0 build wrote keeps winning its own records, so the update carries the
//! 1.x data into an existing library instead of replacing it. This adapter only translates the shared
//! merge's typed outcome and errors into the boundary vocabulary the Android client can report, and
//! reads the migrated store for the pilot's quick presets.
//!
//! The store names a model by its public code (`A3954`); a Room slot stored by the 1.x client keeps the
//! 1.x spelling (`SoundcoreA3954`). Both clients resolve a persisted model spelling through the shared
//! [`openscq30_lib::storage::stored_model_code`] rule, so a slot still resolves by its stored model and
//! preset name. The stored mode, its strength and the equalizer curve are converted by the shared
//! [`openscq30_lib::client::saved_presets`] helpers, the same conversions the Desktop pilot uses.

use std::{collections::HashSet, path::Path};

use openscl4_models::{DeviceState, ModelDriver};
use openscl4_profiles::{
    EqualizerProfile, PresetValue, ProfileKey, ProfileLibrary, ProfileSnapshot, ProfileStore,
    ProfileStoreError, QuickPreset, QuickPresetField, VersionedLibrary,
};
use openscq30_lib::{
    client::quick_presets::{
        apply_preset_field_toggle, captures_preset_field, merge_captured_preset_fields,
    },
    client::saved_presets::quick_preset_values as shared_preset_values,
    client::{
        catalog,
        equalizer::{self, profile_write_name, validated_import},
    },
    equalizer_profiles::ProfileConstraints,
    settings::Value,
    storage::{
        LegacyMigrationMarkerState, ProfileMergeOutcome, ProfileMigrationError,
        merge_legacy_profiles, read_android_profile_marker, stored_model_code as shared_model_code,
    },
};

use super::catalog::ModularCatalogEntry;

/// Shared with the SQLite resolver, including upgrades from the first marker format.
#[uniffi::remote(Enum)]
pub enum LegacyMigrationMarkerState {
    Absent,
    Complete { imported: bool },
    Incomplete,
    Unsupported { version: i32 },
    Invalid,
}

#[uniffi::export]
pub fn read_legacy_profile_marker(path: String) -> LegacyMigrationMarkerState {
    read_android_profile_marker(Path::new(&path))
}

/// How many 1.x records a merge added to the profile store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularLegacyMergeOutcome {
    /// Records whose model and name the store did not have yet. A record the store already has keeps the
    /// store's value and is not counted here.
    pub imported: u32,
}

/// Why the 1.x data could not be migrated.
///
/// The variants keep the shared migration's typed categories: the caller can
/// tell a corrupt source from a corrupt destination and report the cause without
/// changing either file. The source and a retained backup stay available for a
/// retry after the cause is fixed.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ModularLegacyMigrationError {
    /// The source, backup and destination paths are not distinct files.
    #[error("legacy database, retained backup, and destination must be distinct files")]
    PathsOverlap,
    /// Retaining the 1.x snapshot failed.
    #[error("the 1.x snapshot could not be retained")]
    Io,
    /// The legacy database could not be opened or read.
    #[error("the legacy database could not be read")]
    LegacyDatabase,
    /// A legacy profile or preset row carries invalid data.
    #[error("a legacy profile or preset contains invalid data")]
    InvalidLegacyRecord,
    /// The active profile store could not be read.
    #[error("the profile store could not be read")]
    StoreUnreadable,
    /// The active profile store has a schema version this client does not know.
    #[error("the profile store schema version {version} is not supported")]
    UnsupportedStoreVersion {
        /// Version found in the store file.
        version: u32,
    },
    /// The active profile store carries invalid profile or preset data.
    #[error("the profile store contains invalid data")]
    InvalidStoreData,
    /// The destination could not be written atomically.
    #[error("the profile store could not be written")]
    StoreIo,
    /// The destination cannot assign a new record version because its revision counter is exhausted.
    #[error("the profile store revision counter is exhausted")]
    StoreRevisionExhausted,
}

impl From<ProfileMigrationError> for ModularLegacyMigrationError {
    fn from(error: ProfileMigrationError) -> Self {
        match error {
            ProfileMigrationError::OverlappingPaths => Self::PathsOverlap,
            ProfileMigrationError::Io(_) => Self::Io,
            ProfileMigrationError::Sqlite(_) => Self::LegacyDatabase,
            ProfileMigrationError::InvalidRecord(_) => Self::InvalidLegacyRecord,
            ProfileMigrationError::Store(error) => store_error(error),
        }
    }
}

/// Why the active profile store could not be read for the preset library.
#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ModularProfileStoreError {
    /// The store file does not exist yet.
    #[error("the profile store does not exist")]
    Missing,
    /// The store file exists but cannot be read.
    #[error("the profile store could not be read")]
    Unreadable,
    /// The store carries an unknown schema version.
    #[error("the profile store schema version {version} is not supported")]
    UnsupportedVersion {
        /// Version found in the store file.
        version: u32,
    },
    /// The store carries invalid profile or preset data.
    #[error("the profile store contains invalid data")]
    InvalidData,
}

impl From<ProfileStoreError> for ModularProfileStoreError {
    fn from(error: ProfileStoreError) -> Self {
        match error {
            ProfileStoreError::Io(_) => Self::Unreadable,
            ProfileStoreError::Json(_) => Self::Unreadable,
            ProfileStoreError::UnsupportedVersion(version) => Self::UnsupportedVersion { version },
            ProfileStoreError::MissingModel
            | ProfileStoreError::DuplicateKey
            | ProfileStoreError::InvalidPresetField => Self::InvalidData,
            // Every entry point of this vocabulary only reads the store, and a read never assigns
            // a record version, so exhaustion cannot surface here. The write path reports it as
            // `ProfileWriteError::RevisionExhausted` instead of losing the cause.
            ProfileStoreError::RevisionExhausted => Self::Unreadable,
        }
    }
}

fn store_error(error: ProfileStoreError) -> ModularLegacyMigrationError {
    match error {
        // The migration reads the destination before it writes it; either side
        // failing is reported as a store I/O cause and leaves the source intact.
        ProfileStoreError::Io(_) => ModularLegacyMigrationError::StoreIo,
        ProfileStoreError::Json(_) => ModularLegacyMigrationError::StoreUnreadable,
        ProfileStoreError::UnsupportedVersion(version) => {
            ModularLegacyMigrationError::UnsupportedStoreVersion { version }
        }
        ProfileStoreError::MissingModel
        | ProfileStoreError::DuplicateKey
        | ProfileStoreError::InvalidPresetField => ModularLegacyMigrationError::InvalidStoreData,
        ProfileStoreError::RevisionExhausted => ModularLegacyMigrationError::StoreRevisionExhausted,
    }
}

/// Merges the 1.x profiles and quick presets into the versioned profile store.
///
/// The source database is opened read-only and is never modified. Its snapshot is
/// retained at `backup` before the destination is published, so an interrupted or
/// failed attempt can be retried without the source and a later successful retry
/// reads the same snapshot. The shared merge adds only the 1.x records whose model
/// and name the store does not have yet and keeps every record the store already
/// has, so a store an earlier 2.0 build wrote is carried forward instead of being
/// replaced. A second merge adds nothing and leaves the active store untouched.
/// This function performs blocking filesystem and SQLite work and must be called
/// off the UI thread.
#[uniffi::export]
pub fn merge_legacy_profile_store(
    source: String,
    backup: String,
    destination: String,
) -> Result<ModularLegacyMergeOutcome, ModularLegacyMigrationError> {
    let ProfileMergeOutcome { imported } = merge_legacy_profiles(
        Path::new(&source),
        Path::new(&backup),
        Path::new(&destination),
    )?;
    Ok(ModularLegacyMergeOutcome {
        imported: u32::try_from(imported).unwrap_or(u32::MAX),
    })
}

/// The names of the quick presets a migrated store holds for one model.
///
/// The model may be a 1.x model name (`SoundcoreA3954`) or a public model code
/// (`A3954`); both resolve to the same entries through the shared
/// [`openscq30_lib::storage::stored_model_code`] rule, so a Room slot stored by the
/// 1.x client keeps resolving after the shared import starts writing public model
/// codes. A missing store is an empty library, not an error: the migration may not
/// have run yet; the completed-migration marker check is what reports a lost store.
#[uniffi::export]
pub fn stored_quick_preset_names(
    store: String,
    model: String,
) -> Result<Vec<String>, ModularProfileStoreError> {
    let Some(snapshot) = load_snapshot(&store)? else {
        return Ok(Vec::new());
    };
    let mut names = snapshot
        .quick_presets
        .iter()
        .filter(|preset| models_match(&preset.key.model, &model))
        .map(|preset| preset.key.name.clone())
        .collect::<Vec<_>>();
    names.sort();
    names.dedup();
    Ok(names)
}

/// The name and the version of every stored quick preset of one model.
///
/// A surface action is bound to the record it was built from: the version
/// identifies that record, so an action built from an older version of the
/// record is refused instead of applying the record the store holds now. Every
/// name resolves to the record [`stored_quick_preset`] resolves for it.
#[uniffi::export]
pub fn stored_quick_preset_identities(
    store: String,
    model: String,
) -> Result<Vec<ModularStoredPresetIdentity>, ModularProfileStoreError> {
    let Some(versioned) = load_versioned(&store)? else {
        return Ok(Vec::new());
    };
    let snapshot = &versioned.library.snapshot;
    let mut names = snapshot
        .quick_presets
        .iter()
        .filter(|preset| models_match(&preset.key.model, &model))
        .map(|preset| preset.key.name.as_str())
        .collect::<Vec<_>>();
    names.sort_unstable();
    names.dedup();
    Ok(names
        .into_iter()
        .filter_map(|name| {
            let resolved = resolve_quick_preset(snapshot, &model, name)?;
            Some(ModularStoredPresetIdentity {
                name: name.to_owned(),
                revision: versioned
                    .quick_preset_revision(&resolved.key)
                    .unwrap_or_default(),
            })
        })
        .collect())
}

/// Resolves one stored quick preset of a snapshot by exact name and model.
///
/// The first exact model match wins; a name that only matches under the other
/// model spelling is used when no exact match exists. Both the read of one
/// record and the listing of every record resolve through this one rule, so a
/// listed identity always names the record a read of that name returns.
fn resolve_quick_preset<'a>(
    snapshot: &'a ProfileSnapshot,
    model: &str,
    name: &str,
) -> Option<&'a QuickPreset> {
    let mut matching = snapshot
        .quick_presets
        .iter()
        .filter(|preset| preset.key.name == name);
    let exact = matching.clone().find(|preset| preset.key.model == model);
    exact.or_else(|| matching.find(|preset| models_match(&preset.key.model, model)))
}

/// Loads the active snapshot of a migrated store.
fn load_snapshot(store: &str) -> Result<Option<ProfileSnapshot>, ModularProfileStoreError> {
    ProfileStore::new(store).load().map_err(Into::into)
}

/// Loads the active library of a migrated store with the version of every record.
fn load_versioned(store: &str) -> Result<Option<VersionedLibrary>, ModularProfileStoreError> {
    let library = ProfileStore::new(store).load_versioned_library()?;
    // The store may predate the signed limit. Never publish a version that Kotlin
    // would read differently through the JSON list and the UniFFI identities.
    if library.as_ref().is_some_and(|versioned| {
        versioned
            .quick_preset_revisions
            .iter()
            .any(|record| i64::try_from(record.revision).is_err())
    }) {
        return Err(ModularProfileStoreError::InvalidData);
    }
    Ok(library)
}

/// One stored quick preset together with the version of its record.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredQuickPreset {
    /// The committed record.
    pub preset: QuickPreset,
    /// The version of that record in the committed store.
    pub revision: u64,
}

/// The name and the version of one stored quick preset of a model.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularStoredPresetIdentity {
    /// The stored name.
    pub name: String,
    /// The version of that record in the committed store.
    pub revision: u64,
}

/// Loads the active snapshot of a store that must already exist.
fn load_required_snapshot(store: &str) -> Result<ProfileSnapshot, ModularProfileStoreError> {
    load_snapshot(store)?.ok_or(ModularProfileStoreError::Missing)
}

/// The number of stored profiles and quick presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ModularProfileStoreSummary {
    /// Stored equalizer profiles.
    pub equalizer_profiles: u32,
    /// Stored quick presets.
    pub quick_presets: u32,
}

/// Reads a store that a completed migration must have published.
///
/// The completed-migration marker is not enough on its own: a restored data
/// directory or a manual removal can lose the store while the marker stays. The
/// platform client checks this before it reports the migration as active, so a
/// missing or unreadable store becomes a typed cause with a repair retry instead
/// of a silently empty library.
#[uniffi::export]
pub fn stored_profile_store_summary(
    store: String,
) -> Result<ModularProfileStoreSummary, ModularProfileStoreError> {
    let snapshot = load_required_snapshot(&store)?;
    Ok(ModularProfileStoreSummary {
        equalizer_profiles: snapshot.equalizer_profiles.len() as u32,
        quick_presets: snapshot.quick_presets.len() as u32,
    })
}

/// The known-only model code of a model spelling stored by a client.
///
/// The shared import writes `ProfileKey.model` as the public code of a known model
/// (`SoundcoreA3954` -> `A3954`) and keeps any other value verbatim: an unknown
/// model or a legacy-only name such as `SoundcoreDevelopment` is not renamed into
/// a code the core does not recognize. A Room slot saved by the 1.x client always
/// carries that 1.x spelling, so the same shared rule resolves a slot or a stored
/// key; stripping the prefix is idempotent, so one rule resolves a store written
/// by either spelling.
pub fn stored_model_code(model: &str) -> &str {
    shared_model_code(model)
}

/// Whether a stored model key and a requested model address the same model.
pub fn models_match(stored: &str, requested: &str) -> bool {
    stored_model_code(stored) == stored_model_code(requested)
}

/// Loads one stored quick preset resolved by model and exact name.
///
/// The record is resolved by the shared rule of [`resolve_quick_preset`], so a
/// name listed by [`stored_quick_preset_identities`] reads back the record that
/// listing names.
pub fn stored_quick_preset(
    store: &str,
    model: &str,
    name: &str,
) -> Result<Option<StoredQuickPreset>, ModularProfileStoreError> {
    let Some(versioned) = load_versioned(store)? else {
        return Ok(None);
    };
    Ok(
        resolve_quick_preset(&versioned.library.snapshot, model, name).map(|preset| {
            StoredQuickPreset {
                revision: versioned
                    .quick_preset_revision(&preset.key)
                    .unwrap_or_default(),
                preset: preset.clone(),
            }
        }),
    )
}

/// The session request of a stored quick preset, and how many enabled fields stay in the store.
///
/// The projection itself is the shared [`openscq30_lib::client::saved_presets::quick_preset_values`]
/// rule, so the Android bridge and the Desktop pilot apply a stored 1.x preset the same way: the stored
/// mode, its manual strength and the equalizer curve become the one measured write the model can confirm,
/// and every other or unsupported stored field stays in the profile store counted in `omitted`.
pub fn quick_preset_values(
    preset: &QuickPreset,
    model: ModelDriver,
) -> (openscl4_session::QuickPresetValues, u32) {
    shared_preset_values(&preset.fields, model)
}

/// Why a local profile or quick-preset operation did not change the store.
#[derive(Debug)]
pub(super) enum ProfileWriteError {
    /// The requested value is not a valid profile, curve or field change.
    InvalidValue,
    /// The profile store could not be read or written.
    StoreUnavailable,
    /// The store cannot assign a new record version because its revision counter is exhausted.
    RevisionExhausted,
    /// The requested stored quick preset does not exist.
    PresetNotFound,
    /// The displayed record was replaced before confirmation.
    StaleStoredPreset,
    /// The saved curve or its resolved name changed after the catalog was published.
    StaleProfile,
    /// The session moved on while waiting for the store.
    StaleSession,
}

/// Reads the saved equalizer profiles of one model from the versioned store.
///
/// A missing store is the empty library a fresh install has before its first
/// save. A store that exists but cannot be read is an error instead of an empty
/// list, so the screen never presents a damaged library as no profiles.
pub(super) fn load_profile_readout(
    store: &str,
    model: &str,
) -> Result<Vec<(String, Vec<i16>)>, ModularProfileStoreError> {
    let Some(snapshot) = ProfileStore::new(store).load()? else {
        return Ok(Vec::new());
    };
    let mut profiles = snapshot
        .equalizer_profiles
        .into_iter()
        .filter(|profile| models_match(&profile.key.model, model))
        .map(|profile| (profile.key.name, profile.volume_adjustments))
        .collect::<Vec<_>>();
    profiles.sort_by(|left, right| left.0.cmp(&right.0));
    Ok(profiles)
}

/// Runs one store mutation against the latest committed library under the store lock.
fn update_library(
    store: &str,
    update: impl FnOnce(Option<&VersionedLibrary>) -> Option<ProfileLibrary>,
) -> Result<(), ProfileWriteError> {
    ProfileStore::new(store)
        .update_library(update)
        .map_err(write_error)
}

/// Keeps the typed cause of a failed store mutation.
fn write_error(error: ProfileStoreError) -> ProfileWriteError {
    match error {
        ProfileStoreError::RevisionExhausted => ProfileWriteError::RevisionExhausted,
        _ => ProfileWriteError::StoreUnavailable,
    }
}

fn clear_profile_deletion(library: &mut ProfileLibrary, model: &str, name: &str) {
    library
        .deleted_equalizer_profiles
        .retain(|key| !(models_match(&key.model, model) && key.name == name));
}

fn clear_preset_deletion(library: &mut ProfileLibrary, model: &str, name: &str) {
    library
        .deleted_quick_presets
        .retain(|key| !(models_match(&key.model, model) && key.name == name));
}

/// A background legacy merge can change the store without changing a session revision.
/// Compare just the affected model and key, using the same model aliases as the catalog.
fn profile_matches(
    shown: &[(String, Vec<i16>)],
    current: &ProfileSnapshot,
    model: &str,
    name: &str,
) -> bool {
    let displayed = shown
        .iter()
        .filter(|(key, _)| key == name)
        .map(|(_, curve)| curve);
    let stored = current
        .equalizer_profiles
        .iter()
        .filter(|profile| models_match(&profile.key.model, model) && profile.key.name == name)
        .map(|profile| &profile.volume_adjustments);
    displayed.eq(stored)
}

/// Resolve every name under the store lock. An ambiguous or changed key aborts
/// the entire batch, including any pending changes to deletion markers.
fn write_equalizer_profiles<'a>(
    store: &str,
    model: &str,
    shown: &[(String, Vec<i16>)],
    updates: impl IntoIterator<Item = (&'a str, Vec<i16>)>,
) -> Result<(), ProfileWriteError> {
    let mut result = Err(ProfileWriteError::StaleProfile);
    update_library(store, |current| {
        let mut library = current
            .map(|versioned| versioned.library.clone())
            .unwrap_or_default();
        for (requested, values) in updates {
            let Some(name) =
                profile_write_name(requested, shown.iter().map(|(key, _)| key.as_str()))
            else {
                result = Err(ProfileWriteError::InvalidValue);
                return None;
            };
            let current = profile_write_name(
                requested,
                library
                    .snapshot
                    .equalizer_profiles
                    .iter()
                    .filter(|profile| models_match(&profile.key.model, model))
                    .map(|profile| profile.key.name.as_str()),
            );
            if current != Some(name) || !profile_matches(shown, &library.snapshot, model, name) {
                return None;
            }
            clear_profile_deletion(&mut library, model, name);
            let profiles = &mut library.snapshot.equalizer_profiles;
            if let Some(existing) = profiles
                .iter_mut()
                .find(|profile| models_match(&profile.key.model, model) && profile.key.name == name)
            {
                existing.volume_adjustments = values;
            } else {
                profiles.push(EqualizerProfile {
                    key: ProfileKey {
                        model: stored_model_code(model).to_owned(),
                        name: name.to_owned(),
                    },
                    volume_adjustments: values,
                });
            }
        }
        result = Ok(());
        Some(library)
    })?;
    result
}

/// Saves the confirmed visible curve under `name` in the model's profile library.
pub(super) fn save_equalizer_profile(
    store: &str,
    state: &DeviceState,
    shown: &[(String, Vec<i16>)],
    name: &str,
) -> Result<(), ProfileWriteError> {
    if name.trim().is_empty() {
        return Err(ProfileWriteError::InvalidValue);
    }
    let curve = catalog::visible_curve(state).ok_or(ProfileWriteError::InvalidValue)?;
    if curve.is_empty() {
        return Err(ProfileWriteError::InvalidValue);
    }
    write_equalizer_profiles(store, state.model.code(), shown, [(name, curve)])
}

/// Deletes the named saved profile of one model and records its key as deleted.
///
/// The deletion marker keeps a later 1.x merge from resurrecting a profile the
/// user removed from the 2.0 store.
pub(super) fn delete_equalizer_profile(
    store: &str,
    model: &str,
    shown: &[(String, Vec<i16>)],
    name: &str,
) -> Result<(), ProfileWriteError> {
    // Older versions accepted even whitespace-only names. A delete targets
    // the precise stored key, never the canonical spelling of another record.
    let mut result = Ok(());
    update_library(store, |current| {
        let mut library = current
            .map(|versioned| versioned.library.clone())
            .unwrap_or_default();
        if !profile_matches(shown, &library.snapshot, model, name) {
            result = Err(ProfileWriteError::StaleProfile);
            return None;
        }
        let mut removed = Vec::new();
        library.snapshot.equalizer_profiles.retain(|profile| {
            let matches = models_match(&profile.key.model, model) && profile.key.name == name;
            if matches {
                removed.push(profile.key.clone());
            }
            !matches
        });
        if removed.is_empty() {
            return None;
        }
        clear_profile_deletion(&mut library, model, name);
        library.deleted_equalizer_profiles.extend(removed);
        Some(library)
    })?;
    result
}

/// Validates and imports a JSON profile document into the model's library.
///
/// Every profile in the document is validated before anything is written, so
/// an invalid document leaves both the store and its deleted markers untouched.
pub(super) fn import_equalizer_profiles(
    store: &str,
    state: &DeviceState,
    shown: &[(String, Vec<i16>)],
    document: &str,
) -> Result<(), ProfileWriteError> {
    let (band_count, fraction_digits, min, max) =
        catalog::profile_constraints(state).ok_or(ProfileWriteError::InvalidValue)?;
    let parsed = equalizer::parse_profiles(document).ok_or(ProfileWriteError::InvalidValue)?;
    let constraints = ProfileConstraints {
        band_count,
        fraction_digits,
        min,
        max,
    };
    let validated =
        validated_import(&parsed, &constraints).ok_or(ProfileWriteError::InvalidValue)?;
    write_equalizer_profiles(store, state.model.code(), shown, validated)
}

/// Reads every stored quick preset of one model as JSON for the profile editor.
///
/// Every entry carries the version of its record, so the client can bind an
/// action to the record it displayed instead of to the name alone.
#[uniffi::export]
pub fn stored_quick_presets_json(
    store: String,
    model: String,
) -> Result<String, ModularProfileStoreError> {
    let Some(versioned) = load_versioned(&store)? else {
        return Ok("[]".to_owned());
    };
    let mut presets = versioned
        .library
        .snapshot
        .quick_presets
        .iter()
        .filter(|preset| models_match(&preset.key.model, &model))
        .map(|preset| {
            serde_json::to_value(&preset.fields).map(|fields| {
                serde_json::json!({
                    "name": preset.key.name,
                    "fields": fields,
                    "revision": versioned
                        .quick_preset_revision(&preset.key)
                        .unwrap_or_default(),
                })
            })
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| ModularProfileStoreError::InvalidData)?;
    presets.sort_by(|left, right| {
        left["name"]
            .as_str()
            .unwrap_or_default()
            .cmp(right["name"].as_str().unwrap_or_default())
    });
    serde_json::to_string(&presets).map_err(|_| ModularProfileStoreError::InvalidData)
}

/// Builds the stored 1.x fields of one quick preset from the confirmed catalog.
///
/// The same writable, readable controls the legacy client captured are saved
/// (actions and the local import/export operations are not values); every
/// field starts disabled, exactly as a newly saved 1.x preset did. Unsupported
/// settings stay in the store and are reported as omitted when the preset is
/// applied rather than silently dropped.
pub(super) fn quick_preset_fields_from_catalog(
    catalog_entries: &[ModularCatalogEntry],
) -> Vec<QuickPresetField> {
    let mut seen = HashSet::new();
    let mut fields = Vec::new();
    for entry in catalog_entries {
        let setting_id = entry.setting_id.0;
        let setting = &entry.setting.0;
        if !captures_preset_field(setting_id, setting) {
            continue;
        }
        if !seen.insert(setting_id) {
            continue;
        }
        let Ok(value) = serde_json::to_value(Value::from(setting.clone()))
            .and_then(serde_json::from_value::<PresetValue>)
        else {
            continue;
        };
        fields.push(QuickPresetField {
            setting_id: setting_id.to_string(),
            value,
            is_enabled: false,
        });
    }
    fields
}

/// Saves or refreshes the named quick preset from the confirmed catalog fields.
///
/// Saving over an existing preset keeps every enabled flag by setting id and
/// retains stored fields the current confirmed state did not report, exactly
/// as the legacy save kept unavailable fields.
pub(super) fn save_quick_preset(
    store: &str,
    model: &str,
    name: &str,
    fields: Vec<QuickPresetField>,
) -> Result<(), ProfileWriteError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ProfileWriteError::InvalidValue);
    }
    update_library(store, |current| {
        let mut library = current
            .map(|versioned| versioned.library.clone())
            .unwrap_or_default();
        clear_preset_deletion(&mut library, model, name);
        let existing_fields = library
            .snapshot
            .quick_presets
            .iter()
            .find(|preset| models_match(&preset.key.model, model) && preset.key.name == name)
            .map(|preset| preset.fields.clone());
        let fields = merge_captured_preset_fields(existing_fields.as_deref(), fields);
        if let Some(existing) = library
            .snapshot
            .quick_presets
            .iter_mut()
            .find(|preset| models_match(&preset.key.model, model) && preset.key.name == name)
        {
            existing.fields = fields;
            existing.key.name = name.to_owned();
        } else {
            library.snapshot.quick_presets.push(QuickPreset {
                key: ProfileKey {
                    model: stored_model_code(model).to_owned(),
                    name: name.to_owned(),
                },
                fields,
            });
        }
        Some(library)
    })
}

/// Keep the migrated deletion marker so a later import cannot restore this record.
pub(super) fn delete_quick_preset(
    store: &str,
    target: &super::types::ModularStoredPresetTarget,
    still_connected: impl FnOnce() -> bool,
) -> Result<(), ProfileWriteError> {
    edit_quick_preset(store, target, still_connected, |library, index| {
        let removed = library.snapshot.quick_presets.remove(index);
        clear_preset_deletion(library, &target.model, &target.name);
        library.deleted_quick_presets.push(removed.key);
        true
    })
}

pub(super) fn toggle_quick_preset_field(
    store: &str,
    target: &super::types::ModularStoredPresetTarget,
    setting_id: &str,
    enabled: bool,
    still_connected: impl FnOnce() -> bool,
) -> Result<(), ProfileWriteError> {
    edit_quick_preset(store, target, still_connected, |library, index| {
        let preset = &mut library.snapshot.quick_presets[index];
        apply_preset_field_toggle(&mut preset.fields, setting_id, enabled)
    })
}

/// Validate against the same locked library we commit. In particular, two
/// records with equal fields on either side of a deletion are distinct.
fn edit_quick_preset(
    store: &str,
    target: &super::types::ModularStoredPresetTarget,
    still_connected: impl FnOnce() -> bool,
    edit: impl FnOnce(&mut ProfileLibrary, usize) -> bool,
) -> Result<(), ProfileWriteError> {
    let mut result = Err(ProfileWriteError::PresetNotFound);
    update_library(store, |current| {
        let current = current?;
        let index = current
            .library
            .snapshot
            .quick_presets
            .iter()
            .position(|p| models_match(&p.key.model, &target.model) && p.key.name == target.name)?;
        let key = &current.library.snapshot.quick_presets[index].key;
        if current
            .quick_preset_at_revision(key, target.preset_revision)
            .is_none()
        {
            result = Err(ProfileWriteError::StaleStoredPreset);
            return None;
        }
        if !still_connected() {
            result = Err(ProfileWriteError::StaleSession);
            return None;
        }
        let mut library = current.library.clone();
        result = Ok(());
        edit(&mut library, index).then_some(library)
    })?;
    result
}

/// Builds one quick preset for the bridge tests.
#[cfg(test)]
pub fn test_quick_preset(
    model: &str,
    name: &str,
    fields: Vec<openscl4_profiles::QuickPresetField>,
) -> QuickPreset {
    QuickPreset {
        key: openscl4_profiles::ProfileKey {
            model: model.to_owned(),
            name: name.to_owned(),
        },
        fields,
    }
}

/// Builds one quick preset field for the bridge tests.
#[cfg(test)]
pub fn test_preset_field(
    setting_id: &str,
    value: PresetValue,
    is_enabled: bool,
) -> openscl4_profiles::QuickPresetField {
    openscl4_profiles::QuickPresetField {
        setting_id: setting_id.to_owned(),
        value,
        is_enabled,
    }
}

#[cfg(test)]
mod tests {
    use openscl4_models::{SoundMode, SoundModeSetting};

    use super::*;

    #[test]
    fn a_known_model_resolves_through_its_public_code() {
        assert!(models_match("SoundcoreA3954", "A3954"));
        assert!(models_match("A3954", "SoundcoreA3954"));
        assert!(models_match("SoundcoreD1202C", "D1202C"));
        assert!(models_match("A3954", "A3954"));
        assert!(!models_match("SoundcoreA3062", "A3954"));
        assert!(!models_match("SoundcoreA3954", "SoundcoreA3062"));
    }

    #[test]
    fn an_unknown_model_keeps_its_stored_spelling() {
        // The shared contract keeps a value without a known public code verbatim,
        // so two spellings of an unknown model are two different keys.
        assert_eq!(
            stored_model_code("SoundcoreUnknownModel"),
            "SoundcoreUnknownModel"
        );
        assert_eq!(stored_model_code("UnknownModel"), "UnknownModel");
        assert_eq!(
            stored_model_code("SoundcoreDevelopment"),
            "SoundcoreDevelopment"
        );
        assert_eq!(stored_model_code("SoundcoreA3954"), "A3954");
        assert!(models_match(
            "SoundcoreUnknownModel",
            "SoundcoreUnknownModel"
        ));
        assert!(!models_match("SoundcoreUnknownModel", "UnknownModel"));
        assert!(models_match("SoundcoreDevelopment", "SoundcoreDevelopment"));
        assert!(!models_match("SoundcoreDevelopment", "Development"));
    }

    #[test]
    fn a_positioned_driver_applies_the_stored_mode_and_strength() {
        let preset = test_quick_preset(
            "A3954",
            "Ночной",
            vec![
                test_preset_field(
                    "ambientSoundMode",
                    PresetValue::String("NoiseCanceling".to_owned()),
                    true,
                ),
                test_preset_field("manualNoiseCanceling", PresetValue::I32(3), true),
            ],
        );

        let (values, omitted) = quick_preset_values(&preset, ModelDriver::A3954);

        assert_eq!(
            values.sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 9,
            }),
            "the shared scale carries strength 3 as position 9"
        );
        assert_eq!(values.ambient_sound_mode, None);
        assert_eq!(omitted, 0);
    }

    #[test]
    fn a_mode_only_driver_counts_the_stored_strength_as_omitted() {
        let preset = test_quick_preset(
            "A3062",
            "Ночной",
            vec![
                test_preset_field(
                    "ambientSoundMode",
                    PresetValue::String("NoiseCanceling".to_owned()),
                    true,
                ),
                test_preset_field("manualNoiseCanceling", PresetValue::I32(3), true),
            ],
        );

        let (values, omitted) = quick_preset_values(&preset, ModelDriver::A3062);

        assert_eq!(
            values.sound_mode, None,
            "the driver has no measured position write"
        );
        assert_eq!(values.ambient_sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            omitted, 1,
            "the driver confirms only the mode, so the stored level is not reported as applied"
        );
    }

    #[test]
    fn a_strength_of_another_mode_is_omitted() {
        let preset = test_quick_preset(
            "A3954",
            "Нормальный",
            vec![
                test_preset_field(
                    "ambientSoundMode",
                    PresetValue::String("Normal".to_owned()),
                    true,
                ),
                test_preset_field("manualNoiseCanceling", PresetValue::I32(3), true),
            ],
        );

        let (values, omitted) = quick_preset_values(&preset, ModelDriver::A3954);

        assert_eq!(
            values.sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::Normal,
                position: 6,
            })
        );
        assert_eq!(omitted, 1, "the normal mode ignores the stored strength");
    }

    /// The bridge reports the shared rule's exact values and omitted count, including the models whose
    /// writes cannot express the stored mode or curve.
    #[test]
    fn the_bridge_keeps_the_shared_projection_values_for_its_models() {
        let preset = test_quick_preset(
            "A3954",
            "Работа",
            vec![
                test_preset_field(
                    "ambientSoundMode",
                    PresetValue::String("NoiseCanceling".to_owned()),
                    true,
                ),
                test_preset_field("manualNoiseCanceling", PresetValue::I32(3), true),
                test_preset_field(
                    "volumeAdjustments",
                    PresetValue::I16Vec(vec![60, 0, -30, 15, 0, 45, -60, 30, 0, -15]),
                    true,
                ),
            ],
        );
        let curve = openscq30_lib::client::saved_presets::saved_curve(&[
            60, 0, -30, 15, 0, 45, -60, 30, 0, -15,
        ]);

        let (values, omitted) = quick_preset_values(&preset, ModelDriver::A3954);
        assert_eq!(
            values,
            openscl4_session::QuickPresetValues {
                sound_mode: Some(SoundModeSetting {
                    mode: SoundMode::NoiseCanceling,
                    position: 9,
                }),
                ambient_sound_mode: None,
                equalizer: Some(curve),
            }
        );
        assert_eq!(omitted, 0);

        let (values, omitted) = quick_preset_values(&preset, ModelDriver::A3909);
        assert_eq!(
            values,
            openscl4_session::QuickPresetValues {
                equalizer: Some(curve),
                ..openscl4_session::QuickPresetValues::default()
            },
            "the acknowledgement-only model keeps only the curve"
        );
        assert_eq!(omitted, 2, "the mode and its strength stay in the store");

        let (values, omitted) = quick_preset_values(&preset, ModelDriver::A3116);
        assert_eq!(values, openscl4_session::QuickPresetValues::default());
        assert_eq!(
            omitted, 3,
            "the Motion+ keeps its mode, strength and legacy curve out of the measured write"
        );
    }

    #[test]
    fn an_exhausted_revision_counter_has_a_typed_bridge_error() {
        let write = write_error(ProfileStoreError::RevisionExhausted);
        assert!(matches!(write, ProfileWriteError::RevisionExhausted));
        let unavailable = write_error(ProfileStoreError::MissingModel);
        assert!(matches!(unavailable, ProfileWriteError::StoreUnavailable));
        // A read never assigns a record version, so the read vocabulary cannot report exhaustion.
        let read = ModularProfileStoreError::from(ProfileStoreError::RevisionExhausted);
        assert!(matches!(read, ModularProfileStoreError::Unreadable));
        let migration = ModularLegacyMigrationError::from(ProfileMigrationError::Store(
            ProfileStoreError::RevisionExhausted,
        ));
        assert!(matches!(
            migration,
            ModularLegacyMigrationError::StoreRevisionExhausted
        ));
    }
}
