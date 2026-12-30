//! The pilot's equalizer profiles and quick presets, kept in the versioned [`ProfileStore`].
//!
//! Only what the card shows is saved: the sound mode, its position when reported, and the equalizer curve.
//! A stored quick preset uses the OpenSCL4 1.x field spelling (`ambientSoundMode`, `manualNoiseCanceling`,
//! `manualTransparency`, `volumeAdjustments`). That is the spelling the first-start import of the 1.x
//! profiles and presets (`super::migration`) writes, so a migrated preset is applied from this store
//! without translating its fields again. A failed import leaves the library unavailable instead of
//! replacing the kept source or the retained snapshot with an empty store.
//!
//! The shared client rules are not reimplemented here: the mode/strength scale and the preset match rule come
//! from `openscq30_lib::client`, the same module the release clients use (`docs/agents/review-standards.md`
//! requires that). The modern session owns admission and the wire range of the curve, so the saved gains are
//! written as saved and the session refuses an out-of-range curve before a frame; only the shared band count is
//! applied to a shorter saved curve.
//!
//! The store belongs to the caller: the pilot passes the application configuration directory, and the tests
//! pass a temporary directory, so no test touches the user's profiles.

use std::borrow::Cow;

use openscl4_models::{
    EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerSetting, ModelDriver, SoundMode,
    SoundModeSetting,
};
use openscl4_profiles::{
    EqualizerProfile, PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, ProfileStoreError,
    QuickPreset, QuickPresetField, QuickPresetRevision, VersionedLibrary,
};
use openscl4_session::QuickPresetValues;
use openscq30_lib::{
    client::{
        SettingMap,
        equalizer::{TransferProfile, profile_write_name, validated_import},
        presets::{PresetStatus, preset_summary},
        quick_presets::set_quick_preset_field_enabled,
        saved_presets::{quick_preset_values, saved_curve, stored_mode_name},
        sound_mode::{self, ambient_mode, scale_mode, sound_mode_scale_settings},
    },
    equalizer_profiles::ProfileConstraints,
    settings::{Equalizer, Range, Setting, SettingId, Value},
    storage::{QuickPreset as SharedPreset, QuickPresetField as SharedField},
};

/// The legacy A3954 marker for user-defined equalizer gains; [`crate::equalizer::CUSTOM_PRESET_ID`] owns the value.
pub(super) use crate::equalizer::CUSTOM_PRESET_ID;

/// The sound mode and curve the card currently confirms, which a new profile or preset saves.
#[derive(Clone, Copy, Default)]
pub(super) struct Current {
    pub(super) sound_mode: Option<SoundModeSetting>,
    pub(super) ambient_sound_mode: Option<SoundMode>,
    pub(super) equalizer: Option<EqualizerSetting>,
}

/// Why the library could not be read or written. It keeps the store's own typed cause for the card's stable
/// variant and adds the states the store itself cannot report: a store whose read failed stays read-only so a
/// save cannot silently replace data the window never saw, and an empty name or an empty preset is refused
/// before it becomes a committed entry.
#[derive(Debug)]
pub(super) enum LibraryError {
    /// The store reported a typed failure.
    Store(ProfileStoreError),
    /// The store could not be read, so it is not written either.
    Unreadable,
    /// The first-start import of the 1.x profiles and presets did not complete; the store stays inactive.
    Migration(&'static str),
    /// The window sent an empty name.
    EmptyName,
    /// The confirmed state has neither a sound mode nor a curve to save.
    EmptyPreset,
    /// Creating a preset found a saved record that needs explicit replacement.
    PresetExists,
    /// A profile in an imported file is not usable with the confirmed model.
    InvalidProfile,
    /// The target is ambiguous or has changed since this window displayed it.
    ProfileConflict,
    /// The preset an editor action names is not stored.
    UnknownPreset,
    /// The confirmed model has no visible equalizer curve, so profiles cannot be imported or exported.
    NoEqualizer,
}

impl LibraryError {
    /// The stable variant of the failure, for the closed pilot's diagnostics.
    pub(super) fn code(&self) -> String {
        match self {
            Self::Store(error) => format!("ProfileStore({error})"),
            Self::Unreadable => "ProfileStore(Unreadable)".to_string(),
            Self::Migration(code) => (*code).to_string(),
            Self::EmptyName => "ProfileStore(EmptyName)".to_string(),
            Self::EmptyPreset => "ProfileStore(EmptyPreset)".to_string(),
            Self::PresetExists => "ProfileStore(PresetExists)".to_string(),
            Self::ProfileConflict => "ProfileStore(ProfileConflict)".to_string(),
            Self::InvalidProfile => "ProfileStore(InvalidProfile)".to_string(),
            Self::UnknownPreset => "ProfileStore(UnknownPreset)".to_string(),
            Self::NoEqualizer => "ProfileStore(NoEqualizer)".to_string(),
        }
    }
}

impl From<ProfileStoreError> for LibraryError {
    fn from(error: ProfileStoreError) -> Self {
        Self::Store(error)
    }
}

/// The profile library as the window starts with it: the store contents and why they may be unavailable.
///
/// It keeps the two together because both cross the same seam (the production startup and the headless tests)
/// into the audio binding, which publishes the error as the card's stable code.
pub(super) struct Store {
    pub(super) library: Library,
    pub(super) config_profiles: Vec<(String, crate::model::legacy::LegacyEqualizerProfile)>,
    pub(super) error: Option<LibraryError>,
}

impl Store {
    /// Reads the store at `store`.
    pub(super) fn open(store: ProfileStore) -> Self {
        let (library, error) = Library::open(store);
        Self {
            library,
            error,
            config_profiles: Vec::new(),
        }
    }

    /// The library after a failed first-start import: empty, read-only, and carrying the stable reason.
    ///
    /// Nothing is read from the store, because the import did not activate it; nothing is written either, so a
    /// save cannot create the store file and permanently skip the retried import.
    pub(super) fn unavailable(store: ProfileStore, code: &'static str) -> Self {
        Self {
            library: Library {
                store,
                versioned: VersionedLibrary::default(),
                unreadable: true,
            },
            error: Some(LibraryError::Migration(code)),
            config_profiles: Vec::new(),
        }
    }
}

/// Local edits that must target the exact saved version the user saw.
#[derive(Clone, Copy)]
pub(super) enum PresetEdit {
    Delete,
    SetFieldEnabled(SettingId, bool),
}

/// The saved profiles and presets of every model, with the store they came from.
pub(super) struct Library {
    store: ProfileStore,
    versioned: VersionedLibrary,
    /// Set when the committed file was unreadable: the window shows nothing from it and refuses writes.
    unreadable: bool,
}

impl Library {
    /// Reads the store at `store`. A missing store is an empty library, not an error.
    pub(super) fn open(store: ProfileStore) -> (Self, Option<LibraryError>) {
        match store.load_versioned_library() {
            Ok(Some(versioned)) => (
                Self {
                    store,
                    versioned,
                    unreadable: false,
                },
                None,
            ),
            Ok(None) => (
                Self {
                    store,
                    versioned: VersionedLibrary::default(),
                    unreadable: false,
                },
                None,
            ),
            Err(error) => (
                Self {
                    store,
                    versioned: VersionedLibrary::default(),
                    unreadable: true,
                },
                Some(LibraryError::Store(error)),
            ),
        }
    }

    fn snapshot(&self) -> &ProfileSnapshot {
        &self.versioned.library.snapshot
    }

    pub(super) fn preset_version(
        &self,
        model: ModelDriver,
        name: &str,
    ) -> Option<QuickPresetRevision> {
        let key = key(model, name);
        let revision = self.versioned.quick_preset_revision(&key)?;
        Some(QuickPresetRevision { key, revision })
    }

    /// Revisions of the visible model, including presets without a local edit yet.
    pub(super) fn preset_versions(
        &self,
        model: ModelDriver,
    ) -> std::collections::HashMap<String, u64> {
        let model = key_model(model);
        self.versioned
            .quick_preset_revisions
            .iter()
            .filter(|entry| entry.key.model == model)
            .map(|entry| (entry.key.name.clone(), entry.revision))
            .collect()
    }

