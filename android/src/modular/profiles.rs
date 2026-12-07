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

use std::path::Path;

use openscl4_models::{ModelDriver, SoundMode, SoundModeSetting};
use openscl4_profiles::{
    PresetValue, ProfileSnapshot, ProfileStore, ProfileStoreError, QuickPreset,
};
use openscq30_lib::{
    client::saved_presets::{saved_curve, stored_mode, stored_position},
    storage::{
        ProfileMergeOutcome, ProfileMigrationError, merge_legacy_profiles,
        stored_model_code as shared_model_code,
    },
};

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
/// The stored mode, its manual strength and the equalizer curve are converted by the shared
/// [`openscq30_lib::client::saved_presets`] helpers, the same conversions the Desktop pilot uses; the
/// pilot only decides which of the model's measured writes can express them. A 1.x preset also stores
/// every other setting; those fields stay in the profile store but are not part of this projection, so
/// they are counted in `omitted` instead of being silently dropped from the store.
///
/// A driver that can write only the mode cannot confirm a level: every stored strength, including the
/// one of the projected mode, stays outside the confirmed write and is counted as omitted rather than
/// being reported as applied.
pub fn quick_preset_values(
    preset: &QuickPreset,
    model: ModelDriver,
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
            "ambientSoundMode" => {
                let name = match &field.value {
                    PresetValue::String(name) => Some(name.as_str()),
                    PresetValue::OptionalString(Some(name)) => Some(name.as_str()),
                    _ => None,
                };
                mode = name.and_then(stored_mode);
                if mode.is_none() {
                    omitted += 1;
                }
            }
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
            "volumeAdjustments" => match &field.value {
                PresetValue::I16Vec(gains) if model != ModelDriver::A3116 => {
                    if model.capabilities().equalizer_write {
                        // The A3116 writes a custom curve with its own marker and is
                        // outside the pilot's supported models; every other model
                        // uses the shared custom-curve write.
                        values.equalizer = Some(saved_curve(gains));
                    } else {
                        omitted += 1;
                    }
                }
                _ => omitted += 1,
            },
            _ => omitted += 1,
        }
    }
    if let Some(mode) = mode {
        // The strength the stored mode uses; a strength of another stored mode is
        // not applied and is reported as omitted below.
        let strength = match mode {
            SoundMode::NoiseCanceling => noise_canceling,
            SoundMode::Transparency => transparency,
            SoundMode::Normal | SoundMode::AirplaneMode => None,
        };
        let position = stored_position(mode, strength);
        if position.is_some() && model.capabilities().positioned_sound_mode_write {
            if let Some(position) = position {
                values.sound_mode = Some(SoundModeSetting { mode, position });
            }
            omitted += strength_fields - u32::from(strength.is_some());
        } else if model.capabilities().ambient_sound_mode_write {
            values.ambient_sound_mode = Some(mode);
            // The mode-only write cannot confirm a level, so every stored strength
            // stays outside the confirmed write.
            omitted += strength_fields;
        } else {
            // The mode itself is outside the projection, so its strength fields are
            // not applied either.
            omitted += 1 + strength_fields;
        }
    } else if strength_fields > 0 {
        // A strength without its mode cannot be expressed as a measured write:
        // the preset is refused instead of confirming the current state.
        omitted += strength_fields;
    }
    (values, omitted)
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
}
