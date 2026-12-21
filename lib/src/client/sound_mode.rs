//! The sound modes as one scale from 1 to 11, as android/app/src/main/java/com/oppzippy/openscq30/ui/sound/
//! SoundModeScale.kt: 1 to 5 transparency (1 the strongest), 6 normal, 7 to 11 noise canceling (11 the strongest).

use crate::i18n::fl;
use crate::settings::{Setting, SettingId, Value};
use openscl4_models::{AmbientNoiseCancelingMode, ModelDriver, SoundMode, TransparencyMode};

use super::SettingMap;

pub const SCALE_MIN: i32 = 1;
pub const SCALE_NORMAL: i32 = 6;
pub const SCALE_MAX: i32 = 11;

/// The names a device gives its ambient sound modes. Rules compare against these rather than against literals, so a
/// name no device uses cannot be written by accident.
pub mod ambient_mode {
    pub const NOISE_CANCELING: &str = "NoiseCanceling";
    pub const TRANSPARENCY: &str = "Transparency";
    pub const NORMAL: &str = "Normal";
    pub const AIRPLANE: &str = "AirplaneMode";

    /// Every name a rule may read. The shared examples must cover each one.
    pub const ALL: &[&str] = &[NOISE_CANCELING, TRANSPARENCY, NORMAL, AIRPLANE];
}

/// The ambient modes a client offers as one choice each, in the order the core's `SoundMode` declares them and the
/// legacy ambient select lists them: noise canceling, transparency and normal.
///
/// A client filters this shared list by the model's own registration instead of building its own order, so the release
/// clients and the closed pilot cannot show the same device in different orders. Airplane mode is not a choice: no
/// model registers it as a selectable mode.
pub const MODE_CHOICES: &[SoundMode] = &[
    SoundMode::NoiseCanceling,
    SoundMode::Transparency,
    SoundMode::Normal,
];

/// The ambient modes `model` offers as choices, in [`MODE_CHOICES`] order.
///
/// A model without the ambient-mode write gets no choices, and a model whose registration excludes a mode does not
/// offer it: the caller never draws a control whose command the session would refuse before any frame.
pub fn ambient_mode_choices(model: ModelDriver) -> Vec<SoundMode> {
    if !model.capabilities().ambient_sound_mode_write {
        return Vec::new();
    }
    MODE_CHOICES
        .iter()
        .copied()
        .filter(|mode| model.supports_ambient_mode(*mode))
        .collect()
}

/// The localized name of an ambient sound mode value a device reports.
///
/// The words come from the same catalogs the release clients translate their sound-mode options from (the
/// `Translate` derive of the legacy enums uses these ids), so a client that reads only the modular confirmed state,
/// without the legacy settings snapshot, still shows the window's words instead of an empty label or an English
/// literal. `None` for a value no measured device uses.
pub fn ambient_mode_label(mode: &str) -> Option<String> {
    Some(match mode {
        ambient_mode::NOISE_CANCELING => fl!("noise-canceling"),
        ambient_mode::TRANSPARENCY => fl!("transparency"),
        ambient_mode::NORMAL => fl!("normal"),
        ambient_mode::AIRPLANE => fl!("airplane-mode"),
        _ => return None,
    })
}

/// The names a device gives its noise canceling mode. The mode whose strength the user sets is called `Manual` on
/// some devices and `Custom` on others, and both mean the same thing to a client: the device is not choosing.
pub mod noise_canceling_mode {
    pub const MANUAL: &str = "Manual";
    pub const CUSTOM: &str = "Custom";
    pub const ADAPTIVE: &str = "Adaptive";

    /// The names that mean the user sets the strength.
    pub const STRENGTH_IS_SET_BY_USER: &[&str] = &[MANUAL, CUSTOM];

    /// Every name a rule may read. The shared examples must cover each one.
    pub const ALL: &[&str] = &[MANUAL, CUSTOM, ADAPTIVE];
}

/// The window's words for a shared ambient noise-canceling sub-mode.
///
/// The modular state reports the sub-mode as a typed value, without the legacy select's translated options. The words
/// live here as the shared client's own data, using the same catalog keys, so a client shows the window's words without
/// depending on a legacy driver registration.
pub fn ambient_noise_canceling_mode_label(mode: AmbientNoiseCancelingMode) -> String {
    match mode {
        AmbientNoiseCancelingMode::Transport => fl!("transport"),
        AmbientNoiseCancelingMode::Outdoor => fl!("outdoor"),
        AmbientNoiseCancelingMode::Indoor => fl!("indoor"),
        AmbientNoiseCancelingMode::Custom => fl!("custom"),
    }
}