    /// The saved equalizer profiles of `model`, in name order.
    pub(super) fn profiles(&self, model: ModelDriver) -> Vec<&EqualizerProfile> {
        let model = key_model(model);
        let mut profiles = self
            .snapshot()
            .equalizer_profiles
            .iter()
            .filter(|profile| profile.key.model == model)
            .collect::<Vec<_>>();
        profiles.sort_by(|left, right| left.key.name.cmp(&right.key.name));
        profiles
    }

    /// The saved quick presets of `model`, in name order.
    pub(super) fn presets(&self, model: ModelDriver) -> Vec<&QuickPreset> {
        let model = key_model(model);
        let mut presets = self
            .snapshot()
            .quick_presets
            .iter()
            .filter(|preset| preset.key.model == model)
            .collect::<Vec<_>>();
        presets.sort_by(|left, right| left.key.name.cmp(&right.key.name));
        presets
    }

    pub(super) fn profile_write_name<'a>(
        &'a self,
        model: ModelDriver,
        name: &'a str,
    ) -> Option<&'a str> {
        resolve_profile_name(self.snapshot(), model, name)
    }

    /// Saves a profile or replaces the saved values of an existing name and commits the store.
    pub(super) fn save_equalizer_profile(
        &mut self,
        model: ModelDriver,
        name: &str,
        gains: &[i16],
    ) -> Result<(), LibraryError> {
        if name.trim().is_empty() {
            return Err(LibraryError::EmptyName);
        }
        self.upsert_profiles(model, [(name, gains.to_vec())])
    }

    fn upsert_profiles<'a>(
        &mut self,
        model: ModelDriver,
        updates: impl IntoIterator<Item = (&'a str, Vec<i16>)>,
    ) -> Result<(), LibraryError> {
        let written = self.update_snapshot(None, |shown, current| {
            for (requested, volume_adjustments) in updates {
                // A concurrent save can turn a new key into a replacement, or change which
                // legacy spelling the preview refers to. Reject the entire batch in that case.
                let Some(name) = resolve_profile_name(shown, model, requested) else {
                    return false;
                };
                if resolve_profile_name(current, model, requested) != Some(name)
                    || current.equalizer_profile(key_model(model), name)
                        != shown.equalizer_profile(key_model(model), name)
                {
                    return false;
                }
                let key = key(model, name);
                let saved = &mut current.equalizer_profiles;
                match saved.iter_mut().find(|entry| entry.key == key) {
                    Some(entry) => entry.volume_adjustments = volume_adjustments,
                    None => saved.push(EqualizerProfile {
                        key,
                        volume_adjustments,
                    }),
                }
            }
            true
        })?;
        written.then_some(()).ok_or(LibraryError::ProfileConflict)
    }

    /// Edit the latest snapshot under the store lock. Replaying a window snapshot
    /// would restore deleted records and undo other writers' changes. A reload
    /// also needs the exact preset version shown in the editor.
    fn update_snapshot(
        &mut self,
        selected: Option<&QuickPresetRevision>,
        update: impl FnOnce(&ProfileSnapshot, &mut ProfileSnapshot) -> bool,
    ) -> Result<bool, LibraryError> {
        if self.unreadable {
            return Err(LibraryError::Unreadable);
        }
        let mut changed = false;
        self.store.update_library(|latest| {
            if let Some(selected) = selected {
                latest?.quick_preset_at_revision(&selected.key, selected.revision)?;
            }
            let mut library = latest
                .map(|value| value.library.clone())
                .unwrap_or_default();
            changed = update(self.snapshot(), &mut library.snapshot);
            changed.then_some(library)
        })?;
        self.refresh()?;
        Ok(changed)
    }

    fn capture_preset(
        model: ModelDriver,
        name: &str,
        current: Current,
    ) -> Result<QuickPreset, LibraryError> {
        let name = checked_name(name)?;
        let fields = fields_of(current);
        if fields.is_empty() {
            return Err(LibraryError::EmptyPreset);
        }
        Ok(QuickPreset {
            key: key(model, name),
            fields,
        })
    }

    /// Only the record present under the store lock can decide whether Create
    /// must offer Replace. A conflict refreshes the window's saved revision.
    pub(super) fn insert_quick_preset(
        &mut self,
        model: ModelDriver,
        name: &str,
        current: Current,
    ) -> Result<(), LibraryError> {
        let preset = Self::capture_preset(model, name, current)?;
        self.update_snapshot(None, |_, snapshot| {
            if snapshot
                .quick_preset(&preset.key.model, &preset.key.name)
                .is_some()
            {
                return false;
            }
            snapshot.quick_presets.push(preset);
            true
        })?
        .then_some(())
        .ok_or(LibraryError::PresetExists)
    }

    /// The comparison window saves or replaces the full preset in one step.
    pub(super) fn save_quick_preset(
        &mut self,
        model: ModelDriver,
        name: &str,
        current: Current,
    ) -> Result<(), LibraryError> {
        let preset = Self::capture_preset(model, name, current)?;
        self.update_snapshot(None, |_, snapshot| {
            let saved = &mut snapshot.quick_presets;
            match saved.iter_mut().find(|entry| entry.key == preset.key) {
                Some(entry) => *entry = preset,
                None => saved.push(preset),
            }
            true
        })?;
        Ok(())
    }

    /// The session request of a saved equalizer profile, if the profile exists for `model`.
    pub(super) fn profile_values(
        &self,
        model: ModelDriver,
        name: &str,
    ) -> Option<QuickPresetValues> {
        let profile = self.snapshot().equalizer_profile(key_model(model), name)?;
        Some(QuickPresetValues {
            equalizer: Some(saved_curve(&profile.volume_adjustments)),
            ..QuickPresetValues::default()
        })
    }

    /// The session request of a saved quick preset, if the preset exists for `model`, with how many of its enabled
    /// fields this model cannot write.
    ///
    /// Only the supported enabled fields enter the request: an unsupported field stays in the profile store and is
    /// counted, so the window can say what the preset leaves out instead of failing the whole application.
    pub(super) fn stored_quick_preset_values(
        &self,
        model: ModelDriver,
        name: &str,
    ) -> Option<(QuickPresetValues, u32)> {
        let preset = self.snapshot().quick_preset(key_model(model), name)?;
        Some(quick_preset_values(&preset.fields, model))
    }

    /// The stored quick preset of `model` with this exact name, for the editor.
    pub(super) fn preset(&self, model: ModelDriver, name: &str) -> Option<&QuickPreset> {
        self.snapshot().quick_preset(key_model(model), name)
    }

    /// The stored equalizer profiles chosen for export, as their names and measured gain values.
    ///
    /// The values are the model's measured visible bands: a migrated 1.x profile keeps its leading bands, and the
    /// exported file imports back as the same visible profile.
    pub(super) fn export_values(
        &self,
        model: ModelDriver,
        selected: &[String],
    ) -> Vec<(String, Vec<i16>)> {
        let Some(equalizer) = crate::equalizer::core_equalizer(model) else {
            return Vec::new();
        };
        let bands = equalizer.band_hz.len();
        self.profiles(model)
            .into_iter()
            .filter(|profile| selected.contains(&profile.key.name))
            .map(|profile| {
                (
                    profile.key.name.clone(),
                    profile
                        .volume_adjustments
                        .iter()
                        .copied()
                        .take(bands)
                        .collect(),
                )
            })
            .collect()
    }

    /// Imports the profiles of a 1.x profiles file into the store of `model`.
    ///
    /// Every profile is validated with the shared client rule against the model's measured curve before the store is
    /// touched: one unusable profile refuses the whole file and leaves every stored record as it was. A name the
    /// store already has is replaced, so importing the same file twice leaves the same records. Returns how many
    /// profiles the file carried.
    pub(super) fn import_profiles(
        &mut self,
        model: ModelDriver,
        profiles: &[TransferProfile],
    ) -> Result<usize, LibraryError> {
        if self.unreadable {
            return Err(LibraryError::Unreadable);
        }
        let Some(equalizer) = crate::equalizer::core_equalizer(model) else {
            return Err(LibraryError::NoEqualizer);
        };
        let constraints = ProfileConstraints::from(&equalizer);
        let validated =
            validated_import(profiles, &constraints).ok_or(LibraryError::InvalidProfile)?;
        self.upsert_profiles(model, validated)?;
        Ok(profiles.len())
    }

    /// Replaces the saved values of an existing preset with the confirmed settings, keeping its enabled fields.
    ///
    /// The editor's "Load current settings" and the creation dialog's "Replace" both use this. Existing fields
    /// take the confirmed value when available and keep their enabled flags. Unavailable fields keep their saved
    /// values, and newly captured fields are added disabled.
    pub(super) fn reload_preset(
        &mut self,
        model: ModelDriver,
        name: &str,
        current: Current,
    ) -> Result<(), LibraryError> {
        let selected = self
            .preset_version(model, name)
            .ok_or(LibraryError::UnknownPreset)?;
        let updates = fields_of(current);
        if updates.is_empty() {
            return Err(LibraryError::EmptyPreset);
        }
        self.update_snapshot(Some(&selected), |_, snapshot| {
            let Some(preset) = snapshot
                .quick_presets
                .iter_mut()
                .find(|preset| preset.key == selected.key)
            else {
                return false;
            };
            for update in updates {
                let mut found = false;
                for field in &mut preset.fields {
                    if field.setting_id == update.setting_id {
                        // Every occurrence of a legacy duplicate takes the new value; the flags stay as stored.
                        field.value = update.value.clone();
                        found = true;
                    }
                }
                if !found {
                    preset.fields.push(QuickPresetField {
                        is_enabled: false,
                        ..update
                    });
                }
            }
            true
        })?
        .then_some(())
        .ok_or(LibraryError::UnknownPreset)
    }

    /// Recheck both the live session and the shown record under the store lock.
    /// Always edit the latest library so another preset or deletion marker survives.
    pub(super) fn edit_preset(
        &mut self,
        selected: &QuickPresetRevision,
        action: PresetEdit,
        still_connected: impl FnOnce() -> bool,
    ) -> Result<(), LibraryError> {
        if self.unreadable {
            return Err(LibraryError::Unreadable);
        }
        let mut changed = false;
        self.store.update_library(|latest| {
            let latest = latest?;
            latest.quick_preset_at_revision(&selected.key, selected.revision)?;
            if !still_connected() {
                return None;
            }
            let mut library = latest.library.clone();
            let presets = &mut library.snapshot.quick_presets;
            match action {
                PresetEdit::Delete => presets.retain(|preset| preset.key != selected.key),
                PresetEdit::SetFieldEnabled(id, enabled) => {
                    let id: &'static str = id.into();
                    let preset = presets.iter_mut().find(|p| p.key == selected.key)?;
                    if !set_quick_preset_field_enabled(&mut preset.fields, id, enabled) {
                        return None;
                    }
                }
            }
            changed = true;
            Some(library)
        })?;
        self.refresh()?;
        changed.then_some(()).ok_or(LibraryError::UnknownPreset)
    }

    /// The comparison stand only needs to know if the effective fields match.
    pub(super) fn preset_matches(&self, model: ModelDriver, name: &str, current: Current) -> bool {
        self.preset_status(model, name, current, false) == PresetStatus::MatchesCurrent
    }

    /// Project only the fields that the session would write. The binding already
    /// checked which record owns the last successful application on this connection.
    pub(super) fn preset_status(
        &self,
        model: ModelDriver,
        name: &str,
        current: Current,
        owns_mark: bool,
    ) -> PresetStatus {
        let Some(preset) = self
            .stored_quick_preset_values(model, name)
            .and_then(|(values, _)| shared_preset(values))
        else {
            return PresetStatus::NotApplied;
        };
        preset_summary(&preset, &shared_settings(current), owns_mark).status
    }

    /// Deletes one saved equalizer profile and commits the store. Returns whether it existed.
    pub(super) fn delete_equalizer_profile(
        &mut self,
        model: ModelDriver,
        name: &str,
    ) -> Result<bool, LibraryError> {
        if self
            .snapshot()
            .equalizer_profile(key_model(model), name)
            .is_none()
        {
            return Ok(false);
        }
        let removed = self.update_snapshot(None, |shown, current| {
            let model = key_model(model);
            if current.equalizer_profile(model, name) != shown.equalizer_profile(model, name) {
                return false;
            }
            current
                .equalizer_profiles
                .retain(|entry| entry.key.model != model || entry.key.name != name);
            true
        })?;
        removed.then_some(true).ok_or(LibraryError::ProfileConflict)
    }

    pub(super) fn refresh(&mut self) -> Result<(), LibraryError> {
        if self.unreadable {
            return Err(LibraryError::Unreadable);
        }
        self.versioned = self.store.load_versioned_library()?.unwrap_or_default();
        Ok(())
    }
}

