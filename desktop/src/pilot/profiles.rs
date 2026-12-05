//! The pilot's equalizer profiles and quick presets, kept in the versioned [`ProfileStore`].
//!
//! Only what the card shows is saved: the positioned sound mode and the equalizer curve. A stored quick
//! preset uses the OpenSCL4 1.x field spelling (`ambientSoundMode`, `manualNoiseCanceling`,
//! `manualTransparency`, `volumeAdjustments`) and the 1.x position scale, so a later migration (#273) can
//! carry existing presets into this store without translating the fields again.
//!
//! The store belongs to the caller: the pilot passes the application configuration directory, and the tests
//! pass a temporary directory, so no test touches the user's profiles.

use openscl4_models::{
    EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerSetting, ModelDriver,
    SoundMode, SoundModeSetting,
};
use openscl4_profiles::{
    EqualizerProfile, PresetValue, ProfileKey, ProfileSnapshot, ProfileStore, ProfileStoreError,
    QuickPreset, QuickPresetField,
};
use openscl4_session::QuickPresetValues;

/// The legacy A3954 marker for user-defined equalizer gains.
///
/// The common legacy equalizer module registers `custom_preset_id: Some(0xfefe)` for the Liberty 4 Pro, and
/// the measured `03 87` write carries that id in front of the ten bands.
pub(super) const CUSTOM_PRESET_ID: u16 = 0xfefe;

/// A quick preset's field ids, as OpenSCL4 1.x spells them.
const AMBIENT_SOUND_MODE: &str = "ambientSoundMode";
const MANUAL_NOISE_CANCELING: &str = "manualNoiseCanceling";
const MANUAL_TRANSPARENCY: &str = "manualTransparency";
const VOLUME_ADJUSTMENTS: &str = "volumeAdjustments";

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
            equalizer: Some(custom_setting(&profile.volume_adjustments)),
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
    pub(super) fn preset_matches(&self, model: ModelDriver, name: &str, current: Current) -> bool {
        self.snapshot
            .quick_preset(key_model(model), name)
            .is_some_and(|preset| matches(preset_values(&preset.fields), current))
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
/// The shared curve is ten bands and the measured A3954 write carries ten bands, so a profile saved by an
/// older layout is padded with flat bands or cut to the visible ones. A stored gain outside the shared range
/// is clamped instead of refusing the whole profile, so a hand-edited store still applies.
fn custom_setting(gains: &[i16]) -> EqualizerSetting {
    let mut volume_adjustments = [0; EQUALIZER_BANDS];
    for (band, gain) in volume_adjustments.iter_mut().zip(gains) {
        *band = (*gain).clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN);
    }
    EqualizerSetting {
        preset_id: CUSTOM_PRESET_ID,
        volume_adjustments,
    }
}

/// The measured A3954 sound-mode scale: normal is 6, noise canceling is 7 to 11, transparency is 1 to 5 and
/// the strength is the distance from the center. The legacy module clamps the strength to 1..=5, and a preset
/// that carries no strength keeps the strongest position of its mode.
fn mode_position(mode: SoundMode, strength: Option<u8>) -> Option<u8> {
    let strength = strength.map_or(5, |strength| strength.clamp(1, 5));
    match mode {
        SoundMode::Normal => Some(SoundModeSetting::NORMAL.position),
        SoundMode::NoiseCanceling => Some(6 + strength),
        SoundMode::Transparency => Some(6 - strength),
        SoundMode::AirplaneMode => None,
    }
}

/// The enabled quick-preset fields that apply to the session.
///
/// Unknown ids, disabled fields and values of the wrong kind are skipped rather than turned into a device
/// write. The equalizer field keeps the custom marker, which is the only curve a saved profile or preset
/// carries.
fn preset_values(fields: &[QuickPresetField]) -> QuickPresetValues {
    let mut values = QuickPresetValues::default();
    let mut mode = None;
    let mut noise_canceling = None;
    let mut transparency = None;
    for field in fields.iter().filter(|field| field.is_enabled) {
        match (field.setting_id.as_str(), &field.value) {
            (AMBIENT_SOUND_MODE, PresetValue::String(name)) => mode = mode_from_name(name),
            (AMBIENT_SOUND_MODE, PresetValue::OptionalString(Some(name))) => {
                mode = mode_from_name(name);
            }
            (MANUAL_NOISE_CANCELING, PresetValue::I32(strength)) => {
                noise_canceling = u8::try_from(*strength).ok();
            }
            (MANUAL_TRANSPARENCY, PresetValue::I32(strength)) => {
                transparency = u8::try_from(*strength).ok();
            }
            (VOLUME_ADJUSTMENTS, PresetValue::I16Vec(gains)) => {
                values.equalizer = Some(custom_setting(gains));
            }
            _ => {}
        }
    }
    values.sound_mode = mode.and_then(|mode| {
        let strength = match mode {
            SoundMode::NoiseCanceling => noise_canceling,
            SoundMode::Transparency => transparency,
            SoundMode::Normal | SoundMode::AirplaneMode => None,
        };
        mode_position(mode, strength).map(|position| SoundModeSetting { mode, position })
    });
    values
}

