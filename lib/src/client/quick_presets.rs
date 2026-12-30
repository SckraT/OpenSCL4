//! Shared rules for capturing and editing quick presets.
//!
//! The legacy Android client, the Android modular bridge and the Desktop
//! migration all persist the same 1.x preset fields. The rules deciding which
//! catalog setting becomes a field, how an overwrite keeps enabled and
//! unavailable fields, and how the equalizer fields exclude each other live
//! here so no client keeps a drifting copy (ADR-0001).

use std::collections::HashMap;

use crate::{
    settings::{Setting, SettingId},
    storage::QuickPresetField,
};

/// The setting ids that describe the same equalizer curve and exclude each other.
pub const EQUALIZER_PRESET_FIELD_IDS: [&str; 3] = [
    "presetEqualizerProfile",
    "customEqualizerProfile",
    "volumeAdjustments",
];

/// Whether a catalog setting is captured as a stored quick-preset field.
///
/// Only writable settings that are not actions are captured; actions (including
/// the ACK-only `ActionSelect`), informational rows and the local profile
/// import/export operations are not. Write-only import strings such as the
/// development `SendPacket` remain capturable, as they were before.
pub fn captures_preset_field(setting_id: SettingId, setting: &Setting) -> bool {
    !matches!(
        setting_id,
        SettingId::ImportCustomEqualizerProfiles | SettingId::ExportCustomEqualizerProfiles
    ) && setting.mode().is_writable()
        && !setting.is_action()
}

/// Field access needed by the shared quick-preset editing rules.
pub trait PresetFieldEdit {
    fn preset_field_setting_id(&self) -> &str;
    fn preset_field_is_enabled(&self) -> bool;
    fn preset_field_set_enabled(&mut self, is_enabled: bool);
}

impl PresetFieldEdit for QuickPresetField {
    fn preset_field_setting_id(&self) -> &str {
        let setting_id: &'static str = self.setting_id.into();
        setting_id
    }

    fn preset_field_is_enabled(&self) -> bool {
        self.is_enabled
    }

    fn preset_field_set_enabled(&mut self, is_enabled: bool) {
        self.is_enabled = is_enabled;
    }
}

impl PresetFieldEdit for openscl4_profiles::QuickPresetField {
    fn preset_field_setting_id(&self) -> &str {
        &self.setting_id
    }

    fn preset_field_is_enabled(&self) -> bool {
        self.is_enabled
    }

    fn preset_field_set_enabled(&mut self, is_enabled: bool) {
        self.is_enabled = is_enabled;
    }
}

/// Merges freshly captured preset fields with the existing stored preset.
///
/// A field that already existed keeps its enabled flag (the flag of any
/// duplicate occurrence counts as enabled, as the legacy database reader did).
/// Every existing field the current confirmed state did not report is appended
/// unchanged, so unavailable or unsupported stored values are not lost. A new
/// preset starts with every captured field disabled.
pub fn merge_captured_preset_fields<F: PresetFieldEdit + Clone>(
    existing: Option<&[F]>,
    mut captured: Vec<F>,
) -> Vec<F> {
    let Some(existing) = existing else {
        return captured;
    };
    let mut enabled_by_id: HashMap<&str, bool> = HashMap::new();
    for field in existing {
        *enabled_by_id
            .entry(field.preset_field_setting_id())
            .or_insert(false) |= field.preset_field_is_enabled();
    }
    let captured_ids: Vec<String> = captured
        .iter()
        .map(|field| field.preset_field_setting_id().to_owned())
        .collect();
    for field in &mut captured {
        if let Some(is_enabled) = enabled_by_id.get(field.preset_field_setting_id()) {
            field.preset_field_set_enabled(*is_enabled);
        }
    }
    let unavailable = existing
        .iter()
        .filter(|field| {
            !captured_ids
                .iter()
                .any(|id| id == field.preset_field_setting_id())
        })
        .cloned();
    captured.extend(unavailable);
    captured
}

/// Which other equalizer fields enabling `setting_id` disables.
pub fn conflicting_equalizer_preset_fields(
    setting_id: SettingId,
    is_enabled: bool,
) -> Vec<SettingId> {
    let id: &str = setting_id.into();
    if !is_enabled || !EQUALIZER_PRESET_FIELD_IDS.contains(&id) {
        return Vec::new();
    }
    EQUALIZER_PRESET_FIELD_IDS
        .into_iter()
        .filter(|other| *other != id)
        .map(|other| {
            other
                .parse()
                .expect("every equalizer preset field id is a known setting id")
        })
        .collect()
}