fn resolve_profile_name<'a>(
    snapshot: &'a ProfileSnapshot,
    model: ModelDriver,
    name: &'a str,
) -> Option<&'a str> {
    profile_write_name(
        name,
        snapshot
            .equalizer_profiles
            .iter()
            .filter(|profile| profile.key.model == key_model(model))
            .map(|profile| profile.key.name.as_str()),
    )
}

/// A save needs a name the profile and preset lists can tell apart.
pub(super) fn checked_name(name: &str) -> Result<&str, LibraryError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(LibraryError::EmptyName);
    }
    Ok(name)
}

/// Quick-preset fields use the shared scale for a positioned mode. A mode without a position has only its name.
fn mode_fields(
    positioned: Option<SoundModeSetting>,
    ambient: Option<SoundMode>,
) -> Option<Vec<(SettingId, Value)>> {
    if let Some(setting) = positioned.filter(|setting| setting.mode != SoundMode::AirplaneMode) {
        return Some(sound_mode_scale_settings(i32::from(setting.position)));
    }
    let Some(mode) = ambient else {
        return Some(Vec::new());
    };
    Some(vec![(
        SettingId::AmbientSoundMode,
        Value::String(Cow::Borrowed(stored_mode_name(mode)?)),
    )])
}

/// The 1.x quick-preset fields of the current sound mode and curve.
fn fields_of(current: Current) -> Vec<QuickPresetField> {
    let mut fields = mode_fields(current.sound_mode, current.ambient_sound_mode)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(setting_id, value)| {
            let setting_id: &'static str = setting_id.into();
            Some(QuickPresetField {
                setting_id: setting_id.to_owned(),
                value: stored_value(value)?,
                is_enabled: true,
            })
        })
        .collect::<Vec<_>>();
    if let Some(equalizer) = current.equalizer {
        fields.push(QuickPresetField {
            setting_id: "volumeAdjustments".to_owned(),
            value: PresetValue::I16Vec(equalizer.volume_adjustments.to_vec()),
            is_enabled: true,
        });
    }
    fields
}

/// A sound-mode value in the stored 1.x representation.
fn stored_value(value: Value) -> Option<PresetValue> {
    Some(match value {
        Value::String(value) => PresetValue::String(value.into_owned()),
        Value::OptionalString(value) => PresetValue::OptionalString(value.map(Cow::into_owned)),
        Value::I32(value) => PresetValue::I32(value),
        Value::I16Vec(value) => PresetValue::I16Vec(value),
        _ => return None,
    })
}

/// The session request as the shared preset rule sees it: only the mode and the curve the modular session
/// applies, in the legacy client's types.
fn shared_preset(values: QuickPresetValues) -> Option<SharedPreset> {
    // An unrepresentable requested mode cannot match even if the preset's curve does.
    let mut fields = mode_fields(values.sound_mode, values.ambient_sound_mode)?
        .into_iter()
        .map(|(setting_id, value)| SharedField {
            setting_id,
            value,
            is_enabled: true,
        })
        .collect::<Vec<_>>();
    if let Some(curve) = values.equalizer {
        fields.push(SharedField {
            setting_id: SettingId::VolumeAdjustments,
            value: Value::I16Vec(curve.volume_adjustments.to_vec()),
            is_enabled: true,
        });
    }
    (!fields.is_empty()).then(|| SharedPreset {
        name: String::new(),
        fields,
    })
}