/// The 1.x quick-preset fields of the current sound mode and curve.
fn fields_of(current: Current) -> Vec<QuickPresetField> {
    let mut fields = Vec::new();
    if let Some(setting) = current.sound_mode
        && let Some((mode, strength)) = strength_of(setting)
    {
        fields.push(QuickPresetField {
            setting_id: AMBIENT_SOUND_MODE.to_owned(),
            value: PresetValue::String(mode_name(mode).into()),
            is_enabled: true,
        });
        if let Some((setting_id, strength)) = strength {
            fields.push(QuickPresetField {
                setting_id: setting_id.to_owned(),
                value: PresetValue::I32(i32::from(strength)),
                is_enabled: true,
            });
        }
    }
    if let Some(equalizer) = current.equalizer {
        fields.push(QuickPresetField {
            setting_id: VOLUME_ADJUSTMENTS.to_owned(),
            value: PresetValue::I16Vec(equalizer.volume_adjustments.to_vec()),
            is_enabled: true,
        });
    }
    fields
}

/// The 1.x mode and strength of a confirmed positioned setting, when it sits on the measured scale.
///
/// A position the scale does not cover is left out of the preset instead of being rounded to a mode the
/// device did not confirm.
fn strength_of(setting: SoundModeSetting) -> Option<(SoundMode, Option<(&'static str, u8)>)> {
    match setting.mode {
        SoundMode::Normal if setting.position == SoundModeSetting::NORMAL.position => {
            Some((setting.mode, None))
        }
        SoundMode::NoiseCanceling if (7..=11).contains(&setting.position) => Some((
            setting.mode,
            Some((MANUAL_NOISE_CANCELING, setting.position - 6)),
        )),
        SoundMode::Transparency if (1..=5).contains(&setting.position) => Some((
            setting.mode,
            Some((MANUAL_TRANSPARENCY, 6 - setting.position)),
        )),
        SoundMode::Normal | SoundMode::NoiseCanceling | SoundMode::Transparency => {
            Some((setting.mode, None))
        }
        SoundMode::AirplaneMode => None,
    }
}

/// Whether a saved preset's enabled fields match the current sound mode and curve.
///
/// A field the preset does not carry does not constrain the confirmed state, so a curve-only preset matches
/// any mode and a mode-only preset matches any curve.
fn matches(values: QuickPresetValues, current: Current) -> bool {
    if let Some(sound_mode) = values.sound_mode
        && current.sound_mode != Some(sound_mode)
    {
        return false;
    }
    if let Some(equalizer) = values.equalizer
        && current.equalizer != Some(equalizer)
    {
        return false;
    }
    true
}

/// The stable model key of a profile: the public code, as the store's examples use it.
fn key_model(model: ModelDriver) -> &'static str {
    model.code()
}

/// The A3954 mode name as the 1.x quick preset stores it (the variant name of the legacy enum).
fn mode_name(mode: SoundMode) -> &'static str {
    match mode {
        SoundMode::Normal => "normal",
        SoundMode::Transparency => "transparency",
        SoundMode::NoiseCanceling => "noise-canceling",
        SoundMode::AirplaneMode => "airplane-mode",
    }
}

