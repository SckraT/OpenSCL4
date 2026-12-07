//! Profile library of the Android pilot: the 1.x migration and stored quick presets.
//!
//! The migration itself is owned by the shared storage layer
//! ([`openscq30_lib::storage::migrate_legacy_profiles`]): it copies the source
//! read-only through the SQLite backup API, retains that snapshot beside the
//! destination and publishes the complete versioned store with one atomic
//! rename. This adapter only translates its typed outcome and errors into the
//! boundary vocabulary the Android client can report, and reads the migrated
//! store for the pilot's quick presets.
//!
//! The store keys keep the model code they were imported with. A 1.x database
//! names a model `SoundcoreA3954`, while the modular core publishes the public
//! code `A3954`; [`public_model_code`] is the one place that reconciles the two,
//! so a Room slot still resolves by its stored model and preset name before and
//! after the shared migration starts publishing public model codes.

use std::path::Path;

use openscl4_models::{
    DeviceState, EQUALIZER_BANDS, EqualizerSetting, ModelDriver, SoundMode, SoundModeSetting,
};
use openscl4_profiles::{
    PresetValue, ProfileSnapshot, ProfileStore, ProfileStoreError, QuickPreset,
};
use openscq30_lib::storage::{
    ProfileMigrationError, ProfileMigrationOutcome, migrate_legacy_profiles,
};

/// The custom-curve preset marker of the 1.x equalizer profiles.
///
/// Every model the Android pilot exposes writes a custom curve with this marker;
/// the A3116 keeps its own marker and stays outside the pilot's projection.
const LEGACY_CUSTOM_EQUALIZER_PRESET_ID: u16 = 0xfefe;

/// Which snapshot is active after the 1.x migration.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ModularLegacyMigrationOutcome {
    /// The shared migration published the imported 1.x data.
    Imported,
    /// A complete profile store was already active; the source was not read.
    AlreadyActive,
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
    /// The store file is missing or unreadable.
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
    }
}

/// Imports the 1.x profiles and quick presets into the versioned profile store.
///
/// The source database is opened read-only and is never modified. Its snapshot is
/// retained at `backup` before the destination is published, so an interrupted or
/// failed attempt can be retried without the source and a later successful retry
/// reads the same snapshot. Publishing the complete destination file is the
/// migration marker: a retry after success reports [`ModularLegacyMigrationOutcome::AlreadyActive`]
/// without reading the source. This function performs blocking filesystem and
/// SQLite work and must be called off the UI thread.
#[uniffi::export]
pub fn migrate_legacy_profile_store(
    source: String,
    backup: String,
    destination: String,
) -> Result<ModularLegacyMigrationOutcome, ModularLegacyMigrationError> {
    match migrate_legacy_profiles(
        Path::new(&source),
        Path::new(&backup),
        Path::new(&destination),
    )? {
        ProfileMigrationOutcome::Imported => Ok(ModularLegacyMigrationOutcome::Imported),
        ProfileMigrationOutcome::AlreadyActive => Ok(ModularLegacyMigrationOutcome::AlreadyActive),
    }
}

/// The names of the quick presets a migrated store holds for one model.
///
/// The model may be a 1.x model name (`SoundcoreA3954`) or a public model code
/// (`A3954`); both resolve to the same entries so a Room slot stored by the 1.x
/// client keeps resolving after the migration started publishing public codes.
/// A missing store is an empty library, not an error: the migration may not have
/// run yet.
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

/// Loads the active snapshot of a migrated store.
fn load_snapshot(store: &str) -> Result<Option<ProfileSnapshot>, ModularProfileStoreError> {
    ProfileStore::new(store).load().map_err(Into::into)
}

/// The public model code the modular core reports for a stored model name.
///
/// The shared migration keeps the 1.x model names until the desktop migration
/// normalizes them to public codes; comparing both spellings keeps the Android
/// preset library independent of that change.
fn public_model_code(model: &str) -> &str {
    model.strip_prefix("Soundcore").unwrap_or(model)
}

/// Whether a stored model name and a requested model name address the same model.
pub fn models_match(stored: &str, requested: &str) -> bool {
    stored == requested || public_model_code(stored) == public_model_code(requested)
}

/// Loads one stored quick preset resolved by model and exact name.
///
/// The first exact model match wins; a name that only matches under the other
/// model spelling is used when no exact match exists.
pub fn stored_quick_preset(
    store: &str,
    model: &str,
    name: &str,
) -> Result<Option<QuickPreset>, ModularProfileStoreError> {
    let Some(snapshot) = load_snapshot(store)? else {
        return Ok(None);
    };
    let mut matching = snapshot
        .quick_presets
        .iter()
        .filter(|preset| preset.key.name == name);
    let exact = matching
        .clone()
        .find(|preset| preset.key.model == model)
        .cloned();
    Ok(exact.or_else(|| {
        matching
            .find(|preset| models_match(&preset.key.model, model))
            .cloned()
    }))
}

