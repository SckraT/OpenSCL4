//! The pilot's equalizer profiles and quick presets, kept in the versioned [`ProfileStore`].
//!
//! Only what the card shows is saved: the positioned sound mode and the equalizer curve. A stored quick
//! preset uses the OpenSCL4 1.x field spelling (`ambientSoundMode`, `manualNoiseCanceling`,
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
    EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerSetting, ModelDriver,
    SoundMode, SoundModeSetting,
};
use openscl4_profiles::{
    EqualizerProfile, PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, ProfileStoreError,
    QuickPreset, QuickPresetField,
};
use openscl4_session::QuickPresetValues;
use openscq30_lib::{
    client::{
        SettingMap,
        presets::{PresetStatus, preset_summary},
        sound_mode::{self, ambient_mode, scale_mode, scale_position, sound_mode_scale_settings},
    },
    settings::{Equalizer, Range, Setting, SettingId, Value},
    storage::{QuickPreset as SharedPreset, QuickPresetField as SharedField},
};

/// The legacy A3954 marker for user-defined equalizer gains; [`crate::equalizer::CUSTOM_PRESET_ID`] owns the value.
pub(super) use crate::equalizer::CUSTOM_PRESET_ID;

/// The sound mode and curve the card currently confirms, which a new profile or preset saves.
#[derive(Clone, Copy)]
pub(super) struct Current {
    pub(super) sound_mode: Option<SoundModeSetting>,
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
    pub(super) error: Option<LibraryError>,
}

impl Store {
    /// Reads the store at `store`.
    pub(super) fn open(store: ProfileStore) -> Self {
        let (library, error) = Library::open(store);
        Self { library, error }
    }

    /// The library after a failed first-start import: empty, read-only, and carrying the stable reason.
    ///
    /// Nothing is read from the store, because the import did not activate it; nothing is written either, so a
    /// save cannot create the store file and permanently skip the retried import.
    pub(super) fn unavailable(store: ProfileStore, code: &'static str) -> Self {
        Self {
            library: Library {
                store,
                snapshot: ProfileSnapshot::default(),
                unreadable: true,
            },
            error: Some(LibraryError::Migration(code)),
        }
    }
}

/// The saved profiles and presets of every model, with the store they came from.
pub(super) struct Library {
    store: ProfileStore,
    snapshot: ProfileSnapshot,
    /// Set when the committed file was unreadable: the window shows nothing from it and refuses writes.
    unreadable: bool,
}

impl Library {
    /// Reads the store at `store`. A missing store is an empty library, not an error.
    pub(super) fn open(store: ProfileStore) -> (Self, Option<LibraryError>) {
        match store.load() {
            Ok(Some(snapshot)) => (
                Self {
                    store,
                    snapshot,
                    unreadable: false,
                },
                None,
            ),
            Ok(None) => (
                Self {
                    store,
                    snapshot: ProfileSnapshot::default(),
                    unreadable: false,
                },
                None,
            ),
            Err(error) => (
                Self {
                    store,
                    snapshot: ProfileSnapshot::default(),
                    unreadable: true,
                },
                Some(LibraryError::Store(error)),
            ),
        }
    }

    /// The saved equalizer profiles of `model`, in name order.
    pub(super) fn profiles(&self, model: ModelDriver) -> Vec<&EqualizerProfile> {
        let model = key_model(model);
        let mut profiles = self
            .snapshot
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
            .snapshot
            .quick_presets
            .iter()
            .filter(|preset| preset.key.model == model)
            .collect::<Vec<_>>();
        presets.sort_by(|left, right| left.key.name.cmp(&right.key.name));
        presets
    }

    /// Saves a profile or replaces the saved values of an existing name and commits the store.
    pub(super) fn save_profile(
        &mut self,
        model: ModelDriver,
        name: &str,
        gains: &[i16],
    ) -> Result<(), LibraryError> {
        let name = checked_name(name)?;
        let profile = EqualizerProfile {
            key: key(model, name),
            volume_adjustments: gains.to_vec(),
        };
        let mut snapshot = self.snapshot.clone();
        match snapshot
            .equalizer_profiles
            .iter_mut()
            .find(|saved| saved.key == profile.key)
        {
            Some(saved) => *saved = profile,
            None => snapshot.equalizer_profiles.push(profile),
        }
        self.commit(snapshot)
    }

    /// Saves the current sound mode and curve as a quick preset, or replaces an existing name's values.
    pub(super) fn save_preset(
        &mut self,
        model: ModelDriver,
        name: &str,
        current: Current,
    ) -> Result<(), LibraryError> {
        let name = checked_name(name)?;
        let fields = fields_of(current);
        if fields.is_empty() {
            return Err(LibraryError::EmptyPreset);
        }
        let preset = QuickPreset {
            key: key(model, name),
            fields,
        };
        let mut snapshot = self.snapshot.clone();
        match snapshot
            .quick_presets
            .iter_mut()
            .find(|saved| saved.key == preset.key)
        {
            Some(saved) => *saved = preset,
            None => snapshot.quick_presets.push(preset),
        }
        self.commit(snapshot)
    }

