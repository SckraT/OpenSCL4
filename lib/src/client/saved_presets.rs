//! Conversions of persisted 1.x equalizer profiles and quick presets into measured write values.
//!
//! Both clients keep their equalizer profiles and quick presets in the shared versioned
//! [`openscl4_profiles`] store with the OpenSCL4 1.x field spelling: `ambientSoundMode`,
//! `manualNoiseCanceling`, `manualTransparency` and `volumeAdjustments`. The custom-curve marker, the
//! sound-mode scale, the writable strength range and the shared band count are one contract, so the
//! conversion back into a session write lives here instead of being reimplemented by each client. The
//! platform clients still own where the persisted data comes from and how they project the rest.

use openscl4_models::{
    EQUALIZER_BANDS, EqualizerSetting, ModelDriver, SoundMode, SoundModeSetting,
};
use openscl4_profiles::{PresetValue, QuickPresetField};
use openscl4_session::QuickPresetValues;

use super::sound_mode::{ambient_mode, scale_position};
use crate::settings::SettingId;

/// The 1.x marker for a user-defined equalizer curve.
///
/// The value lives once in the modular core ([`openscl4_models::LEGACY_CUSTOM_PRESET_ID`]); this alias
/// only names it for the saved-preset conversions, so the lib does not spell the marker literal. The
/// measured write carries it in front of the shared bands; it is only used to build the write of a custom
/// curve, not for availability, which the session decides.
pub use openscl4_models::LEGACY_CUSTOM_PRESET_ID as LEGACY_CUSTOM_EQUALIZER_PRESET_ID;

/// The session write of a saved 1.x equalizer curve.
///
/// The shared curve always carries [`EQUALIZER_BANDS`] bands: a shorter saved curve is padded with flat
/// bands and a longer one keeps its leading bands, exactly as the 1.x client normalized a stored curve. The
/// gain values are written as saved; the wire range stays the session's own admission rule, which refuses an
/// out-of-range curve before a frame instead of the client silently changing the stored value.
pub fn saved_curve(gains: &[i16]) -> EqualizerSetting {
    let mut volume_adjustments = [0; EQUALIZER_BANDS];
    for (band, gain) in volume_adjustments.iter_mut().zip(gains) {
        *band = *gain;
    }
    EqualizerSetting {
        preset_id: LEGACY_CUSTOM_EQUALIZER_PRESET_ID,
        volume_adjustments,
    }
}

/// The core sound mode a stored 1.x name stands for.
///
/// 1.x stored the enum variant name (`NoiseCanceling`); older captures may hold a lower-case or padded
/// variant, so the comparison ignores case and surrounding whitespace. Any other value is not a mode this
/// client can write.
pub fn stored_mode(name: &str) -> Option<SoundMode> {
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

/// The stored 1.x name of a core sound mode.
///
/// The airplane mode has no stored name a selectable preset may write: the shared scale does not show it.
pub fn stored_mode_name(mode: SoundMode) -> Option<&'static str> {
    match mode {
        SoundMode::Normal => Some(ambient_mode::NORMAL),
        SoundMode::NoiseCanceling => Some(ambient_mode::NOISE_CANCELING),
        SoundMode::Transparency => Some(ambient_mode::TRANSPARENCY),
        SoundMode::AirplaneMode => None,
    }
}

/// The measured scale position of a stored mode and its manual strength.
///
/// The strength is stored user input, so it is clamped to the writable `1..=5` range here, in the client
/// layer; the shared scale keeps reading a measured device value exactly as measured. A mode the scale does
/// not show has no position.
pub fn stored_position(mode: SoundMode, strength: Option<i32>) -> Option<u8> {
    let position = scale_position(
        stored_mode_name(mode)?,
        strength.map(|strength| strength.clamp(1, 5)),
    )?;
    u8::try_from(position).ok()
}