/// The window's words for a shared ambient transparency sub-mode, from the shared client's own keys, so the pilot
/// shows exactly the release window's words without importing a legacy driver registration.
pub fn ambient_transparency_mode_label(mode: TransparencyMode) -> String {
    match mode {
        TransparencyMode::FullyTransparent => fl!("fully-transparent"),
        TransparencyMode::VocalMode => fl!("vocal-mode"),
    }
}

// Models that keep the mode and its strength as one position from 1 to 11, which is what the scale shows. They offer
// only the strength of the current mode, so support can not be told from the settings alone.
const SCALE_MODELS: &[&str] = &["SoundcoreA3954"];

fn ambient(settings: &SettingMap) -> Option<(&[std::borrow::Cow<'static, str>], &str)> {
    match settings.get(&SettingId::AmbientSoundMode) {
        Some(Setting::Select { setting, value }) => Some((&setting.options, value)),
        _ => None,
    }
}

/// Whether the device can be shown on one scale: transparency, normal and noise canceling on one slider.
pub fn supports_sound_mode_scale(model: &str, settings: &SettingMap) -> bool {
    let Some((options, _)) = ambient(settings) else {
        return false;
    };
    SCALE_MODELS.contains(&model)
        && [
            ambient_mode::TRANSPARENCY,
            ambient_mode::NORMAL,
            ambient_mode::NOISE_CANCELING,
        ]
        .iter()
        .all(|mode| options.iter().any(|o| o == mode))
}

/// The settings shown with the ambient sound mode itself rather than in the rest of the page. The scale shows the
/// strengths itself, so these are the only settings [`mode_setting_is_visible`] decides; every other setting on the page
/// stays visible.
pub const MODE_SETTING_IDS: &[SettingId] = &[
    SettingId::AmbientSoundMode,
    SettingId::NoiseCancelingMode,
    SettingId::CustomNoiseCanceling,
    SettingId::ManualNoiseCanceling,
    SettingId::TransparencyMode,
    SettingId::ManualTransparency,
    SettingId::AirplaneMode,
];

/// How one of [`MODE_SETTING_IDS`] follows the current ambient sound mode.
enum ModeSettingRule {
    AlwaysHidden,
    InMode(&'static str),
    ManualStrength {
        mode: &'static str,
        mode_setting: SettingId,
    },
}

/// The rule for a setting in [`MODE_SETTING_IDS`], or None for a setting the mode does not govern. Every id in the
/// shared set needs a rule; the test below keeps the two from drifting apart.
fn mode_setting_rule(id: SettingId) -> Option<ModeSettingRule> {
    Some(match id {
        SettingId::AmbientSoundMode => ModeSettingRule::AlwaysHidden,
        SettingId::NoiseCancelingMode | SettingId::CustomNoiseCanceling => {
            ModeSettingRule::InMode(ambient_mode::NOISE_CANCELING)
        }
        SettingId::ManualNoiseCanceling => ModeSettingRule::ManualStrength {
            mode: ambient_mode::NOISE_CANCELING,
            mode_setting: SettingId::NoiseCancelingMode,
        },
        SettingId::TransparencyMode => ModeSettingRule::InMode(ambient_mode::TRANSPARENCY),
        SettingId::ManualTransparency => ModeSettingRule::ManualStrength {
            mode: ambient_mode::TRANSPARENCY,
            mode_setting: SettingId::TransparencyMode,
        },
        SettingId::AirplaneMode => ModeSettingRule::InMode(ambient_mode::AIRPLANE),
        _ => return None,
    })
}

/// The settings of [`MODE_SETTING_IDS`] shown with the current mode and `scale`, in their shared order.
pub fn visible_mode_setting_ids(settings: &SettingMap, scale: bool) -> Vec<SettingId> {
    MODE_SETTING_IDS
        .iter()
        .copied()
        .filter(|id| mode_setting_is_visible(settings, *id, scale))
        .collect()
}

/// Whether a setting belongs with the current mode. The scale already contains the manual strength controls. A
/// setting outside [`MODE_SETTING_IDS`] is not the rule's business and stays visible.
pub fn mode_setting_is_visible(settings: &SettingMap, id: SettingId, scale: bool) -> bool {
    let Some(rule) = mode_setting_rule(id) else {
        // a new id in the shared set without a rule of its own stays hidden instead of appearing where it may not
        // belong; any other setting on the page is not the rule's business
        return !MODE_SETTING_IDS.contains(&id);
    };
    let Some((_, mode)) = ambient(settings) else {
        return true;
    };
    match rule {
        ModeSettingRule::AlwaysHidden => false,
        ModeSettingRule::InMode(wanted) => mode == wanted,
        ModeSettingRule::ManualStrength {
            mode: wanted,
            mode_setting,
        } => !scale && mode == wanted && strength_is_set_by_user(settings, mode_setting),
    }
}

/// Devices can keep reporting the same level while adjusting it automatically. Show that status on both clients.
fn adaptive_noise_canceling_display(settings: &SettingMap) -> Option<Setting> {
    if ambient(settings).is_some_and(|(_, mode)| mode != ambient_mode::NOISE_CANCELING)
        || !matches!(
            settings.get(&SettingId::NoiseCancelingMode),
            Some(Setting::Select { value, .. }) if value == noise_canceling_mode::ADAPTIVE
        )
    {
        return None;
    }
    let Setting::Information { value, .. } = settings.get(&SettingId::AdaptiveNoiseCanceling)?
    else {
        return None;
    };
    Some(Setting::Information {
        value: value.clone(),
        translated_value: fl!("adaptive-noise-canceling-automatically"),
    })
}

/// The setting a client draws for `id`: everything is shown as the device reports it, except the adaptive noise
/// canceling level, which reads as the status saying the device adjusts it automatically. A setting the device does not
/// report has nothing to draw, which is also how the clients leave out the level while the mode is not adaptive.
pub fn displayed_setting(settings: &SettingMap, id: SettingId) -> Option<Setting> {
    if id == SettingId::AdaptiveNoiseCanceling {
        adaptive_noise_canceling_display(settings)
    } else {
        settings.get(&id).cloned()
    }
}

/// Whether the user sets the strength of the current mode. In the adaptive mode the device picks the level itself,
/// and keeps reporting the level it last chose, so a strength editor there would change nothing. The modes where the
/// user sets it are named `Manual` and `Custom`. A device without the mode setting has no adaptive mode, so its
/// strength belongs to the user.
fn strength_is_set_by_user(settings: &SettingMap, mode_id: SettingId) -> bool {
    match settings.get(&mode_id) {
        Some(Setting::Select { value, .. }) => noise_canceling_mode::STRENGTH_IS_SET_BY_USER
            .iter()
            .any(|name| value.as_ref() == *name),
        _ => true,
    }
}

/// The scale position of a mode at a strength, or None for a mode the scale does not show.
///
/// The strength is used as reported: a device reading outside the writable range stays outside it, exactly as
/// `sound_mode_scale_value` read the device value before. Callers that accept the strength from stored or user
/// input clamp it to the writable `1..=5` range themselves. A mode without a strength is at the weakest
/// position of that mode (`7` for noise canceling, `5` for transparency), which is also what the device picks
/// when switching to it.
pub fn scale_position(mode: &str, strength: Option<i32>) -> Option<i32> {
    let strength = strength.unwrap_or(1);
    match mode {
        ambient_mode::TRANSPARENCY => Some(SCALE_NORMAL - strength),
        ambient_mode::NORMAL => Some(SCALE_NORMAL),
        ambient_mode::NOISE_CANCELING => Some(SCALE_NORMAL + strength),
        _ => None,
    }
}

/// The mode and the strength of a scale position, or None for a position outside the scale. The strength is None
/// for the normal mode, which has no adjustable one.
pub fn scale_mode(position: i32) -> Option<(&'static str, Option<i32>)> {
    match position {
        SCALE_MIN..=5 => Some((ambient_mode::TRANSPARENCY, Some(SCALE_NORMAL - position))),
        6 => Some((ambient_mode::NORMAL, None)),
        7..=SCALE_MAX => Some((ambient_mode::NOISE_CANCELING, Some(position - SCALE_NORMAL))),
        _ => None,
    }
}

/// The scale position of the current mode, or None in other modes such as airplane mode.
pub fn sound_mode_scale_value(settings: &SettingMap) -> Option<i32> {
    let (_, mode) = ambient(settings)?;
    let strength = |id| match settings.get(&id) {
        Some(Setting::I32Range { value, .. }) => Some(*value),
        _ => None,
    };
    let strength = match mode {
        ambient_mode::NOISE_CANCELING => strength(SettingId::ManualNoiseCanceling),
        ambient_mode::TRANSPARENCY => strength(SettingId::ManualTransparency),
        _ => None,
    };
    scale_position(mode, strength)
}

/// The settings that put the device at a scale position, sent together.
pub fn sound_mode_scale_settings(position: i32) -> Vec<(SettingId, Value)> {
    let value = position.clamp(SCALE_MIN, SCALE_MAX);
    let mode = |name: &'static str| (SettingId::AmbientSoundMode, Value::String(name.into()));
    match value.cmp(&SCALE_NORMAL) {
        std::cmp::Ordering::Less => vec![
            mode(ambient_mode::TRANSPARENCY),
            (
                SettingId::ManualTransparency,
                Value::I32(SCALE_NORMAL - value),
            ),
        ],
        std::cmp::Ordering::Greater => vec![
            mode(ambient_mode::NOISE_CANCELING),
            (
                SettingId::ManualNoiseCanceling,
                Value::I32(value - SCALE_NORMAL),
            ),
        ],
        std::cmp::Ordering::Equal => vec![mode(ambient_mode::NORMAL)],
    }
}

#[cfg(test)]
mod tests {
    use crate::devices::soundcore::common::structures::{
        NoiseCancelingMode as LegacyNoiseCancelingMode, TransparencyMode as LegacyTransparencyMode,
    };
    use crate::settings::{Range, Select};
    use openscq30_i18n::Translate;
    use strum::VariantArray;

    use super::*;

    const MODES: [&str; 4] = [
        ambient_mode::NOISE_CANCELING,
        ambient_mode::TRANSPARENCY,
        ambient_mode::NORMAL,
        "AirplaneMode",
    ];

    fn select(options: &[&'static str], value: &'static str) -> Setting {
        Setting::Select {
            setting: Select {
                options: options.iter().map(|o| (*o).into()).collect(),
                localized_options: options.iter().map(|o| (*o).to_string()).collect(),
            },
            value: value.into(),
        }
    }

    fn strength(value: i32) -> Setting {
        Setting::I32Range {
            setting: Range {
                range: 1..=5,
                step: 1,
            },
            value,
        }
    }

    fn device(mode: &'static str, noise_canceling: i32, transparency: i32) -> SettingMap {
        SettingMap::from([
            (SettingId::AmbientSoundMode, select(&MODES, mode)),
            (SettingId::ManualNoiseCanceling, strength(noise_canceling)),
            (SettingId::ManualTransparency, strength(transparency)),
        ])
    }

    fn without(mut settings: SettingMap, id: SettingId) -> SettingMap {
        settings.remove(&id);
        settings
    }

    #[test]
    fn every_ambient_mode_has_a_localized_label() {
        for mode in ambient_mode::ALL {
            let label = ambient_mode_label(mode);
            assert!(
                label.as_deref().is_some_and(|label| !label.is_empty()),
                "{mode} has a label"
            );
        }
        assert_eq!(None, ambient_mode_label("SomeModeNoDeviceUses"));
    }

    #[test]
    fn the_scale_is_for_models_with_one_slider_and_all_three_modes() {
        assert!(supports_sound_mode_scale(
            "SoundcoreA3954",
            &device(ambient_mode::NORMAL, 3, 2)
        ));
        // the device offers only the strength of the current mode
        assert!(supports_sound_mode_scale(
            "SoundcoreA3954",
            &without(
                device(ambient_mode::NORMAL, 3, 2),
                SettingId::ManualTransparency
            )
        ));
        assert!(!supports_sound_mode_scale(
            "SoundcoreA3951",
            &device(ambient_mode::NORMAL, 3, 2)
        ));
        let mut no_normal = device(ambient_mode::NORMAL, 3, 2);
        no_normal.insert(
            SettingId::AmbientSoundMode,
            select(
                &[ambient_mode::NOISE_CANCELING, ambient_mode::TRANSPARENCY],
                ambient_mode::NOISE_CANCELING,
            ),
        );
        assert!(!supports_sound_mode_scale("SoundcoreA3954", &no_normal));
    }

    #[test]
    fn the_current_mode_is_a_position_on_the_scale() {
        assert_eq!(
            Some(6),
            sound_mode_scale_value(&device(ambient_mode::NORMAL, 3, 2))
        );
        assert_eq!(
            Some(9),
            sound_mode_scale_value(&device(ambient_mode::NOISE_CANCELING, 3, 2))
        );
        assert_eq!(
            Some(11),
            sound_mode_scale_value(&device(ambient_mode::NOISE_CANCELING, 5, 2))
        );
        assert_eq!(
            Some(4),
            sound_mode_scale_value(&device(ambient_mode::TRANSPARENCY, 3, 2))
        );
        assert_eq!(
            Some(1),
            sound_mode_scale_value(&device(ambient_mode::TRANSPARENCY, 3, 5))
        );
        assert_eq!(None, sound_mode_scale_value(&device("AirplaneMode", 3, 2)));
    }

    #[test]
    fn a_mode_without_its_strength_is_at_the_weakest_position() {
        let nc = without(
            device(ambient_mode::NOISE_CANCELING, 3, 2),
            SettingId::ManualNoiseCanceling,
        );
        let transparency = without(
            device(ambient_mode::TRANSPARENCY, 3, 2),
            SettingId::ManualTransparency,
        );
        assert_eq!(Some(7), sound_mode_scale_value(&nc));
        assert_eq!(Some(5), sound_mode_scale_value(&transparency));
    }

    fn adaptive_settings(mode: &'static str) -> SettingMap {
        let mut settings = device(ambient_mode::NOISE_CANCELING, 3, 2);
        settings.insert(
            SettingId::NoiseCancelingMode,
            select(
                &[noise_canceling_mode::MANUAL, noise_canceling_mode::ADAPTIVE],
                mode,
            ),
        );
        settings.insert(
            SettingId::AdaptiveNoiseCanceling,
            Setting::Information {
                value: "1/5".into(),
                translated_value: "1/5".into(),
            },
        );
        settings
    }

    #[test]
    fn the_adaptive_level_is_shown_as_the_status_saying_the_device_sets_it() {
        let adaptive = adaptive_settings(noise_canceling_mode::ADAPTIVE);
        assert_eq!(
            Some(Setting::Information {
                value: "1/5".into(),
                translated_value: "Automatically".into(),
            }),
            displayed_setting(&adaptive, SettingId::AdaptiveNoiseCanceling)
        );
        // every other setting is shown as the device reports it
        assert_eq!(
            adaptive.get(&SettingId::AmbientSoundMode).cloned(),
            displayed_setting(&adaptive, SettingId::AmbientSoundMode)
        );
        assert_eq!(None, displayed_setting(&adaptive, SettingId::SpatialAudio));
    }

    #[test]
    fn the_adaptive_level_is_left_out_while_the_mode_is_not_adaptive() {
        let manual = adaptive_settings(noise_canceling_mode::MANUAL);
        assert_eq!(
            None,
            displayed_setting(&manual, SettingId::AdaptiveNoiseCanceling)
        );
    }

    #[test]
    fn the_adaptive_mode_leaves_the_strength_to_the_device() {
        let with_mode = |mode: &'static str| {
            let mut settings = device(ambient_mode::NOISE_CANCELING, 3, 2);
            settings.insert(
                SettingId::NoiseCancelingMode,
                select(
                    &[noise_canceling_mode::MANUAL, noise_canceling_mode::ADAPTIVE],
                    mode,
                ),
            );
            settings
        };
        assert!(!strength_is_set_by_user(
            &with_mode(noise_canceling_mode::ADAPTIVE),
            SettingId::NoiseCancelingMode
        ));
        for mode in noise_canceling_mode::STRENGTH_IS_SET_BY_USER {
            assert!(
                strength_is_set_by_user(&with_mode(mode), SettingId::NoiseCancelingMode),
                "{mode}"
            );
        }
        // a device without the mode setting has no adaptive mode, so the user sets the strength
        assert!(strength_is_set_by_user(
            &device(ambient_mode::NOISE_CANCELING, 3, 2),
            SettingId::NoiseCancelingMode
        ));
        assert!(strength_is_set_by_user(
            &SettingMap::new(),
            SettingId::NoiseCancelingMode
        ));
    }

    #[test]
    fn a_position_sets_the_mode_and_its_strength() {
        assert_eq!(
            vec![
                (
                    SettingId::AmbientSoundMode,
                    Value::String(ambient_mode::TRANSPARENCY.into())
                ),
                (SettingId::ManualTransparency, Value::I32(5)),
            ],
            sound_mode_scale_settings(1)
        );
        assert_eq!(
            vec![(
                SettingId::AmbientSoundMode,
                Value::String(ambient_mode::NORMAL.into())
            )],
            sound_mode_scale_settings(6)
        );
        assert_eq!(
            vec![
                (
                    SettingId::AmbientSoundMode,
                    Value::String(ambient_mode::NOISE_CANCELING.into())
                ),
                (SettingId::ManualNoiseCanceling, Value::I32(1)),
            ],
            sound_mode_scale_settings(7)
        );
    }

    #[test]
    fn every_setting_with_a_mode_rule_is_in_the_shared_mode_setting_ids() {
        for id in SettingId::VARIANTS {
            assert_eq!(
                MODE_SETTING_IDS.contains(id),
                mode_setting_rule(*id).is_some(),
                "{id:?}"
            );
        }
    }

    #[test]
    fn every_position_reads_back_as_itself() {
        for position in SCALE_MIN..=SCALE_MAX {
            let settings = sound_mode_scale_settings(position);
            let Value::String(mode) = &settings[0].1 else {
                panic!("the mode comes first")
            };
            let strength = settings.get(1).map(|(_, value)| match value {
                Value::I32(value) => *value,
                _ => panic!("the strength is a number"),
            });
            let mode: &'static str = match mode.as_ref() {
                ambient_mode::TRANSPARENCY => ambient_mode::TRANSPARENCY,
                ambient_mode::NOISE_CANCELING => ambient_mode::NOISE_CANCELING,
                _ => ambient_mode::NORMAL,
            };
            let values = device(
                mode,
                if mode == ambient_mode::NOISE_CANCELING {
                    strength.unwrap()
                } else {
                    1
                },
                if mode == ambient_mode::TRANSPARENCY {
                    strength.unwrap()
                } else {
                    1
                },
            );
            assert_eq!(Some(position), sound_mode_scale_value(&values));
        }
    }

    #[test]
    fn a_position_and_its_mode_and_strength_round_trip() {
        for position in SCALE_MIN..=SCALE_MAX {
            let (mode, strength) = scale_mode(position).expect("every position is on the scale");
            assert_eq!(Some(position), scale_position(mode, strength), "{position}");
        }
        assert_eq!(Some((ambient_mode::NORMAL, None)), scale_mode(SCALE_NORMAL));
        assert_eq!(None, scale_mode(SCALE_MIN - 1));
        assert_eq!(None, scale_mode(SCALE_MAX + 1));
        assert_eq!(None, scale_position(ambient_mode::AIRPLANE, Some(3)));
    }

    /// The device value was read without clamping before the helpers were extracted; the release clients must
    /// not start changing an out-of-range reading.
    #[test]
    fn a_measured_strength_outside_the_writable_range_is_read_as_measured() {
        assert_eq!(
            Some(15),
            sound_mode_scale_value(&device(ambient_mode::NOISE_CANCELING, 9, 2))
        );
        assert_eq!(
            Some(6),
            sound_mode_scale_value(&device(ambient_mode::TRANSPARENCY, 3, 0))
        );
        assert_eq!(
            Some(SCALE_NORMAL + 9),
            scale_position(ambient_mode::NOISE_CANCELING, Some(9))
        );
    }

    /// The modular confirmed state carries the typed sub-modes; every value a device can report has a label, from
    /// the shared client's own keys without a legacy driver registration.
    #[test]
    fn every_shared_ambient_sub_mode_has_the_windows_words() {
        for mode in [
            AmbientNoiseCancelingMode::Transport,
            AmbientNoiseCancelingMode::Outdoor,
            AmbientNoiseCancelingMode::Indoor,
            AmbientNoiseCancelingMode::Custom,
        ] {
            assert!(!ambient_noise_canceling_mode_label(mode).is_empty());
        }
        for mode in [
            TransparencyMode::FullyTransparent,
            TransparencyMode::VocalMode,
        ] {
            assert!(!ambient_transparency_mode_label(mode).is_empty());
        }
    }

    /// The shared choice order and the models' subsets come from the modular core. If the core changes which ambient
    /// mode a model can select, this test fails instead of letting a client draw a control the session would refuse.
    #[test]
    fn the_choice_order_follows_the_core_model_registry() {
        // Every model whose session writes the ambient mode offers the three shared choices in the shared order.
        let full_family = [
            ModelDriver::A3004,
            ModelDriver::A3027,
            ModelDriver::A3030,
            ModelDriver::A3031,
            ModelDriver::A3028,
            ModelDriver::A3029,
            ModelDriver::A3035,
            ModelDriver::A3040,
            ModelDriver::A3062,
            ModelDriver::A3931,
            ModelDriver::A3933,
            ModelDriver::A3935,
            ModelDriver::A3936,
            ModelDriver::A3939,
            ModelDriver::A3952,
            ModelDriver::A3953,
            ModelDriver::A3957,
            ModelDriver::A3959,
            ModelDriver::A3947,
            ModelDriver::A3955,
            ModelDriver::A3968,
            ModelDriver::D1202,
            ModelDriver::D1202C,
        ];
        for model in full_family {
            assert!(
                model.capabilities().ambient_sound_mode_write,
                "{model:?} writes the ambient mode"
            );
            assert_eq!(
                MODE_CHOICES,
                ambient_mode_choices(model).as_slice(),
                "{model:?} offers the shared modes in the shared order"
            );
        }
        // A registration that excludes a mode gets the subset, still in the shared order.
        assert_eq!(
            vec![SoundMode::Transparency, SoundMode::Normal],
            ambient_mode_choices(ModelDriver::A3930),
            "the A3930 has no noise-canceling mode"
        );
        assert_eq!(
            MODE_CHOICES,
            ambient_mode_choices(ModelDriver::A3951).as_slice(),
            "the A3951 offers all three"
        );
        // A model without the write offers no choice at all, so no control is invented for it.
        for model in [
            ModelDriver::A3005,
            ModelDriver::A3033,
            ModelDriver::A3116,
            ModelDriver::A3330,
            ModelDriver::A3388,
            ModelDriver::A3876,
            ModelDriver::A3909,
            ModelDriver::A3926,
            ModelDriver::A3944,
            ModelDriver::A3945,
            ModelDriver::A3948,
            ModelDriver::A3949,
            ModelDriver::A3954,
            ModelDriver::D1101,
            ModelDriver::D1301,
        ] {
            assert!(
                !model.capabilities().ambient_sound_mode_write,
                "{model:?} has no ambient write"
            );
            assert!(
                ambient_mode_choices(model).is_empty(),
                "{model:?} gets no choice"
            );
        }
        // The core's `SoundMode` order is the shared order: airplane mode is never a choice.
        assert!(!MODE_CHOICES.contains(&SoundMode::AirplaneMode));
    }

    fn sound_mode_reference() -> serde_json::Value {
        serde_json::from_str(include_str!("fixtures/sound_mode_reference.json"))
            .expect("the recorded sound mode reference is JSON")
    }

    fn serialized_scale_settings(position: i32) -> serde_json::Value {
        let settings: Vec<(String, serde_json::Value)> = sound_mode_scale_settings(position)
            .into_iter()
            .map(|(id, value)| {
                let id: &str = <&str>::from(id);
                (
                    id.to_string(),
                    serde_json::to_value(value).expect("the value is JSON"),
                )
            })
            .collect();
        serde_json::to_value(settings).expect("the settings are JSON")
    }

    fn static_mode(mode: &str) -> &'static str {
        match mode {
            ambient_mode::NOISE_CANCELING => ambient_mode::NOISE_CANCELING,
            ambient_mode::TRANSPARENCY => ambient_mode::TRANSPARENCY,
            ambient_mode::NORMAL => ambient_mode::NORMAL,
            ambient_mode::AIRPLANE => ambient_mode::AIRPLANE,
            other => panic!("the reference names a known mode: {other}"),
        }
    }

    /// The shared scale 1..=11, its neutral position and extremes, the sub-mode words, the supported models and the
    /// unavailable or unknown states match the reference recorded before the client stopped importing the old driver
    /// enums. The reference is a fixed fixture, not derived from the functions under test.
    #[test]
    fn the_sound_mode_scale_matches_the_recorded_reference() {
        let reference = sound_mode_reference();
        assert_eq!(reference["constants"]["min"], SCALE_MIN);
        assert_eq!(reference["constants"]["normal"], SCALE_NORMAL);
        assert_eq!(reference["constants"]["max"], SCALE_MAX);

        let positions = reference["positions"].as_array().expect("positions");
        assert_eq!(11, positions.len());
        for (index, entry) in positions.iter().enumerate() {
            let position = i32::try_from(index + 1).expect("position fits i32");
            assert_eq!(entry["position"], position);
            let mode = entry["mode"].as_str().expect("mode");
            let strength = entry["strength"]
                .as_i64()
                .map(|value| i32::try_from(value).expect("strength fits i32"));
            assert_eq!(Some((mode, strength)), scale_mode(position), "{position}");
            assert_eq!(
                entry["settings"],
                serialized_scale_settings(position),
                "{position}"
            );
            let strength = strength.unwrap_or(1);
            assert_eq!(
                Some(position),
                sound_mode_scale_value(&device(static_mode(mode), strength, strength)),
                "{position}"
            );
        }
        assert_eq!(Some((ambient_mode::NORMAL, None)), scale_mode(SCALE_NORMAL));
        assert_eq!(
            Some((ambient_mode::TRANSPARENCY, Some(5))),
            scale_mode(SCALE_MIN)
        );
        assert_eq!(
            Some((ambient_mode::NOISE_CANCELING, Some(5))),
            scale_mode(SCALE_MAX)
        );

        for entry in reference["outOfRange"].as_array().expect("out of range") {
            let position = i32::try_from(entry["position"].as_i64().expect("position"))
                .expect("position fits i32");
            assert!(entry["scaleMode"].is_null());
            assert_eq!(None, scale_mode(position), "{position}");
        }
        assert_eq!(
            reference["clampedSettings"]["0"],
            serialized_scale_settings(0)
        );
        assert_eq!(
            reference["clampedSettings"]["12"],
            serialized_scale_settings(12)
        );

        for entry in reference["scaleValueCases"]
            .as_array()
            .expect("scale value cases")
        {
            let mode = entry["mode"].as_str().expect("mode");
            let strength = entry["strength"]
                .as_i64()
                .map(|value| i32::try_from(value).expect("strength fits i32"));
            let expected = entry["expected"]
                .as_i64()
                .map(|value| i32::try_from(value).expect("expected fits i32"));
            assert_eq!(expected, scale_position(mode, strength), "{entry}");
        }

        for (mode, expected) in reference["ambientLabels"]
            .as_object()
            .expect("ambient labels")
        {
            assert_eq!(
                expected.as_str(),
                ambient_mode_label(mode).as_deref(),
                "{mode}"
            );
        }
        let noise_labels = reference["noiseCancelingSubModeLabels"]
            .as_object()
            .expect("noise canceling labels");
        assert_eq!(4, noise_labels.len());
        for (name, expected) in noise_labels {
            let mode = match name.as_str() {
                "Transport" => AmbientNoiseCancelingMode::Transport,
                "Outdoor" => AmbientNoiseCancelingMode::Outdoor,
                "Indoor" => AmbientNoiseCancelingMode::Indoor,
                "Custom" => AmbientNoiseCancelingMode::Custom,
                other => panic!("{other}"),
            };
            assert_eq!(
                expected.as_str(),
                Some(ambient_noise_canceling_mode_label(mode).as_str()),
                "{name}"
            );
        }
        let transparency_labels = reference["transparencySubModeLabels"]
            .as_object()
            .expect("transparency labels");
        assert_eq!(2, transparency_labels.len());
        for (name, expected) in transparency_labels {
            let mode = match name.as_str() {
                "FullyTransparent" => TransparencyMode::FullyTransparent,
                "VocalMode" => TransparencyMode::VocalMode,
                other => panic!("{other}"),
            };
            assert_eq!(
                expected.as_str(),
                Some(ambient_transparency_mode_label(mode).as_str()),
                "{name}"
            );
        }

        // While the legacy driver enums remain, the recorded labels and the client's own words equal the
        // translations the client produced before it stopped importing them.
        for (name, legacy, mode) in [
            (
                "Transport",
                LegacyNoiseCancelingMode::Transport,
                AmbientNoiseCancelingMode::Transport,
            ),
            (
                "Outdoor",
                LegacyNoiseCancelingMode::Outdoor,
                AmbientNoiseCancelingMode::Outdoor,
            ),
            (
                "Indoor",
                LegacyNoiseCancelingMode::Indoor,
                AmbientNoiseCancelingMode::Indoor,
            ),
            (
                "Custom",
                LegacyNoiseCancelingMode::Custom,
                AmbientNoiseCancelingMode::Custom,
            ),
        ] {
            let label = legacy.translate();
            assert_eq!(
                Some(label.as_str()),
                noise_labels.get(name).and_then(serde_json::Value::as_str),
                "{name} recorded label"
            );
            assert_eq!(label, ambient_noise_canceling_mode_label(mode), "{name}");
        }
        for (name, legacy, mode) in [
            (
                "FullyTransparent",
                LegacyTransparencyMode::FullyTransparent,
                TransparencyMode::FullyTransparent,
            ),
            (
                "VocalMode",
                LegacyTransparencyMode::VocalMode,
                TransparencyMode::VocalMode,
            ),
        ] {
            let label = legacy.translate();
            assert_eq!(
                Some(label.as_str()),
                transparency_labels
                    .get(name)
                    .and_then(serde_json::Value::as_str),
                "{name} recorded label"
            );
            assert_eq!(label, ambient_transparency_mode_label(mode), "{name}");
        }

        for case in reference["supportsScale"]
            .as_array()
            .expect("supports scale")
        {
            let model = case["model"].as_str().expect("model");
            let modes: Vec<&'static str> = case["modes"]
                .as_array()
                .expect("modes")
                .iter()
                .map(|mode| static_mode(mode.as_str().expect("mode")))
                .collect();
            let settings = if modes.is_empty() {
                SettingMap::new()
            } else {
                SettingMap::from([(SettingId::AmbientSoundMode, select(&modes, modes[0]))])
            };
            assert_eq!(
                case["expected"].as_bool().expect("expected"),
                supports_sound_mode_scale(model, &settings),
                "{case}"
            );
        }
        // Unknown or unavailable state has no position and offers no scale.
        assert!(!supports_sound_mode_scale(
            "SoundcoreA3954",
            &SettingMap::new()
        ));
        assert_eq!(None, sound_mode_scale_value(&SettingMap::new()));
        assert_eq!(
            None,
            sound_mode_scale_value(&SettingMap::from([(
                SettingId::ManualNoiseCanceling,
                strength(3)
            )]))
        );
        assert_eq!(
            None,
            sound_mode_scale_value(&device("SomeModeNoDeviceUses", 3, 2))
        );
    }
}