    /// The session request of a saved equalizer profile, if the profile exists for `model`.
    pub(super) fn profile_values(
        &self,
        model: ModelDriver,
        name: &str,
    ) -> Option<QuickPresetValues> {
        let profile = self.snapshot.equalizer_profile(key_model(model), name)?;
        Some(QuickPresetValues {
            equalizer: Some(saved_curve(&profile.volume_adjustments)),
            ..QuickPresetValues::default()
        })
    }

    /// The session request of a saved quick preset, if the preset exists for `model`.
    pub(super) fn preset_values(
        &self,
        model: ModelDriver,
        name: &str,
    ) -> Option<QuickPresetValues> {
        let preset = self.snapshot.quick_preset(key_model(model), name)?;
        Some(preset_values(&preset.fields))
    }

    /// Whether the confirmed sound mode and curve still match a saved preset's enabled fields. This is the
    /// "matches the current settings" mark, which is not the same state as "the preset was applied".
    ///
    /// The comparison is the shared client rule [`preset_summary`], given the fields the modular session would
    /// actually apply. Its legacy `SettingMap` types stay in the release client; this adapter only presents the
    /// confirmed core state in that shape, so the rule itself is not reimplemented.
    pub(super) fn preset_matches(&self, model: ModelDriver, name: &str, current: Current) -> bool {
        let Some(preset) = self.snapshot.quick_preset(key_model(model), name) else {
            return false;
        };
        let Some(applied) = shared_preset(preset_values(&preset.fields)) else {
            return false;
        };
        preset_summary(&applied, &shared_settings(current), None).status != PresetStatus::NotApplied
    }

    /// Deletes one saved equalizer profile and commits the store. Returns whether it existed.
    pub(super) fn delete_profile(
        &mut self,
        model: ModelDriver,
        name: &str,
    ) -> Result<bool, LibraryError> {
        let key = key(model, name);
        let mut snapshot = self.snapshot.clone();
        let before = snapshot.equalizer_profiles.len();
        snapshot.equalizer_profiles.retain(|saved| saved.key != key);
        if snapshot.equalizer_profiles.len() == before {
            return Ok(false);
        }
        self.commit(snapshot)?;
        Ok(true)
    }

    /// Deletes one saved quick preset and commits the store. Returns whether it existed.
    pub(super) fn delete_preset(
        &mut self,
        model: ModelDriver,
        name: &str,
    ) -> Result<bool, LibraryError> {
        let key = key(model, name);
        let mut snapshot = self.snapshot.clone();
        let before = snapshot.quick_presets.len();
        snapshot.quick_presets.retain(|saved| saved.key != key);
        if snapshot.quick_presets.len() == before {
            return Ok(false);
        }
        self.commit(snapshot)?;
        Ok(true)
    }

    /// Commits the new snapshot and keeps it only after the store accepted it.
    fn commit(&mut self, snapshot: ProfileSnapshot) -> Result<(), LibraryError> {
        if self.unreadable {
            return Err(LibraryError::Unreadable);
        }
        self.store.replace(&snapshot)?;
        self.snapshot = snapshot;
        Ok(())
    }
}

/// A save needs a name the profile and preset lists can tell apart.
fn checked_name(name: &str) -> Result<&str, LibraryError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(LibraryError::EmptyName);
    }
    Ok(name)
}

/// The equalizer write of a saved profile: the A3954 custom marker and the saved gains.
///
/// The shared curve has ten bands, so a profile saved with a shorter one is padded with flat bands and a longer
/// one is cut to the visible bands. The gain values are written as saved: the wire range belongs to the session,
/// which validates the requested curve with the model's own rule and refuses it before a frame instead of the
/// pilot silently changing the saved value.
fn saved_curve(gains: &[i16]) -> EqualizerSetting {
    let mut volume_adjustments = [0; EQUALIZER_BANDS];
    for (band, gain) in volume_adjustments.iter_mut().zip(gains) {
        *band = *gain;
    }
    EqualizerSetting {
        preset_id: CUSTOM_PRESET_ID,
        volume_adjustments,
    }
}