/// The confirmed mode and curve in the legacy setting map the shared preset rule reads.
fn shared_settings(current: Current) -> SettingMap {
    let mut settings = SettingMap::new();
    let sound_mode = current
        .sound_mode
        .and_then(|setting| scale_mode(i32::from(setting.position)))
        .or_else(|| {
            current
                .ambient_sound_mode
                .and_then(stored_mode_name)
                .map(|mode| (mode, None))
        });
    if let Some((mode, strength)) = sound_mode {
        settings.insert(
            SettingId::AmbientSoundMode,
            Setting::Select {
                setting: shared_ambient_select(),
                value: Cow::Borrowed(mode),
            },
        );
        if let Some(strength) = strength {
            let id = if mode == ambient_mode::NOISE_CANCELING {
                SettingId::ManualNoiseCanceling
            } else {
                SettingId::ManualTransparency
            };
            settings.insert(
                id,
                Setting::I32Range {
                    setting: Range {
                        range: 1..=5,
                        step: 1,
                    },
                    value: strength,
                },
            );
        }
    }
    if let Some(curve) = current.equalizer {
        settings.insert(
            SettingId::VolumeAdjustments,
            Setting::Equalizer {
                setting: Equalizer {
                    band_hz: Cow::Borrowed(&[]),
                    fraction_digits: 1,
                    min: EQUALIZER_MIN_GAIN,
                    max: EQUALIZER_MAX_GAIN,
                },
                read_only: false,
                value: curve.volume_adjustments.to_vec(),
            },
        );
    }
    settings
}

/// The ambient mode options the shared rule compares against.
fn shared_ambient_select() -> openscq30_lib::settings::Select {
    openscq30_lib::settings::Select {
        options: ambient_mode::ALL
            .iter()
            .map(|mode| Cow::Borrowed(*mode))
            .collect(),
        localized_options: sound_mode::ambient_mode::ALL
            .iter()
            .map(|mode| (*mode).to_string())
            .collect(),
    }
}

/// The stable model key of a profile: the public code, as the store's examples use it.
pub(super) fn key_model(model: ModelDriver) -> &'static str {
    model.code()
}