/// Sets the enabled flag of a stored field, including the equalizer exclusion rule.
///
/// Returns whether the target setting id existed in the stored fields. When it
/// does not, the preset is left unchanged (no equalizer conflict is disabled).
pub fn set_quick_preset_field_enabled<F: PresetFieldEdit>(
    fields: &mut [F],
    setting_id: &str,
    is_enabled: bool,
) -> bool {
    if !fields
        .iter()
        .any(|field| field.preset_field_setting_id() == setting_id)
    {
        return false;
    }
    if is_enabled && EQUALIZER_PRESET_FIELD_IDS.contains(&setting_id) {
        for field in fields.iter_mut() {
            if field.preset_field_setting_id() != setting_id
                && EQUALIZER_PRESET_FIELD_IDS.contains(&field.preset_field_setting_id())
            {
                field.preset_field_set_enabled(false);
            }
        }
    }
    for field in fields
        .iter_mut()
        .filter(|field| field.preset_field_setting_id() == setting_id)
    {
        field.preset_field_set_enabled(is_enabled);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy_field(setting_id: SettingId, is_enabled: bool) -> QuickPresetField {
        QuickPresetField {
            setting_id,
            value: crate::settings::Value::Bool(false),
            is_enabled,
        }
    }

    #[test]
    fn capturing_skips_actions_information_and_local_profile_operations() {
        use crate::settings::Select;
        assert!(captures_preset_field(
            SettingId::AmbientSoundMode,
            &Setting::Select {
                setting: Select {
                    options: vec!["Normal".into()],
                    localized_options: vec!["Normal".into()],
                },
                value: "Normal".into(),
            }
        ));
        assert!(!captures_preset_field(
            SettingId::ImportCustomEqualizerProfiles,
            &Setting::ImportString {
                confirmation_message: None,
            }
        ));
        assert!(!captures_preset_field(
            SettingId::ExportCustomEqualizerProfiles,
            &Setting::MultiSelect {
                setting: Select {
                    options: vec!["Дом".into()],
                    localized_options: vec!["Дом".into()],
                },
                values: vec![],
            }
        ));
        assert!(!captures_preset_field(
            SettingId::ResetButtonsToDefault,
            &Setting::Action
        ));
        assert!(
            captures_preset_field(
                SettingId::SendPacket,
                &Setting::ImportString {
                    confirmation_message: None,
                }
            ),
            "a write-only non-action setting such as SendPacket stays captured in a quick preset"
        );
        assert!(
            !captures_preset_field(
                SettingId::ImmersiveExperience,
                &Setting::ActionSelect {
                    setting: Select {
                        options: vec!["Disabled".into(), "GamingMode".into(), "MovieMode".into()],
                        localized_options: vec![
                            "Disabled".into(),
                            "Gaming mode".into(),
                            "Movie mode".into(),
                        ],
                    },
                }
            ),
            "an ACK-only action has no readable state and is not captured as a preset field"
        );
        assert!(!captures_preset_field(
            SettingId::FirmwareVersion,
            &Setting::Information {
                value: "1".into(),
                translated_value: "1".into(),
            }
        ));
        assert!(!captures_preset_field(
            SettingId::VolumeAdjustments,
            &Setting::Equalizer {
                setting: crate::settings::Equalizer {
                    band_hz: Vec::<u16>::new().into(),
                    fraction_digits: 1,
                    min: -10,
                    max: 10,
                },
                read_only: true,
                value: vec![],
            }
        ));
    }

    #[test]
    fn overwriting_keeps_enabled_flags_and_unavailable_stored_fields() {
        let existing = vec![
            legacy_field(SettingId::AmbientSoundMode, true),
            legacy_field(SettingId::ManualNoiseCanceling, true),
        ];
        let captured = vec![
            legacy_field(SettingId::AmbientSoundMode, false),
            legacy_field(SettingId::PresetEqualizerProfile, false),
        ];
        let merged = merge_captured_preset_fields(Some(&existing), captured);
        assert_eq!(
            merged
                .iter()
                .map(|f| (f.setting_id, f.is_enabled))
                .collect::<Vec<_>>(),
            vec![
                (SettingId::AmbientSoundMode, true),
                (SettingId::PresetEqualizerProfile, false),
                (SettingId::ManualNoiseCanceling, true),
            ]
        );
        let fresh = merge_captured_preset_fields(
            None,
            vec![legacy_field(SettingId::AmbientSoundMode, false)],
        );
        assert!(!fresh[0].is_enabled);
    }

    #[test]
    fn setting_the_same_enabled_value_twice_keeps_the_requested_state() {
        let mut fields = [
            legacy_field(SettingId::PresetEqualizerProfile, true),
            legacy_field(SettingId::VolumeAdjustments, false),
        ];
        for enabled in [true, true, false, false] {
            assert!(set_quick_preset_field_enabled(
                &mut fields,
                "volumeAdjustments",
                enabled
            ));
            assert_eq!(
                fields.each_ref().map(|field| field.is_enabled),
                [false, enabled]
            );
        }
    }

    #[test]
    fn enabling_one_equalizer_field_disables_the_other_two() {
        let mut fields = vec![
            legacy_field(SettingId::PresetEqualizerProfile, true),
            legacy_field(SettingId::CustomEqualizerProfile, true),
            legacy_field(SettingId::VolumeAdjustments, true),
            legacy_field(SettingId::AmbientSoundMode, true),
        ];
        assert!(set_quick_preset_field_enabled(
            &mut fields,
            "volumeAdjustments",
            true
        ));
        assert_eq!(
            fields.iter().map(|f| f.is_enabled).collect::<Vec<_>>(),
            vec![false, false, true, true]
        );
        assert!(set_quick_preset_field_enabled(
            &mut fields,
            "presetEqualizerProfile",
            false
        ));
        assert_eq!(
            fields.iter().map(|f| f.is_enabled).collect::<Vec<_>>(),
            vec![false, false, true, true]
        );
        assert!(!set_quick_preset_field_enabled(
            &mut fields,
            "missingSetting",
            true
        ));
        assert_eq!(
            conflicting_equalizer_preset_fields(SettingId::VolumeAdjustments, true),
            vec![
                SettingId::PresetEqualizerProfile,
                SettingId::CustomEqualizerProfile
            ]
        );
        assert!(
            conflicting_equalizer_preset_fields(SettingId::VolumeAdjustments, false).is_empty()
        );
        assert!(conflicting_equalizer_preset_fields(SettingId::AmbientSoundMode, true).is_empty());
    }
}