/// The enabled quick-preset fields that apply to the session.
///
/// The shared scale positions decide what the mode fields mean; unknown ids, disabled fields and values of the
/// wrong kind are skipped rather than turned into a device write. Each manual strength is kept separately, so
/// a preset that carries both applies the one its mode uses. A strength outside the writable range is clamped
/// here, in the client layer, so the shared scale keeps reading a measured device value exactly as it did
/// before the pilot reused it. The equalizer field keeps the custom marker, which is the only curve a saved
/// profile or preset carries.
fn preset_values(fields: &[QuickPresetField]) -> QuickPresetValues {
    let mut values = QuickPresetValues::default();
    let mut mode = None;
    let mut noise_canceling = None;
    let mut transparency = None;
    for field in fields.iter().filter(|field| field.is_enabled) {
        match field.setting_id.parse::<SettingId>() {
            Ok(SettingId::AmbientSoundMode) => {
                let name = match &field.value {
                    PresetValue::String(name) => Some(name.as_str()),
                    PresetValue::OptionalString(Some(name)) => Some(name.as_str()),
                    _ => None,
                };
                mode = name.and_then(shared_mode);
            }
            Ok(SettingId::ManualNoiseCanceling) => {
                if let PresetValue::I32(value) = field.value {
                    noise_canceling = Some(value);
                }
            }
            Ok(SettingId::ManualTransparency) => {
                if let PresetValue::I32(value) = field.value {
                    transparency = Some(value);
                }
            }
            Ok(SettingId::VolumeAdjustments) => {
                if let PresetValue::I16Vec(gains) = &field.value {
                    values.equalizer = Some(saved_curve(gains));
                }
            }
            _ => {}
        }
    }
    values.sound_mode = mode.and_then(|mode| {
        let strength = match mode {
            SoundMode::NoiseCanceling => noise_canceling,
            SoundMode::Transparency => transparency,
            SoundMode::Normal | SoundMode::AirplaneMode => None,
        }
        .map(|strength| strength.clamp(1, 5));
        let position = scale_position(shared_mode_name(mode), strength)?;
        Some(SoundModeSetting {
            mode,
            position: u8::try_from(position).ok()?,
        })
    });
    values
}

/// The 1.x quick-preset fields of the current sound mode and curve, as the shared scale names them.
fn fields_of(current: Current) -> Vec<QuickPresetField> {
    let mut fields = Vec::new();
    if let Some(setting) = current.sound_mode
        && setting.mode != SoundMode::AirplaneMode
    {
        // the shared scale decides which mode and strength a position stands for
        for (setting_id, value) in sound_mode_scale_settings(i32::from(setting.position)) {
            let Some(value) = stored_value(value) else {
                continue;
            };
            let setting_id: &'static str = setting_id.into();
            fields.push(QuickPresetField {
                setting_id: setting_id.to_owned(),
                value,
                is_enabled: true,
            });
        }
    }
    if let Some(equalizer) = current.equalizer {
        fields.push(QuickPresetField {
            setting_id: "volumeAdjustments".to_owned(),
            value: PresetValue::I16Vec(equalizer.volume_adjustments.to_vec()),
            is_enabled: true,
        });
    }
    fields
}

/// A value of the shared scale, in the stored 1.x representation. Only the value kinds the shared sound-mode
/// scale returns are persisted here.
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
    let mut fields = Vec::new();
    if let Some(setting) = values.sound_mode {
        for (setting_id, value) in sound_mode_scale_settings(i32::from(setting.position)) {
            fields.push(SharedField {
                setting_id,
                value,
                is_enabled: true,
            });
        }
    }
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
    if let Some(setting) = current.sound_mode
        && let Some((mode, strength)) = scale_mode(i32::from(setting.position))
    {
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

/// The core mode a shared ambient mode name stands for. The airplane mode is not a mode the card selects or,
/// therefore, applies from a preset.
fn shared_mode(name: &str) -> Option<SoundMode> {
    match name {
        ambient_mode::NORMAL => Some(SoundMode::Normal),
        ambient_mode::TRANSPARENCY => Some(SoundMode::Transparency),
        ambient_mode::NOISE_CANCELING => Some(SoundMode::NoiseCanceling),
        _ => None,
    }
}

/// The shared name of a core mode.
fn shared_mode_name(mode: SoundMode) -> &'static str {
    match mode {
        SoundMode::Normal => ambient_mode::NORMAL,
        SoundMode::Transparency => ambient_mode::TRANSPARENCY,
        SoundMode::NoiseCanceling => ambient_mode::NOISE_CANCELING,
        SoundMode::AirplaneMode => ambient_mode::AIRPLANE,
    }
}