/// The session request of one stored quick preset, and how many enabled fields stay in the store.
///
/// Both clients apply a saved 1.x preset through the same session command, so the projection from the stored
/// field spelling into [`QuickPresetValues`] is one shared rule. A disabled field is the user's choice and is
/// neither applied nor counted; an enabled field the model cannot write stays in the profile store and is
/// counted in `omitted`, so a window can name the settings a preset leaves out instead of silently narrowing it.
///
/// Only what the model's measured writes can express enters the request. A model with the positioned sound-mode
/// write applies the stored mode at its clamped scale position and uses only the strength of that mode; a model
/// with the mode-only write applies the mode and reports every stored strength as omitted, because it cannot
/// confirm a level. A stored curve is applied by every model except the Motion+ ([`ModelDriver::A3116`]), whose
/// preset gain is the legacy whole-decibel curve rather than the measured one. Unknown setting ids and values of
/// the wrong kind are counted as omitted rather than turned into a device write.
pub fn quick_preset_values(
    fields: &[QuickPresetField],
    model: ModelDriver,
) -> (QuickPresetValues, u32) {
    let capabilities = model.capabilities();
    let mut values = QuickPresetValues::default();
    let mut omitted = 0_u32;
    let mut mode = None;
    let mut noise_canceling = None;
    let mut transparency = None;
    let mut strength_fields = 0_u32;
    for field in fields.iter().filter(|field| field.is_enabled) {
        match field.setting_id.parse::<SettingId>() {
            Ok(SettingId::AmbientSoundMode) => {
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
            Ok(SettingId::ManualNoiseCanceling) => {
                if let PresetValue::I32(value) = field.value {
                    noise_canceling = Some(value);
                    strength_fields += 1;
                } else {
                    omitted += 1;
                }
            }
            Ok(SettingId::ManualTransparency) => {
                if let PresetValue::I32(value) = field.value {
                    transparency = Some(value);
                    strength_fields += 1;
                } else {
                    omitted += 1;
                }
            }
            Ok(SettingId::VolumeAdjustments) => match &field.value {
                // The A3116 writes its own whole-decibel legacy curve; the stored preset keeps the measured
                // curve, so it is not part of the measured write.
                PresetValue::I16Vec(gains)
                    if model != ModelDriver::A3116 && capabilities.equalizer_write =>
                {
                    values.equalizer = Some(saved_curve(gains));
                }
                _ => omitted += 1,
            },
            _ => omitted += 1,
        }
    }
    if let Some(mode) = mode {
        let strength = match mode {
            SoundMode::NoiseCanceling => noise_canceling,
            SoundMode::Transparency => transparency,
            SoundMode::Normal | SoundMode::AirplaneMode => None,
        };
        if capabilities.positioned_sound_mode_write
            && let Some(position) = stored_position(mode, strength)
        {
            values.sound_mode = Some(SoundModeSetting { mode, position });
            // The strength of the other stored mode (or of a mode that has none) is not part of the write.
            omitted += strength_fields - u32::from(strength.is_some());
        } else if capabilities.ambient_sound_mode_write {
            values.ambient_sound_mode = Some(mode);
            // The mode-only write cannot confirm a level, so every stored strength stays outside it.
            omitted += strength_fields;
        } else {
            omitted += 1 + strength_fields;
        }
    } else if strength_fields > 0 {
        // A strength without its mode cannot be expressed as a measured write.
        omitted += strength_fields;
    }
    (values, omitted)
}

#[cfg(test)]
mod tests {
    use openscl4_models::{EQUALIZER_BANDS, ModelDriver, SoundMode, SoundModeSetting};
    use openscl4_profiles::{PresetValue, QuickPresetField};
    use openscl4_session::QuickPresetValues;

    use super::*;
    use crate::client::sound_mode::scale_mode;
    use crate::settings::SettingId;

    #[test]
    fn a_saved_curve_is_padded_or_cut_to_the_shared_bands() {
        let mut expected = [0; EQUALIZER_BANDS];
        expected[0] = -120;
        expected[1] = 30;
        let curve = saved_curve(&[-120, 30]);
        assert_eq!(curve.volume_adjustments, expected);
        assert_eq!(curve.preset_id, LEGACY_CUSTOM_EQUALIZER_PRESET_ID);

        let gains = [60; EQUALIZER_BANDS + 4];
        let curve = saved_curve(&gains);
        assert_eq!(curve.volume_adjustments.len(), EQUALIZER_BANDS);
        assert_eq!(curve.volume_adjustments, [60; EQUALIZER_BANDS]);
    }

    #[test]
    fn a_saved_curve_carries_the_core_custom_preset_marker() {
        use openscl4_models::LEGACY_CUSTOM_PRESET_ID;

        assert_eq!(LEGACY_CUSTOM_EQUALIZER_PRESET_ID, LEGACY_CUSTOM_PRESET_ID);
        assert_eq!(saved_curve(&[60, -30]).preset_id, LEGACY_CUSTOM_PRESET_ID);
    }

    #[test]
    fn a_saved_gain_is_written_as_saved_for_the_session_to_check() {
        let curve = saved_curve(&[i16::MIN, i16::MAX]);
        assert_eq!(curve.volume_adjustments[0], i16::MIN);
        assert_eq!(curve.volume_adjustments[1], i16::MAX);
    }

    #[test]
    fn every_scale_position_round_trips_through_the_stored_mode_name() {
        for position in 1..=11 {
            let (name, strength) =
                scale_mode(position).expect("every position is on the shared scale");
            let mode = stored_mode(name).expect("the scale only names stored modes");
            assert_eq!(stored_mode_name(mode), Some(name));
            assert_eq!(
                stored_position(mode, strength),
                Some(u8::try_from(position).expect("the shared scale fits a byte"))
            );
        }
    }

    #[test]
    fn a_stored_mode_name_ignores_case_and_whitespace() {
        assert_eq!(
            stored_mode(" NoiseCanceling "),
            Some(SoundMode::NoiseCanceling)
        );
        assert_eq!(stored_mode("normal"), Some(SoundMode::Normal));
        assert_eq!(stored_mode("TRANSPARENCY"), Some(SoundMode::Transparency));
        assert_eq!(stored_mode("AirplaneMode"), Some(SoundMode::AirplaneMode));
        assert_eq!(stored_mode("SomethingElse"), None);
    }

    #[test]
    fn a_stored_strength_is_clamped_to_the_writable_range() {
        assert_eq!(
            stored_position(SoundMode::NoiseCanceling, Some(9)),
            Some(11)
        );
        assert_eq!(stored_position(SoundMode::NoiseCanceling, Some(0)), Some(7));
        assert_eq!(stored_position(SoundMode::Transparency, Some(0)), Some(5));
        assert_eq!(stored_position(SoundMode::Normal, Some(3)), Some(6));
        assert_eq!(stored_position(SoundMode::AirplaneMode, None), None);
    }

    /// A stored field with the 1.x spelling of a setting id, enabled unless a test disables it.
    fn stored_field(
        setting_id: SettingId,
        value: PresetValue,
        is_enabled: bool,
    ) -> QuickPresetField {
        let setting_id: &'static str = setting_id.into();
        QuickPresetField {
            setting_id: setting_id.to_owned(),
            value,
            is_enabled,
        }
    }

    /// The preset fields of a migrated 1.x preset that carries both client conversions.
    fn migrated_fields() -> Vec<QuickPresetField> {
        vec![
            stored_field(
                SettingId::AmbientSoundMode,
                PresetValue::String(ambient_mode::NOISE_CANCELING.to_owned()),
                true,
            ),
            stored_field(SettingId::ManualNoiseCanceling, PresetValue::I32(3), true),
            stored_field(
                SettingId::VolumeAdjustments,
                PresetValue::I16Vec(vec![60, 0, -30, 15, 0, 45, -60, 30, 0, -15]),
                true,
            ),
        ]
    }

    /// The shared projection keeps the exact values the Desktop client's former `preset_plan` produced for the
    /// models that reach it, including how many enabled fields stay in the store.
    #[test]
    fn the_shared_projection_keeps_the_former_preset_plan_values() {
        let fields = migrated_fields();
        let gains = [60_i16, 0, -30, 15, 0, 45, -60, 30, 0, -15];
        let curve = saved_curve(&gains);

        let (values, omitted) = quick_preset_values(&fields, ModelDriver::A3954);
        assert_eq!(
            values,
            QuickPresetValues {
                sound_mode: Some(SoundModeSetting {
                    mode: SoundMode::NoiseCanceling,
                    position: 9,
                }),
                ambient_sound_mode: None,
                equalizer: Some(curve),
            },
            "the positioned model applies the mode at its measured scale position and its curve"
        );
        assert_eq!(
            omitted, 0,
            "the Liberty 4 Pro expresses every projected field"
        );

        let (values, omitted) = quick_preset_values(&fields, ModelDriver::A3909);
        assert_eq!(
            values,
            QuickPresetValues {
                equalizer: Some(curve),
                ..QuickPresetValues::default()
            },
            "the acknowledgement-only model keeps only the curve"
        );
        assert_eq!(
            omitted, 2,
            "the mode and its strength stay in the store for the A3909"
        );

        let (values, omitted) = quick_preset_values(&fields, ModelDriver::A3116);
        assert_eq!(
            values,
            QuickPresetValues::default(),
            "the Motion+ keeps its own legacy curve out of the measured write"
        );
        assert_eq!(
            omitted, 3,
            "the mode, its strength and the curve stay in the store for the A3116"
        );
    }

    /// A disabled field is neither projected nor counted: the user's choice of fields is what gets reported.
    #[test]
    fn a_disabled_stored_field_is_not_projected_or_counted() {
        let fields = vec![
            stored_field(
                SettingId::AmbientSoundMode,
                PresetValue::String(ambient_mode::NOISE_CANCELING.to_owned()),
                false,
            ),
            stored_field(
                SettingId::VolumeAdjustments,
                PresetValue::I16Vec(vec![60]),
                false,
            ),
        ];

        let (values, omitted) = quick_preset_values(&fields, ModelDriver::A3909);

        assert_eq!(values, QuickPresetValues::default());
        assert_eq!(omitted, 0, "a disabled field is not a skipped write");
    }
}