/// The fields of one stored quick preset the pilot's session projection can write.
///
/// The pilot exposes the sound mode and the equalizer. A 1.x preset also stores
/// every other setting; those fields stay in the profile store but are not part
/// of this projection, so they are counted in `omitted` instead of being
/// silently dropped from the store.
pub fn quick_preset_values(
    preset: &QuickPreset,
    state: DeviceState,
) -> (openscl4_session::QuickPresetValues, u32) {
    let mut values = openscl4_session::QuickPresetValues::default();
    let mut omitted = 0_u32;
    for field in preset.fields.iter().filter(|field| field.is_enabled) {
        match field.setting_id.as_str() {
            // A 1.x preset stores the mode as its enum name, for example
            // `"NoiseCanceling"`; older captures may hold a lower-case variant.
            "ambientSoundMode" => match sound_mode(&field.value) {
                Some(mode) => match positioned_mode(state.model, mode) {
                    Some(setting) => values.sound_mode = Some(setting),
                    None if state.model.capabilities().ambient_sound_mode_write => {
                        values.ambient_sound_mode = Some(mode);
                    }
                    // The pilot only offers the measured writable positions; a
                    // mode without one stays stored and is reported as omitted.
                    None => omitted += 1,
                },
                None => omitted += 1,
            },
            "volumeAdjustments" => match equalizer(&field.value, state.model) {
                Some(setting) => values.equalizer = Some(setting),
                None => omitted += 1,
            },
            _ => omitted += 1,
        }
    }
    (values, omitted)
}

/// Parses the stored 1.x sound-mode value.
fn sound_mode(value: &PresetValue) -> Option<SoundMode> {
    let PresetValue::String(name) = value else {
        return None;
    };
    let name = name.trim();
    if name.eq_ignore_ascii_case("normal") {
        Some(SoundMode::Normal)
    } else if name.eq_ignore_ascii_case("noisecanceling") {
        Some(SoundMode::NoiseCanceling)
    } else if name.eq_ignore_ascii_case("transparency") {
        Some(SoundMode::Transparency)
    } else if name.eq_ignore_ascii_case("airplanemode") {
        Some(SoundMode::AirplaneMode)
    } else {
        None
    }
}

/// The measured positioned write of a stored mode, when the model has one.
fn positioned_mode(model: ModelDriver, mode: SoundMode) -> Option<SoundModeSetting> {
    if !model.capabilities().positioned_sound_mode_write {
        return None;
    }
    match mode {
        SoundMode::Normal => Some(SoundModeSetting::NORMAL),
        SoundMode::NoiseCanceling => Some(SoundModeSetting::NOISE_CANCELING),
        // The shared core names no writable position for transparency or
        // airplane mode; those stay read values of the measured state.
        SoundMode::Transparency | SoundMode::AirplaneMode => None,
    }
}

/// Converts a stored 1.x curve into the model's measured shared curve.
///
/// The 1.x registration stores the bands it showed for the model; a model with
/// fewer measured bands than the ten-band shared setting leaves the remaining
/// bands at zero, exactly as the legacy handler normalized an imported curve.
fn equalizer(value: &PresetValue, model: ModelDriver) -> Option<EqualizerSetting> {
    // The A3116 writes a custom curve with its own marker and is outside the
    // pilot's supported models.
    if model == ModelDriver::A3116 || !model.capabilities().equalizer_write {
        return None;
    }
    let PresetValue::I16Vec(gains) = value else {
        return None;
    };
    let mut volume_adjustments = [0_i16; EQUALIZER_BANDS];
    for (slot, gain) in volume_adjustments
        .iter_mut()
        .zip(gains.iter().take(model.equalizer_bands()))
    {
        *slot = *gain;
    }
    let setting = EqualizerSetting {
        preset_id: LEGACY_CUSTOM_EQUALIZER_PRESET_ID,
        volume_adjustments,
    };
    model.equalizer_is_writable(setting).then_some(setting)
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
    use super::*;

    #[test]
    fn legacy_and_public_model_codes_name_the_same_model() {
        assert!(models_match("SoundcoreA3954", "A3954"));
        assert!(models_match("A3954", "SoundcoreA3954"));
        assert!(models_match("SoundcoreD1202C", "D1202C"));
        assert!(models_match("A3954", "A3954"));
        assert!(!models_match("SoundcoreA3062", "A3954"));
        assert!(!models_match("SoundcoreA3954", "SoundcoreA3062"));
    }

    #[test]
    fn a_model_name_without_the_legacy_prefix_is_kept_as_is() {
        assert_eq!(public_model_code("A3954"), "A3954");
        assert_eq!(public_model_code("D1202C"), "D1202C");
        assert_eq!(public_model_code("SoundcoreA3954"), "A3954");
    }
}