/// The stable model key of a profile: the public code, as the store's examples use it.
fn key_model(model: ModelDriver) -> &'static str {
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
            .save_profile(ModelDriver::A3954, "В дороге", &gains(60))
            .expect("save the Liberty 4 Pro profile");
        library
            .save_profile(ModelDriver::A3909, "В дороге", &gains(0))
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
            .save_profile(ModelDriver::A3954, "В дороге", &gains(60))
            .expect("save a profile");
        library
            .save_profile(ModelDriver::A3954, "Дома", &gains(-60))
            .expect("save another profile");
        library
            .save_profile(ModelDriver::A3954, "В дороге", &gains(30))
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
        };
        library
            .save_preset(ModelDriver::A3954, "Работа", current)
            .expect("save a preset");

        let reopened = Library::open(store(&directory)).0;
        let presets = reopened.presets(ModelDriver::A3954);
        assert_eq!(presets.len(), 1);
        let values = reopened
            .preset_values(ModelDriver::A3954, "Работа")
            .expect("the saved preset is appliable");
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
    fn a_preset_of_an_ack_only_model_keeps_only_the_curve() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut library = library(&directory);
        let current = Current {
            sound_mode: None,
            equalizer: Some(saved_curve(&gains(0))),
        };
        library
            .save_preset(ModelDriver::A3909, "Тихий", current)
            .expect("save the curve-only preset");

        let values = library
            .preset_values(ModelDriver::A3909, "Тихий")
            .expect("the saved preset is appliable");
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

        let values = preset_values(&fields);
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
                    mode: shared_mode(mode).expect("the scale only names selectable modes"),
                    position: u8::try_from(position).expect("the scale fits a byte"),
                }),
                equalizer: None,
            };
            let values = preset_values(&fields_of(current));
            let expected = current.sound_mode;
            assert_eq!(values.sound_mode, expected, "position {position}");
        }
    }

    #[test]
    fn a_migrated_1_x_preset_uses_the_shared_mode_names() {
        // the 1.x quick presets store the legacy enum names, not the lower-case ids the pilot writes
        let values = preset_values(&[
            field(
                SettingId::AmbientSoundMode,
                PresetValue::String(ambient_mode::NOISE_CANCELING.into()),
            ),
            field(SettingId::ManualNoiseCanceling, PresetValue::I32(3)),
        ]);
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
            preset_values(&fields).sound_mode,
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
            preset_values(&fields).sound_mode,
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
            preset_values(&fields).sound_mode,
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
            preset_values(&fields).sound_mode,
            Some(SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 5,
            })
        );
    }

    #[test]
    fn an_unknown_field_is_ignored_and_an_airplane_mode_is_not_saved() {
        assert_eq!(
            preset_values(&[QuickPresetField {
                setting_id: "somethingElse".to_owned(),
                value: PresetValue::Bool(true),
                is_enabled: true,
            }]),
            QuickPresetValues::default(),
            "an unknown setting is not turned into a device write"
        );
        assert_eq!(
            fields_of(Current {
                sound_mode: Some(SoundModeSetting {
                    mode: SoundMode::AirplaneMode,
                    position: 0,
                }),
                equalizer: None,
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
        };
        let fields = fields_of(current);
        let applied = shared_preset(preset_values(&fields)).expect("the preset has fields");

        // the rule the release clients use says the same thing about the same state
        assert_eq!(
            preset_summary(&applied, &shared_settings(current), None).status,
            PresetStatus::MatchesCurrent
        );
        assert_eq!(
            preset_summary(
                &applied,
                &shared_settings(Current {
                    sound_mode: Some(SoundModeSetting::NORMAL),
                    ..current
                }),
                None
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
                None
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
            let Store { library, error } = store;
            (library, error)
        };
        assert_eq!(
            error.expect("the failed import is reported").code(),
            "ProfileMigration(Sqlite)"
        );
        assert!(library.profiles(ModelDriver::A3954).is_empty());
        assert!(matches!(
            library.save_profile(ModelDriver::A3954, "В дороге", &gains(60)),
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
                library.save_profile(ModelDriver::A3954, "В дороге", &gains(60)),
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
            library.save_profile(ModelDriver::A3954, "  ", &gains(60)),
            Err(LibraryError::EmptyName)
        ));
        assert!(matches!(
            library.save_preset(
                ModelDriver::A3954,
                "",
                Current {
                    sound_mode: Some(SoundModeSetting::NORMAL),
                    equalizer: None,
                }
            ),
            Err(LibraryError::EmptyName)
        ));
    }

    #[test]
    fn an_empty_current_state_has_nothing_to_save() {
        assert_eq!(
            fields_of(Current {
                sound_mode: None,
                equalizer: None,
            }),
            Vec::new(),
            "nothing confirmed means nothing to save"
        );
        assert!(matches!(
            library(&tempfile::tempdir().expect("temporary directory")).save_preset(
                ModelDriver::A3954,
                "Пусто",
                Current {
                    sound_mode: None,
                    equalizer: None,
                }
            ),
            Err(LibraryError::EmptyPreset)
        ));
    }
}