/// The mode the 1.x quick preset names, or `None` for an unknown name.
fn mode_from_name(name: &str) -> Option<SoundMode> {
    match name {
        "normal" => Some(SoundMode::Normal),
        "transparency" => Some(SoundMode::Transparency),
        "noise-canceling" => Some(SoundMode::NoiseCanceling),
        "airplane-mode" => Some(SoundMode::AirplaneMode),
        _ => None,
    }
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
        assert_eq!(
            values.equalizer,
            Some(EqualizerSetting {
                preset_id: CUSTOM_PRESET_ID,
                volume_adjustments: gains(60),
            })
        );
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
            equalizer: Some(EqualizerSetting {
                preset_id: CUSTOM_PRESET_ID,
                volume_adjustments: gains(60),
            }),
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
        assert_eq!(
            values.equalizer,
            Some(EqualizerSetting {
                preset_id: CUSTOM_PRESET_ID,
                volume_adjustments: gains(60),
            })
        );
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
            equalizer: Some(EqualizerSetting {
                preset_id: CUSTOM_PRESET_ID,
                volume_adjustments: gains(0),
            }),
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
    fn the_1_x_fields_use_the_measured_position_scale() {
        let fields = fields_of(Current {
            sound_mode: Some(SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 2,
            }),
            equalizer: Some(EqualizerSetting {
                preset_id: CUSTOM_PRESET_ID,
                volume_adjustments: gains(60),
            }),
        });
        assert_eq!(fields[0].setting_id, AMBIENT_SOUND_MODE);
        assert_eq!(fields[0].value, PresetValue::String("transparency".into()));
        assert_eq!(fields[1].setting_id, MANUAL_TRANSPARENCY);
        assert_eq!(fields[1].value, PresetValue::I32(4), "6 - 2 = 4");
        assert_eq!(fields[2].setting_id, VOLUME_ADJUSTMENTS);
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
        assert_eq!(
            values.equalizer,
            Some(EqualizerSetting {
                preset_id: CUSTOM_PRESET_ID,
                volume_adjustments: gains(60),
            })
        );
    }

    #[test]
    fn the_mode_fields_round_trip_every_selectable_mode() {
        for (mode, position, strength_field, strength) in [
            (SoundMode::Normal, 6, None, 0),
            (
                SoundMode::NoiseCanceling,
                11,
                Some(MANUAL_NOISE_CANCELING),
                5,
            ),
            (
                SoundMode::NoiseCanceling,
                7,
                Some(MANUAL_NOISE_CANCELING),
                1,
            ),
            (SoundMode::Transparency, 1, Some(MANUAL_TRANSPARENCY), 5),
            (SoundMode::Transparency, 5, Some(MANUAL_TRANSPARENCY), 1),
        ] {
            let mut fields = vec![QuickPresetField {
                setting_id: AMBIENT_SOUND_MODE.to_owned(),
                value: PresetValue::String(mode_name(mode).into()),
                is_enabled: true,
            }];
            if let Some(id) = strength_field {
                fields.push(QuickPresetField {
                    setting_id: id.to_owned(),
                    value: PresetValue::I32(strength),
                    is_enabled: true,
                });
            }
            assert_eq!(
                preset_values(&fields).sound_mode,
                Some(SoundModeSetting { mode, position }),
                "{mode:?} at position {position}"
            );
        }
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
            .filter(|field| field.setting_id == AMBIENT_SOUND_MODE)
            .count(),
            0,
            "the card does not offer the airplane mode, so a preset does not save it"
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
        assert_eq!(custom_setting(&[60, -30]).volume_adjustments, {
            let mut expected = [0; EQUALIZER_BANDS];
            expected[0] = 60;
            expected[1] = -30;
            expected
        });
        let gains = [60; EQUALIZER_BANDS + 4];
        let setting = custom_setting(&gains);
        assert_eq!(setting.volume_adjustments.len(), EQUALIZER_BANDS);
        assert_eq!(setting.preset_id, CUSTOM_PRESET_ID);
    }

    #[test]
    fn a_gain_outside_the_shared_range_is_clamped_before_it_is_written() {
        let setting = custom_setting(&[i16::MIN, i16::MAX]);
        assert_eq!(setting.volume_adjustments[0], EQUALIZER_MIN_GAIN);
        assert_eq!(setting.volume_adjustments[1], EQUALIZER_MAX_GAIN);
    }

    #[test]
    fn the_airplane_mode_has_no_position_on_the_scale() {
        assert_eq!(mode_position(SoundMode::AirplaneMode, None), None);
        assert_eq!(mode_position(SoundMode::Normal, Some(5)), Some(6));
        assert_eq!(mode_position(SoundMode::NoiseCanceling, Some(0)), Some(7));
        assert_eq!(mode_position(SoundMode::NoiseCanceling, Some(9)), Some(11));
        assert_eq!(mode_position(SoundMode::Transparency, Some(0)), Some(5));
        assert_eq!(mode_position(SoundMode::Transparency, Some(9)), Some(1));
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
