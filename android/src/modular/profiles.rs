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
    registry,
};
use openscl4_profiles::{
    PresetValue, ProfileSnapshot, ProfileStore, ProfileStoreError, QuickPreset,
};
use openscq30_lib::{
    client::sound_mode::{ambient_mode, scale_position},
    storage::{ProfileMigrationError, ProfileMigrationOutcome, migrate_legacy_profiles},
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
/// (`A3954`); both resolve to the same entries through [`stored_model_code`], so
/// a Room slot stored by the 1.x client keeps resolving on the base revision and
/// after #273 normalizes the stored keys. A missing store is an empty library,
/// not an error: the migration may not have run yet; the completed-migration
/// marker check is what reports a lost store.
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
/// The shared migration contract **after #273** writes `ProfileKey.model` as the
/// public code of a known model (`SoundcoreA3954` -> `A3954`) and keeps any other
/// value verbatim: an unknown model or a legacy-only name such as
/// `SoundcoreDevelopment` is not renamed into a code the core does not
/// recognize. On the current base revision the shared migration still copies the
/// 1.x `device_model` verbatim, and a Room slot saved by the 1.x client always
/// carries that 1.x spelling, so this is the single rule that maps a slot or a
/// stored key onto the shared model key: stripping the prefix is idempotent, so
/// the same rule resolves a store written before #273 and one written after it.
pub fn stored_model_code(model: &str) -> &str {
    let code = model.strip_prefix("Soundcore").unwrap_or(model);
    if registry::by_code(code).is_some() {
        code
    } else {
        model
    }
}

/// Whether a stored model key and a requested model address the same model.
pub fn models_match(stored: &str, requested: &str) -> bool {
    stored_model_code(stored) == stored_model_code(requested)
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
/// The shared client rules translate the stored mode and its manual strength:
/// `openscq30_lib::client::sound_mode::scale_position` owns the scale, exactly as
/// the desktop pilot uses it. A 1.x preset also stores every other setting; those
/// fields stay in the profile store but are not part of this projection, so they
/// are counted in `omitted` instead of being silently dropped from the store.
pub fn quick_preset_values(
    preset: &QuickPreset,
    state: DeviceState,
) -> (openscl4_session::QuickPresetValues, u32) {
    let mut values = openscl4_session::QuickPresetValues::default();
    let mut omitted = 0_u32;
    let mut mode = None;
    let mut noise_canceling = None;
    let mut transparency = None;
    let mut strength_fields = 0_u32;
    for field in preset.fields.iter().filter(|field| field.is_enabled) {
        match field.setting_id.as_str() {
            // A 1.x preset stores the mode as its enum name, for example
            // `"NoiseCanceling"`; older captures may hold a lower-case variant.
            "ambientSoundMode" => match stored_mode(&field.value) {
                Some(stored) => mode = Some(stored),
                None => omitted += 1,
            },
            "manualNoiseCanceling" => match field.value {
                PresetValue::I32(strength) => {
                    noise_canceling = Some(strength);
                    strength_fields += 1;
                }
                _ => omitted += 1,
            },
            "manualTransparency" => match field.value {
                PresetValue::I32(strength) => {
                    transparency = Some(strength);
                    strength_fields += 1;
                }
                _ => omitted += 1,
            },
            "volumeAdjustments" => match equalizer(&field.value, state.model) {
                Some(setting) => values.equalizer = Some(setting),
                None => omitted += 1,
            },
            _ => omitted += 1,
        }
    }
    if let Some(mode) = mode {
        let strength = match mode {
            SoundMode::NoiseCanceling => noise_canceling,
            SoundMode::Transparency => transparency,
            SoundMode::Normal | SoundMode::AirplaneMode => None,
        }
        // A client accepted a stored strength may be out of the writable range;
        // clamping belongs to the client layer, exactly as in the desktop pilot.
        .map(|strength| strength.clamp(1, 5));
        // A strength that belongs to another mode than the stored one is not
        // applied; it is stored data outside this preset's mode and counts as
        // omitted instead of disappearing from the projection.
        let unused_strengths = match mode {
            SoundMode::NoiseCanceling => strength_fields - u32::from(noise_canceling.is_some()),
            SoundMode::Transparency => strength_fields - u32::from(transparency.is_some()),
            SoundMode::Normal | SoundMode::AirplaneMode => strength_fields,
        };
        let position = shared_mode_name(mode).and_then(|name| scale_position(name, strength));
        let applied = match (position, state.model.capabilities()) {
            (Some(position), capabilities) if capabilities.positioned_sound_mode_write => {
                match u8::try_from(position) {
                    Ok(position) => {
                        values.sound_mode = Some(SoundModeSetting { mode, position });
                        true
                    }
                    Err(_) => false,
                }
            }
            (_, capabilities) if capabilities.ambient_sound_mode_write => {
                values.ambient_sound_mode = Some(mode);
                true
            }
            // A mode the shared scale does not show and the model does not write
            // through the ambient setting stays stored and is reported as omitted.
            _ => false,
        };
        if applied {
            omitted += unused_strengths;
        } else {
            // The mode itself is outside the projection, so its strength fields
            // are not applied either.
            omitted += 1 + strength_fields;
        }
    } else if strength_fields > 0 {
        // A strength without its mode cannot be expressed as a measured write:
        // the preset is refused instead of confirming the current state.
        omitted += strength_fields;
    }
    (values, omitted)
}

/// Parses the stored 1.x sound-mode value against the shared mode names.
fn stored_mode(value: &PresetValue) -> Option<SoundMode> {
    let name = match value {
        PresetValue::String(name) => name.as_str(),
        PresetValue::OptionalString(Some(name)) => name.as_str(),
        _ => return None,
    };
    let name = name.trim();
    if name.eq_ignore_ascii_case(ambient_mode::NORMAL) {
        Some(SoundMode::Normal)
    } else if name.eq_ignore_ascii_case(ambient_mode::NOISE_CANCELING) {
        Some(SoundMode::NoiseCanceling)
    } else if name.eq_ignore_ascii_case(ambient_mode::TRANSPARENCY) {
        Some(SoundMode::Transparency)
    } else if name.eq_ignore_ascii_case(ambient_mode::AIRPLANE) {
        Some(SoundMode::AirplaneMode)
    } else {
        None
    }
}

/// The shared ambient mode name of a core mode.
fn shared_mode_name(mode: SoundMode) -> Option<&'static str> {
    match mode {
        SoundMode::Normal => Some(ambient_mode::NORMAL),
        SoundMode::NoiseCanceling => Some(ambient_mode::NOISE_CANCELING),
        SoundMode::Transparency => Some(ambient_mode::TRANSPARENCY),
        SoundMode::AirplaneMode => None,
    }
}

/// Converts a stored 1.x curve into the model's measured shared curve.
///
/// The shared curve has ten bands, so a saved shorter one is padded with flat
/// bands and a longer one keeps its first ten, exactly as the desktop pilot
/// converts a saved profile. The wire range stays the session's rule: an
/// out-of-range curve is refused before a frame instead of being changed here.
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
    for (band, gain) in volume_adjustments.iter_mut().zip(gains) {
        *band = *gain;
    }
    Some(EqualizerSetting {
        preset_id: LEGACY_CUSTOM_EQUALIZER_PRESET_ID,
        volume_adjustments,
    })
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
}