/// The 1.x profile or preset key of a name for a model.
fn key(model: ModelDriver, name: &str) -> ProfileKey {
    ProfileKey {
        model: key_model(model).to_owned(),
        name: name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use openscl4_models::EQUALIZER_BANDS;
    use openscq30_lib::client::saved_presets::stored_mode;

    use super::*;

    fn store(directory: &tempfile::TempDir) -> ProfileStore {
        ProfileStore::new(directory.path().join("profiles.json"))
    }

    fn library(directory: &tempfile::TempDir) -> Library {
        let (library, error) = Library::open(store(directory));
        assert!(error.is_none(), "an empty store opens without an error");
        library
    }

    fn gains(first: i16) -> [i16; EQUALIZER_BANDS] {
        let mut gains = [0; EQUALIZER_BANDS];
        gains[0] = first;
        gains[EQUALIZER_BANDS - 1] = -30;
        gains
    }

    fn field(setting_id: SettingId, value: PresetValue) -> QuickPresetField {
        let setting_id: &'static str = setting_id.into();
        QuickPresetField {
            setting_id: setting_id.to_owned(),
            value,
            is_enabled: true,
        }
    }

    #[test]
    fn a_saved_equalizer_profile_reopens_for_its_own_model_only() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        library
            .save_equalizer_profile(ModelDriver::A3954, "В дороге", &gains(60))
            .expect("save the Liberty 4 Pro profile");
        library
            .save_equalizer_profile(ModelDriver::A3909, "В дороге", &gains(0))
            .expect("save the Liberty 2 Pro profile");

        let reopened = Library::open(store(&directory)).0;
        let profiles = reopened.profiles(ModelDriver::A3954);
        assert_eq!(profiles.len(), 1);
        assert_eq!(profiles[0].key, key(ModelDriver::A3954, "В дороге"));
        assert_eq!(profiles[0].volume_adjustments, gains(60).to_vec());

        let values = reopened
            .profile_values(ModelDriver::A3954, "В дороге")
            .expect("the saved profile is appliable");
        assert_eq!(values.equalizer, Some(saved_curve(&gains(60))));
        assert!(
            values.sound_mode.is_none(),
            "an equalizer profile changes only the curve"
        );
        assert_eq!(
            reopened
                .profile_values(ModelDriver::A3909, "В дороге")
                .expect("the other model's profile")
                .equalizer
                .expect("the other model's curve")
                .volume_adjustments,
            gains(0)
        );
        assert!(
            reopened
                .profile_values(ModelDriver::A3909, "missing")
                .is_none(),
            "an unknown profile is not appliable"
        );
    }

    #[test]
    fn saving_the_same_name_replaces_its_values_and_keeps_the_other_keys() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        library
            .save_equalizer_profile(ModelDriver::A3954, "В дороге", &gains(60))
            .expect("save a profile");
        library
            .save_equalizer_profile(ModelDriver::A3954, "Дома", &gains(-60))
            .expect("save another profile");
        library
            .save_equalizer_profile(ModelDriver::A3954, "В дороге", &gains(30))
            .expect("replace the first profile");

        let profiles = library.profiles(ModelDriver::A3954);
        assert_eq!(
            profiles
                .iter()
                .map(|profile| profile.key.name.as_str())
                .collect::<Vec<_>>(),
            ["В дороге", "Дома"],
            "one entry per name, in name order"
        );
        assert_eq!(
            profiles[0].volume_adjustments,
            gains(30).to_vec(),
            "the saved values are the newest ones"
        );
    }

    #[test]
    fn a_saved_preset_rebuilds_the_positioned_mode_and_curve() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        let current = Current {
            sound_mode: Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 9,
            }),
            equalizer: Some(saved_curve(&gains(60))),
            ..Current::default()
        };
        library
            .save_quick_preset(ModelDriver::A3954, "Работа", current)
            .expect("save a preset");

        let reopened = Library::open(store(&directory)).0;
        let presets = reopened.presets(ModelDriver::A3954);
        assert_eq!(presets.len(), 1);
        let values = reopened
            .stored_quick_preset_values(ModelDriver::A3954, "Работа")
            .expect("the saved preset is appliable")
            .0;
        assert_eq!(
            values.sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 9,
            }),
            "the strength is carried as the measured position"
        );
        assert_eq!(values.equalizer, Some(saved_curve(&gains(60))));
        assert!(reopened.preset_matches(ModelDriver::A3954, "Работа", current));
        assert!(
            !reopened.preset_matches(
                ModelDriver::A3954,
                "Работа",
                Current {
                    sound_mode: Some(SoundModeSetting::NORMAL),
                    ..current
                }
            ),
            "a different confirmed mode does not match the preset"
        );
    }

    #[test]
    fn a_confirmed_ambient_mode_can_be_saved_without_a_curve_or_strength() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        let model = ModelDriver::A3062;
        let name = "Режим";
        let current = Current {
            ambient_sound_mode: Some(SoundMode::Transparency),
            ..Current::default()
        };
        library
            .save_quick_preset(model, name, current)
            .expect("save the confirmed ambient mode");

        let reopened = Library::open(store(&directory)).0;
        assert_eq!(
            [field(
                SettingId::AmbientSoundMode,
                PresetValue::String("Transparency".into())
            )],
            reopened
                .preset(model, name)
                .expect("the preset exists")
                .fields
                .as_slice()
        );
        assert_eq!(
            Some((
                QuickPresetValues {
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    ..QuickPresetValues::default()
                },
                0
            )),
            reopened.stored_quick_preset_values(model, name)
        );
        assert!(reopened.preset_matches(model, name, current));
        assert!(!reopened.preset_matches(model, name, Current::default()));
        assert!(
            fields_of(Current {
                ambient_sound_mode: Some(SoundMode::AirplaneMode),
                ..Current::default()
            })
            .is_empty()
        );
    }

    #[test]
    fn a_preset_of_an_ack_only_model_keeps_only_the_curve() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        let current = Current {
            equalizer: Some(saved_curve(&gains(0))),
            ..Current::default()
        };
        library
            .save_quick_preset(ModelDriver::A3909, "Тихий", current)
            .expect("save the curve-only preset");

        let values = library
            .stored_quick_preset_values(ModelDriver::A3909, "Тихий")
            .expect("the saved preset is appliable")
            .0;
        assert_eq!(values.sound_mode, None);
        assert_eq!(values.ambient_sound_mode, None);
        assert_eq!(values.equalizer, current.equalizer);
        assert!(library.preset_matches(ModelDriver::A3909, "Тихий", current));
    }

    #[test]
    fn the_1_x_fields_use_the_shared_scale() {
        let fields = fields_of(Current {
            sound_mode: Some(SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 2,
            }),
            equalizer: Some(saved_curve(&gains(60))),
            ..Current::default()
        });
        assert_eq!(fields[0].setting_id, "ambientSoundMode");
        assert_eq!(
            fields[0].value,
            PresetValue::String(ambient_mode::TRANSPARENCY.into())
        );
        assert_eq!(fields[1].setting_id, "manualTransparency");
        assert_eq!(fields[1].value, PresetValue::I32(4), "6 - 2 = 4");
        assert_eq!(fields[2].setting_id, "volumeAdjustments");
        assert_eq!(fields[2].value, PresetValue::I16Vec(gains(60).to_vec()));
        assert!(fields.iter().all(|field| field.is_enabled));

        let values = quick_preset_values(&fields, ModelDriver::A3954).0;
        assert_eq!(
            values.sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 2,
            })
        );
        assert_eq!(values.equalizer, Some(saved_curve(&gains(60))));
    }

    #[test]
    fn every_scale_position_round_trips_through_the_stored_fields() {
        for position in 1..=11 {
            let (mode, _) = scale_mode(position).expect("every position is on the shared scale");
            let current = Current {
                sound_mode: Some(SoundModeSetting {
                    mode: stored_mode(mode).expect("the scale only names selectable modes"),
                    position: u8::try_from(position).expect("the scale fits a byte"),
                }),
                ..Current::default()
            };
            let values = quick_preset_values(&fields_of(current), ModelDriver::A3954).0;
            let expected = current.sound_mode;
            assert_eq!(values.sound_mode, expected, "position {position}");
        }
    }

    #[test]
    fn a_migrated_1_x_preset_uses_the_shared_mode_names() {
        // the 1.x quick presets store the legacy enum names, not the lower-case ids the pilot writes
        let values = quick_preset_values(
            &[
                field(
                    SettingId::AmbientSoundMode,
                    PresetValue::String(ambient_mode::NOISE_CANCELING.into()),
                ),
                field(SettingId::ManualNoiseCanceling, PresetValue::I32(3)),
            ],
            ModelDriver::A3954,
        )
        .0;
        assert_eq!(
            values.sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 9,
            })
        );
    }

    #[test]
    fn a_preset_with_both_manual_strengths_uses_the_one_for_its_mode() {
        // the strength of the other mode is carried too; the last enabled field must not decide
        let fields = [
            field(
                SettingId::AmbientSoundMode,
                PresetValue::String(ambient_mode::NOISE_CANCELING.into()),
            ),
            field(SettingId::ManualNoiseCanceling, PresetValue::I32(2)),
            field(SettingId::ManualTransparency, PresetValue::I32(5)),
        ];
        assert_eq!(
            quick_preset_values(&fields, ModelDriver::A3954)
                .0
                .sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 8,
            })
        );
        let fields = [
            field(
                SettingId::AmbientSoundMode,
                PresetValue::String(ambient_mode::TRANSPARENCY.into()),
            ),
            field(SettingId::ManualTransparency, PresetValue::I32(5)),
            field(SettingId::ManualNoiseCanceling, PresetValue::I32(2)),
        ];
        assert_eq!(
            quick_preset_values(&fields, ModelDriver::A3954)
                .0
                .sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 1,
            })
        );
    }

    #[test]
    fn an_out_of_range_stored_strength_is_clamped_for_the_write() {
        // the shared scale reads a measured device value as measured; a stored preset strength is user input
        // and is clamped in the client layer to the writable range
        let fields = [
            field(
                SettingId::AmbientSoundMode,
                PresetValue::String(ambient_mode::NOISE_CANCELING.into()),
            ),
            field(SettingId::ManualNoiseCanceling, PresetValue::I32(9)),
        ];
        assert_eq!(
            quick_preset_values(&fields, ModelDriver::A3954)
                .0
                .sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 11,
            })
        );
        let fields = [
            field(
                SettingId::AmbientSoundMode,
                PresetValue::String(ambient_mode::TRANSPARENCY.into()),
            ),
            field(SettingId::ManualTransparency, PresetValue::I32(0)),
        ];
        assert_eq!(
            quick_preset_values(&fields, ModelDriver::A3954)
                .0
                .sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 5,
            })
        );
    }

    #[test]
    fn an_unknown_field_is_ignored_and_an_airplane_mode_is_not_saved() {
        assert_eq!(
            quick_preset_values(
                &[QuickPresetField {
                    setting_id: "somethingElse".to_owned(),
                    value: PresetValue::Bool(true),
                    is_enabled: true,
                }],
                ModelDriver::A3954
            )
            .0,
            QuickPresetValues::default(),
            "an unknown setting is not turned into a device write"
        );
        assert_eq!(
            fields_of(Current {
                sound_mode: Some(SoundModeSetting {
                    mode: SoundMode::AirplaneMode,
                    position: 0,
                }),
                ..Current::default()
            })
            .iter()
            .filter(|field| field.setting_id == "ambientSoundMode")
            .count(),
            0,
            "the card does not offer the airplane mode, so a preset does not save it"
        );
    }

    #[test]
    fn the_preset_match_follows_the_shared_client_rule() {
        let current = Current {
            sound_mode: Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 9,
            }),
            equalizer: Some(saved_curve(&gains(60))),
            ..Current::default()
        };
        let fields = fields_of(current);
        let applied = shared_preset(quick_preset_values(&fields, ModelDriver::A3954).0)
            .expect("the preset has fields");

        // the rule the release clients use says the same thing about the same state
        assert_eq!(
            preset_summary(&applied, &shared_settings(current), false).status,
            PresetStatus::MatchesCurrent
        );
        assert_eq!(
            preset_summary(
                &applied,
                &shared_settings(Current {
                    sound_mode: Some(SoundModeSetting::NORMAL),
                    ..current
                }),
                false
            )
            .status,
            PresetStatus::NotApplied
        );
        assert_eq!(
            preset_summary(
                &applied,
                &shared_settings(Current {
                    equalizer: Some(saved_curve(&gains(0))),
                    ..current
                }),
                false
            )
            .status,
            PresetStatus::NotApplied
        );
    }

    #[test]
    fn a_failed_import_keeps_the_library_read_only_and_creates_no_store() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join("profiles.json");
        let (mut library, error) = {
            let store = Store::unavailable(store(&directory), "ProfileMigration(Sqlite)");
            let Store { library, error, .. } = store;
            (library, error)
        };
        assert_eq!(
            error.expect("the failed import is reported").code(),
            "ProfileMigration(Sqlite)"
        );
        assert!(library.profiles(ModelDriver::A3954).is_empty());
        assert!(matches!(
            library.save_equalizer_profile(ModelDriver::A3954, "В дороге", &gains(60)),
            Err(LibraryError::Unreadable)
        ));
        assert!(
            !path.exists(),
            "the failed import must not let a save create the store and skip the retry"
        );
    }

    #[test]
    fn an_unreadable_store_is_kept_read_only() {
        let directory = tempfile::tempdir().expect("temporary directory");
        std::fs::write(directory.path().join("profiles.json"), b"{").expect("write a broken store");
        let (mut library, error) = Library::open(store(&directory));
        assert!(
            error.is_some(),
            "a broken store is reported instead of silently replaced"
        );
        assert!(library.profiles(ModelDriver::A3954).is_empty());
        assert!(
            matches!(
                library.save_equalizer_profile(ModelDriver::A3954, "В дороге", &gains(60)),
                Err(LibraryError::Unreadable)
            ),
            "the window must not overwrite data it could not read"
        );
        assert_eq!(
            std::fs::read(directory.path().join("profiles.json"))
                .expect("the store is still there"),
            b"{"
        );
    }

    #[test]
    fn a_profile_with_the_wrong_number_of_bands_is_padded_or_cut() {
        assert_eq!(saved_curve(&[60, -30]).volume_adjustments, {
            let mut expected = [0; EQUALIZER_BANDS];
            expected[0] = 60;
            expected[1] = -30;
            expected
        });
        let gains = [60; EQUALIZER_BANDS + 4];
        let setting = saved_curve(&gains);
        assert_eq!(setting.volume_adjustments.len(), EQUALIZER_BANDS);
        assert_eq!(setting.preset_id, CUSTOM_PRESET_ID);
    }

    #[test]
    fn a_saved_gain_is_written_as_saved_for_the_session_to_check() {
        // the wire range belongs to the session: an out-of-range stored gain is not silently changed here
        let setting = saved_curve(&[i16::MIN, i16::MAX]);
        assert_eq!(setting.volume_adjustments[0], i16::MIN);
        assert_eq!(setting.volume_adjustments[1], i16::MAX);
    }

    #[test]
    fn a_name_with_only_spaces_is_not_saved() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        assert!(matches!(
            library.save_equalizer_profile(ModelDriver::A3954, "  ", &gains(60)),
            Err(LibraryError::EmptyName)
        ));
        assert!(matches!(
            library.save_quick_preset(
                ModelDriver::A3954,
                "",
                Current {
                    sound_mode: Some(SoundModeSetting::NORMAL),
                    ..Current::default()
                }
            ),
            Err(LibraryError::EmptyName)
        ));
    }

    #[test]
    fn an_empty_current_state_has_nothing_to_save() {
        assert_eq!(
            fields_of(Current::default()),
            Vec::new(),
            "nothing confirmed means nothing to save"
        );
        assert!(matches!(
            library(&tempfile::tempdir().expect("temporary directory")).save_quick_preset(
                ModelDriver::A3954,
                "Пусто",
                Current::default()
            ),
            Err(LibraryError::EmptyPreset)
        ));
    }

    /// A profiles file's profile, in the client's own export format.
    fn imported(name: &str, values: &[f64]) -> TransferProfile {
        TransferProfile {
            name: name.to_owned(),
            volume_adjustments: values.to_vec(),
        }
    }

    /// The A3954's measured bands: the exported file carries exactly these eight.
    const VISIBLE_GAINS: [f64; 8] = [-12.0, 0.0, 13.4, 0.0, 0.0, 0.0, 0.0, 0.0];

    #[test]
    fn a_concurrent_writer_cannot_change_the_previewed_profile_target() {
        let model = ModelDriver::A3954;
        for external_name in ["Дом", " Дом "] {
            let directory = tempfile::tempdir().unwrap();
            let mut import_window = library(&directory);
            let mut save_window = library(&directory);
            let external = ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: key(model, external_name),
                    volume_adjustments: vec![20; 8],
                }],
                quick_presets: Vec::new(),
            };
            store(&directory).replace(&external).unwrap();

            let profiles = [
                imported("Дорога", &VISIBLE_GAINS),
                imported("Дом", &VISIBLE_GAINS),
            ];
            import_window
                .import_profiles(model, &profiles)
                .expect_err("a previewed new key now targets another writer's profile");
            assert_eq!(store(&directory).load().unwrap(), Some(external.clone()));
            save_window
                .save_equalizer_profile(model, "Дом", &gains(60))
                .expect_err("an unseen replacement needs confirmation");
            assert_eq!(store(&directory).load().unwrap(), Some(external));
        }
    }

    #[test]
    fn padded_profile_import_reports_the_replacement_it_commits() {
        use super::super::app_transfer::{export_text, import_preview};

        let directory = tempfile::tempdir().unwrap();
        let mut active = library(&directory);
        let model = ModelDriver::A3954;
        let equalizer = crate::equalizer::core_equalizer(model).unwrap();
        active
            .save_equalizer_profile(model, "Дом", &[0; 8])
            .unwrap();

        let text = export_text(&[imported(" Дом ", &VISIBLE_GAINS)]);
        let preview = import_preview(&text, Some(&equalizer), &["Дом".into()]).unwrap();
        assert!(!preview.blocked);
        assert_eq!(preview.items[0].status, 1, "warn before overwriting Дом");
        assert_eq!(preview.items[0].name.as_str(), "Дом");
        assert_eq!(active.import_profiles(model, &preview.profiles).unwrap(), 1);
        let (reopened, error) = Library::open(store(&directory));
        assert!(error.is_none());
        let saved = reopened.profiles(model);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].key.name, "Дом");
        assert_eq!(saved[0].volume_adjustments, [-120, 0, 134, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_unique_legacy_key_is_reused_by_preview_save_and_import() {
        use super::super::app_transfer::{export_text, import_preview};

        let directory = tempfile::tempdir().unwrap();
        let model = ModelDriver::A3954;
        store(&directory)
            .replace(&ProfileSnapshot {
                equalizer_profiles: vec![EqualizerProfile {
                    key: key(model, " Дом "),
                    volume_adjustments: vec![0; 8],
                }],
                quick_presets: Vec::new(),
            })
            .unwrap();
        let mut active = library(&directory);
        for alias in ["Дом", "  Дом  "] {
            let text = export_text(&[imported(alias, &VISIBLE_GAINS)]);
            let preview = import_preview(&text, None, &[" Дом ".into()]).unwrap();
            assert_eq!(preview.items[0].status, 1, "{alias:?}");
            assert_eq!(preview.items[0].name.as_str(), " Дом ");
            active.import_profiles(model, &preview.profiles).unwrap();
            assert_eq!(active.profiles(model)[0].volume_adjustments[0], -120);
            active
                .save_equalizer_profile(model, alias, &[0; 8])
                .unwrap();
            let reopened = store(&directory).load().unwrap().unwrap();
            assert_eq!(reopened.equalizer_profiles.len(), 1);
            assert_eq!(reopened.equalizer_profiles[0].key.name, " Дом ");
            assert_eq!(reopened.equalizer_profiles[0].volume_adjustments[0], 0);
        }
    }

    #[test]
    fn legacy_profile_keys_survive_export_and_ambiguous_documents_are_rejected() {
        use super::super::app_transfer::{export_text, exported_profiles, import_preview};

        let directory = tempfile::tempdir().unwrap();
        let model = ModelDriver::A3954;
        let equalizer = crate::equalizer::core_equalizer(model).unwrap();
        let names = ["Дом".to_owned(), " Дом ".to_owned()];
        let snapshot = ProfileSnapshot {
            equalizer_profiles: names
                .iter()
                .enumerate()
                .map(|(i, name)| EqualizerProfile {
                    key: key(model, name),
                    volume_adjustments: vec![i as i16 * 10; 8],
                })
                .collect(),
            quick_presets: Vec::new(),
        };
        store(&directory).replace(&snapshot).unwrap();
        let mut active = library(&directory);
        for name in &names {
            let selected = active.export_values(model, std::slice::from_ref(name));
            let text = export_text(&exported_profiles(selected, &equalizer));
            let preview = import_preview(&text, Some(&equalizer), &names).unwrap();
            assert_eq!(preview.items[0].name.as_str(), name);
            assert_eq!(preview.items[0].status, 1);
            active.import_profiles(model, &preview.profiles).unwrap();
        }
        let both = exported_profiles(active.export_values(model, &names), &equalizer);
        assert_eq!(both.len(), 2);
        assert!(import_preview(&export_text(&both), Some(&equalizer), &names).is_none());
        active
            .import_profiles(model, &both)
            .expect_err("ambiguous profile names cannot be committed");
        let alias = [imported("  Дом  ", &VISIBLE_GAINS)];
        assert!(import_preview(&export_text(&alias), Some(&equalizer), &names).is_none());
        active.import_profiles(model, &alias).unwrap_err();
        active
            .save_equalizer_profile(model, "  Дом  ", &[0; 8])
            .unwrap_err();
        assert_eq!(store(&directory).load().unwrap(), Some(snapshot));
        assert!(active.delete_equalizer_profile(model, " Дом ").unwrap());
        assert!(active.profile_values(model, "Дом").is_some());
    }

    #[test]
    fn saving_a_profile_preserves_external_preset_edits() {
        assert_external_presets_survive(|library, model| {
            library
                .save_equalizer_profile(model, "Дома", &gains(60))
                .unwrap();
            assert_eq!(library.profiles(model)[0].volume_adjustments, gains(60));
        });
    }

    #[test]
    fn deleting_a_profile_preserves_external_preset_edits() {
        assert_external_presets_survive(|library, model| {
            assert!(library.delete_equalizer_profile(model, "Дома").unwrap());
            assert!(library.profiles(model).is_empty());
        });
    }

    #[test]
    fn importing_profiles_preserves_external_preset_edits() {
        assert_external_presets_survive(|library, model| {
            let profiles = [
                imported("Дома", &VISIBLE_GAINS),
                imported("В дороге", &VISIBLE_GAINS),
            ];
            assert_eq!(library.import_profiles(model, &profiles).unwrap(), 2);
            assert_eq!(library.profiles(model).len(), 2);
        });
    }

    #[test]
    fn saving_a_preset_preserves_external_preset_edits() {
        assert_external_presets_survive(|library, model| {
            library
                .save_quick_preset(model, "Новый", curve(60))
                .unwrap();
            assert!(library.preset(model, "Новый").is_some());
        });
    }

    #[test]
    fn reloading_a_preset_preserves_external_preset_edits() {
        assert_external_presets_survive(|library, model| {
            library.reload_preset(model, "Мой", curve(60)).unwrap();
            assert_eq!(
                library
                    .stored_quick_preset_values(model, "Мой")
                    .unwrap()
                    .0
                    .equalizer,
                curve(60).equalizer
            );
        });
    }

    #[test]
    fn external_preset_edits_prevent_reloading_a_deleted_preset() {
        assert_stale_reload_refused("Удалён");
    }

    #[test]
    fn external_preset_edits_prevent_reloading_an_older_version() {
        assert_stale_reload_refused("Изменён");
    }

    fn assert_stale_reload_refused(name: &str) {
        let (directory, mut window) = externally_edited_library();
        let store = store(&directory);
        let before = store.load_versioned_library().unwrap();
        assert!(matches!(
            window.reload_preset(ModelDriver::A3954, name, curve(60)),
            Err(LibraryError::UnknownPreset)
        ));
        assert_eq!(store.load_versioned_library().unwrap(), before);
    }

    fn curve(first: i16) -> Current {
        Current {
            equalizer: Some(saved_curve(&gains(first))),
            ..Current::default()
        }
    }

    fn externally_edited_library() -> (tempfile::TempDir, Library) {
        let directory = tempfile::tempdir().unwrap();
        let mut window = library(&directory);
        let model = ModelDriver::A3954;
        window
            .save_equalizer_profile(model, "Дома", &gains(0))
            .unwrap();
        for name in ["Удалён", "Изменён", "Мой"] {
            window.save_quick_preset(model, name, curve(10)).unwrap();
        }

        // A second writer deletes one preset and changes another while the window is open.
        let store = store(&directory);
        let mut latest = store.load_library().unwrap().unwrap();
        let deleted = key(model, "Удалён");
        latest.snapshot.quick_presets.retain(|p| p.key != deleted);
        latest.deleted_quick_presets.push(deleted);
        let changed = latest
            .snapshot
            .quick_presets
            .iter_mut()
            .find(|p| p.key.name == "Изменён")
            .unwrap();
        changed.fields[0].value = PresetValue::I16Vec(gains(30).to_vec());
        latest.deleted_equalizer_profiles.push(key(model, "Другой"));
        store.replace_library(&latest).unwrap();
        (directory, window)
    }

    fn assert_external_presets_survive(write: impl FnOnce(&mut Library, ModelDriver)) {
        let (directory, mut window) = externally_edited_library();
        let model = ModelDriver::A3954;
        let store = store(&directory);
        let read = || store.load_versioned_library().unwrap().unwrap();
        let before = read();

        write(&mut window, model);
        let after = read();
        for name in ["Удалён", "Изменён"] {
            let key = key(model, name);
            let expected = before.library.snapshot.quick_preset(&key.model, name);
            assert_eq!(
                after.library.snapshot.quick_preset(&key.model, name),
                expected
            );
            assert_eq!(window.preset(model, name), expected);
            assert_eq!(
                after.quick_preset_revision(&key),
                before.quick_preset_revision(&key)
            );
        }
        assert_eq!(
            after.library.deleted_quick_presets,
            before.library.deleted_quick_presets
        );
        assert_eq!(
            after.library.deleted_equalizer_profiles,
            before.library.deleted_equalizer_profiles
        );
    }

    #[test]
    fn an_imported_profiles_file_round_trips_through_the_store() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        let count = library
            .import_profiles(ModelDriver::A3954, &[imported("В дороге", &VISIBLE_GAINS)])
            .expect("a usable file imports");
        assert_eq!(1, count);
        assert_eq!(
            library
                .profiles(ModelDriver::A3954)
                .first()
                .expect("the imported profile is stored")
                .volume_adjustments,
            vec![-120, 0, 134, 0, 0, 0, 0, 0],
            "the file's decibels are stored as tenths of a decibel"
        );

        // The exported values are the measured visible bands, and re-importing the same file leaves the same record.
        let exported = library.export_values(ModelDriver::A3954, &["В дороге".to_owned()]);
        assert_eq!(
            vec![("В дороге".to_owned(), vec![-120_i16, 0, 134, 0, 0, 0, 0, 0])],
            exported
        );
        library
            .import_profiles(ModelDriver::A3954, &[imported("В дороге", &VISIBLE_GAINS)])
            .expect("the same file imports again");
        assert_eq!(
            1,
            library.profiles(ModelDriver::A3954).len(),
            "one record per name"
        );

        // The store on disk keeps the record across a reopen.
        let reopened = Library::open(store(&directory)).0;
        assert_eq!(
            reopened
                .profiles(ModelDriver::A3954)
                .first()
                .expect("the imported profile is still stored")
                .volume_adjustments,
            vec![-120, 0, 134, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn an_invalid_import_refuses_the_whole_file_and_keeps_the_library() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        library
            .save_equalizer_profile(ModelDriver::A3954, "Сохранённый", &gains(60))
            .expect("save the existing profile");
        for (name, values) in [
            // The model measures eight bands; the file's two are not a curve this device can take.
            ("Короткий", vec![1.0, 2.0]),
            // Out of the measured -12.0..=+13.4 dB range.
            ("Громкий", vec![20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            ("Безымянный", vec![0.0; 8]),
            (" Должен сохраниться ", vec![0.0; 8]),
        ] {
            let name = if name == "Безымянный" {
                "  "
            } else {
                name
            };
            let result = library.import_profiles(
                ModelDriver::A3954,
                &[
                    imported("Должен сохраниться", &VISIBLE_GAINS),
                    imported(name, &values),
                ],
            );
            assert!(
                result.is_err(),
                "an unusable profile refuses the whole file"
            );
            let names: Vec<&str> = library
                .profiles(ModelDriver::A3954)
                .iter()
                .map(|profile| profile.key.name.as_str())
                .collect();
            assert_eq!(
                vec!["Сохранённый"],
                names,
                "a refused file neither adds nor replaces a record"
            );
            assert!(
                library.profiles(ModelDriver::A3954)[0].volume_adjustments == gains(60).to_vec(),
                "the existing values are untouched"
            );
        }
    }

    #[test]
    fn an_import_of_a_model_without_a_visible_curve_is_refused() {
        // The Motion+ writes its own whole-decibel legacy curve, which this pilot does not store: no file is taken.
        let mut library = library(&tempfile::tempdir().expect("temporary directory"));
        assert!(matches!(
            library.import_profiles(ModelDriver::A3116, &[imported("Мой", &VISIBLE_GAINS)]),
            Err(LibraryError::NoEqualizer)
        ));
    }

    #[test]
    fn the_export_carries_only_the_measured_visible_bands() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        // A migrated 1.x record keeps the legacy ten bands; the file carries the eight this device measures.
        library
            .save_equalizer_profile(ModelDriver::A3954, "Старый", &{
                let mut legacy = [0_i16; 10];
                legacy[0] = -120;
                legacy[2] = 134;
                legacy[8] = 60;
                legacy[9] = -30;
                legacy
            })
            .expect("save the migrated profile");
        assert_eq!(
            library.export_values(ModelDriver::A3954, &["Старый".to_owned()]),
            vec![("Старый".to_owned(), vec![-120_i16, 0, 134, 0, 0, 0, 0, 0])]
        );
        assert!(
            library
                .export_values(ModelDriver::A3954, &["Другой".to_owned()])
                .is_empty(),
            "only the chosen profiles are exported"
        );
    }

    #[test]
    fn enabling_the_saved_curve_twice_excludes_only_incompatible_equalizer_fields() {
        let directory = tempfile::tempdir().unwrap();
        let model = ModelDriver::A3954;
        let mut library = library(&directory);
        library
            .save_quick_preset(
                model,
                "Работа",
                Current {
                    equalizer: Some(saved_curve(&gains(60))),
                    ..Current::default()
                },
            )
            .unwrap();
        let store = store(&directory);
        let mut migrated = store.load_versioned_library().unwrap().unwrap().library;
        let fields = &mut migrated.snapshot.quick_presets[0].fields;
        fields[0].is_enabled = false;
        fields.push(fields[0].clone());
        fields.extend([
            field(SettingId::PresetEqualizerProfile, PresetValue::U16(2)),
            field(
                SettingId::CustomEqualizerProfile,
                PresetValue::String("Мой".into()),
            ),
            field(SettingId::Ldac, PresetValue::Bool(true)),
        ]);
        store.replace_library(&migrated).unwrap();
        library.refresh().unwrap();

        for _ in 0..2 {
            let selected = library.preset_version(model, "Работа").unwrap();
            library
                .edit_preset(
                    &selected,
                    PresetEdit::SetFieldEnabled(SettingId::VolumeAdjustments, true),
                    || true,
                )
                .unwrap();
            let stored = library.preset(model, "Работа").unwrap();
            let enabled: Vec<_> = stored.fields.iter().map(|field| field.is_enabled).collect();
            assert_eq!(enabled, [true, true, false, false, true]);
        }
    }

    #[test]
    fn the_editor_loads_the_current_settings_and_keeps_the_enabled_fields() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        let before = Current {
            sound_mode: Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 9,
            }),
            equalizer: Some(saved_curve(&gains(60))),
            ..Current::default()
        };
        library
            .save_quick_preset(ModelDriver::A3954, "Работа", before)
            .expect("save the preset");
        let field = |library: &mut Library, id: SettingId, enabled: bool| {
            let selected = library
                .preset_version(ModelDriver::A3954, "Работа")
                .unwrap();
            library
                .edit_preset(&selected, PresetEdit::SetFieldEnabled(id, enabled), || true)
                .expect("the editor sets the stored field flag");
        };
        // The user chooses only the mode, not the curve.
        field(&mut library, SettingId::VolumeAdjustments, false);
        let after = Current {
            sound_mode: Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 8,
            }),
            equalizer: Some(saved_curve(&gains(-60))),
            ..Current::default()
        };
        library
            .reload_preset(ModelDriver::A3954, "Работа", after)
            .expect("the editor loads the confirmed settings");
        let stored = library
            .preset(ModelDriver::A3954, "Работа")
            .expect("the preset is still stored");
        let enabled: Vec<(&str, bool)> = stored
            .fields
            .iter()
            .map(|field| (field.setting_id.as_str(), field.is_enabled))
            .collect();
        assert!(
            enabled
                .iter()
                .any(|(id, is_enabled)| *id == "volumeAdjustments" && !*is_enabled),
            "the disabled field stays disabled: {enabled:?}"
        );
        let values = library
            .stored_quick_preset_values(ModelDriver::A3954, "Работа")
            .expect("the reloaded preset is appliable")
            .0;
        assert_eq!(
            values.sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 8,
            }),
            "the confirmed mode replaces the stored value"
        );
        assert!(
            values.equalizer.is_none(),
            "a disabled field is not part of the application"
        );

        // The enabled flags and the reloaded values survive the store's reopen.
        let reopened = Library::open(store(&directory)).0;
        let stored = reopened
            .preset(ModelDriver::A3954, "Работа")
            .expect("the preset was committed");
        assert!(
            stored
                .fields
                .iter()
                .any(|field| field.setting_id == "volumeAdjustments" && !field.is_enabled)
        );
    }

    #[test]
    fn preset_edits_recheck_the_connection_and_merge_the_latest_unrelated_changes() {
        let directory = tempfile::tempdir().unwrap();
        let mut library = library(&directory);
        let model = ModelDriver::A3954;
        let store = store(&directory);
        library
            .save_quick_preset(
                model,
                "Работа",
                Current {
                    equalizer: Some(saved_curve(&gains(60))),
                    ..Current::default()
                },
            )
            .unwrap();
        let selected = library.preset_version(model, "Работа").unwrap();
        let read = || store.load_versioned_library().unwrap().unwrap();

        // Another writer adds a record and a deletion marker after the page was shown.
        let mut latest = read().library;
        let mut other = latest.snapshot.quick_presets[0].clone();
        other.key.name = "Дома".to_owned();
        latest.snapshot.quick_presets.push(other.clone());
        latest.deleted_quick_presets.push(key(model, "В дороге"));
        store.replace_library(&latest).unwrap();
        let before = read();

        let disable_curve = PresetEdit::SetFieldEnabled(SettingId::VolumeAdjustments, false);
        assert!(matches!(
            library.edit_preset(&selected, disable_curve, || false),
            Err(LibraryError::UnknownPreset)
        ));
        assert_eq!(
            read(),
            before,
            "the session changed while waiting for the store"
        );
        library
            .edit_preset(&selected, disable_curve, || true)
            .unwrap();
        let updated = read();
        assert_eq!(
            updated.library.snapshot.quick_preset("A3954", "Дома"),
            Some(&other)
        );
        assert_eq!(
            updated.library.deleted_quick_presets,
            latest.deleted_quick_presets
        );
        assert!(
            !updated
                .library
                .snapshot
                .quick_preset("A3954", "Работа")
                .unwrap()
                .fields[0]
                .is_enabled
        );

        let selected = library.preset_version(model, "Работа").unwrap();
        let mut latest = updated.library;
        let field = &mut latest
            .snapshot
            .quick_presets
            .iter_mut()
            .find(|p| p.key == other.key)
            .unwrap()
            .fields[0];
        field.is_enabled = false;
        other.fields[0].is_enabled = false;
        store.replace_library(&latest).unwrap();
        library
            .edit_preset(&selected, PresetEdit::Delete, || true)
            .unwrap();
        let deleted = read();
        assert_eq!(deleted.library.snapshot.quick_presets, vec![other]);
        assert_eq!(
            deleted.library.deleted_quick_presets,
            latest.deleted_quick_presets
        );
    }

    #[test]
    fn an_editor_action_on_a_missing_preset_is_a_typed_refusal() {
        let mut library = library(&tempfile::tempdir().expect("temporary directory"));
        assert!(matches!(
            library.edit_preset(
                &QuickPresetRevision {
                    key: key(ModelDriver::A3954, "Нет"),
                    revision: 0
                },
                PresetEdit::SetFieldEnabled(SettingId::VolumeAdjustments, true),
                || true,
            ),
            Err(LibraryError::UnknownPreset)
        ));
        assert!(matches!(
            library.reload_preset(
                ModelDriver::A3954,
                "Нет",
                Current {
                    sound_mode: Some(SoundModeSetting::NORMAL),
                    ..Current::default()
                }
            ),
            Err(LibraryError::UnknownPreset)
        ));
    }

    #[test]
    fn the_plan_writes_only_what_the_confirmed_model_can_confirm() {
        let fields = [
            field(
                SettingId::AmbientSoundMode,
                PresetValue::String(ambient_mode::NOISE_CANCELING.into()),
            ),
            field(SettingId::ManualNoiseCanceling, PresetValue::I32(3)),
            field(
                SettingId::VolumeAdjustments,
                PresetValue::I16Vec(gains(60).to_vec()),
            ),
            field(SettingId::Ldac, PresetValue::Bool(true)),
        ];
        let (values, omitted) = quick_preset_values(&fields, ModelDriver::A3954);
        assert!(
            values.sound_mode.is_some(),
            "the positioned mode is written"
        );
        assert!(values.equalizer.is_some(), "the curve is written");
        assert_eq!(
            1, omitted,
            "the LDAC field is outside the pilot's preset write"
        );

        // The A3062 confirms the ambient mode but no position: the stored strength stays in the store.
        let (values, omitted) = quick_preset_values(&fields, ModelDriver::A3062);
        assert_eq!(values.sound_mode, None);
        assert_eq!(values.ambient_sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            2, omitted,
            "the mode-only write cannot confirm the stored level, and LDAC stays outside"
        );

        // A disabled field is not counted: the user did not select it.
        let disabled = [
            QuickPresetField {
                is_enabled: false,
                ..field(SettingId::Ldac, PresetValue::Bool(true))
            },
            field(
                SettingId::VolumeAdjustments,
                PresetValue::I16Vec(gains(0).to_vec()),
            ),
        ];
        assert_eq!(0, quick_preset_values(&disabled, ModelDriver::A3954).1);
    }
}
