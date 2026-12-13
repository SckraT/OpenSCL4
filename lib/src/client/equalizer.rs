//! Equalizer values and the profile file format, as android/app/src/main/java/com/oppzippy/openscq30/ui/sound/
//! EqualizerProfileTransfer.kt and SoundEqualizerPage.kt handle them.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use openscl4_models::{
    A3116_CUSTOM_PRESET_ID, DeviceState, EQUALIZER_BANDS, EqualizerSetting,
    LEGACY_CUSTOM_PRESET_ID, ModelDriver,
};

use crate::devices::soundcore::{
    a3116, a3876, common::modules::equalizer as legacy_equalizer, d1101,
};
use crate::equalizer_profiles::{self, ProfileConstraints, ProfileValidationError};
use crate::settings::Equalizer;

pub use crate::equalizer_profiles::{TransferProfile, decibels, device_values, profiles_json};

/// Every factory preset identifier the legacy registrations name, with the client's words for it.
///
/// The words are the registration tables' own `localized_name` closures (the common twenty-two-entry table and the
/// Motion+'s six-entry table), the same strings the release window shows. A modular client reads them from there instead
/// of repeating the catalog ids a third time. The table is built once.
fn legacy_preset_labels() -> &'static BTreeMap<&'static str, fn() -> String> {
    static LABELS: LazyLock<BTreeMap<&'static str, fn() -> String>> = LazyLock::new(|| {
        let mut labels = BTreeMap::new();
        for preset in legacy_equalizer::common_settings().presets {
            labels.insert(preset.name, preset.localized_name);
        }
        for preset in a3116::modules::equalizer::module_settings().presets {
            labels.insert(preset.name, preset.localized_name);
        }
        // The A3876 is the only other registration with names of its own: its
        // `Balanced` and `VolumeBooster` presets are not in the common table.
        for preset in a3876::equalizer_settings().presets {
            labels.insert(preset.name, preset.localized_name);
        }
        for preset in d1101::equalizer_settings().presets {
            labels.insert(preset.name, preset.localized_name);
        }
        labels
    });
    &LABELS
}

/// The window's words for a factory preset the modular core's tables name.
///
/// The core keeps each factory preset as the legacy driver's stable identifier
/// (`SoundcoreSignature`, `BassBooster`, ...). A client that reads only the
/// modular confirmed state has no device select to translate them from, so the
/// words come from the legacy registrations' own tables. `None` for an
/// identifier no registration names, which a client leaves untranslated
/// instead of guessing.
pub fn factory_preset_label(name: &str) -> Option<String> {
    legacy_preset_labels()
        .get(name)
        .map(|localized_name| localized_name())
}

/// A factory preset of a model's own equalizer table, with the curve the model writes for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FactoryPreset {
    /// The preset's stable legacy identifier, which is also the value a client sends.
    pub name: &'static str,
    /// The curve the model writes for this preset.
    pub setting: EqualizerSetting,
}

/// The factory presets the Equalizer page offers for the confirmed model, in the table's order.
///
/// The modular core carries every model's preset table (`openscl4_models::factory_presets`), copied from
/// the legacy registrations: the common twenty-two-entry table and its type-2 variant, the models' own
/// tables (Q11i/Life A2 NC, Space A40/Life A2 NC, C30i, A3876, A3944, Liberty 3 Pro, D1101), the
/// Motion+'s six entries, the A3949's type-2 table and the A3909's own table, whose identifiers the
/// legacy module names with the same shared names. The rule lives here, next to the words and the write
/// rule, so the desktop page and
/// the CLI setting contract cannot disagree about which model has a table.
///
/// A model whose curve stores fewer than ten bands (the eight-band families) gets the invisible-band
/// sentinel of the common table zeroed: the core's write rule refuses a curve with a non-zero band past
/// the stored layout, and the release window never sent those bands either.
pub fn factory_presets(model: ModelDriver) -> Vec<FactoryPreset> {
    let stored_bands = model.equalizer_bands();
    openscl4_models::factory_presets(model)
        .map(|presets| {
            presets
                .iter()
                .map(|preset| {
                    let mut volume_adjustments = preset.volume_adjustments;
                    volume_adjustments[stored_bands..].fill(0);
                    FactoryPreset {
                        name: preset.name,
                        setting: EqualizerSetting {
                            preset_id: preset.id,
                            volume_adjustments,
                        },
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Whether the model admits a user-defined curve, using the core's own write rule.
///
/// The legacy registration of a model without a custom preset id (`custom_preset_id: None`, the A3949) has a
/// read-only `VolumeAdjustments`, and the modular core keeps that rule: the model refuses every curve outside its
/// factory table. The Motion+ writes its custom curve under its own marker, which is why the marker is the model's and
/// not the common one.
pub fn custom_equalizer_curve_writable(model: ModelDriver) -> bool {
    let preset_id = if model == ModelDriver::A3116 {
        A3116_CUSTOM_PRESET_ID
    } else {
        LEGACY_CUSTOM_PRESET_ID
    };
    model.equalizer_is_writable(EqualizerSetting {
        preset_id,
        volume_adjustments: [0; EQUALIZER_BANDS],
    })
}

/// Whether the Equalizer page shows the confirmed curve read-only: the confirmed state does not admit a write, or the
/// model registers no user curve (the A3949), where only the factory table can reach the device.
pub fn equalizer_page_read_only(state: &DeviceState) -> bool {
    !state.equalizer_write_available() || !custom_equalizer_curve_writable(state.model)
}

/// The measured visible frequencies of the common equalizer curve.
///
/// The eight-band layouts store the same bands they show; the legacy family stores ten and shows the measured eight.
/// This is the shared table both clients expose through [`visible_equalizer_bands`]; the Motion+ nine-band legacy
/// scale is the CLI's own layout and is not described here.
const COMMON_BAND_HZ: [u16; 8] = [100, 200, 400, 800, 1600, 3200, 6400, 12800];

/// The visible band frequencies of a model whose stored curve has `stored_bands` bands.
///
/// `None` for a layout this rule does not describe (the Motion+ nine-band legacy scale has its own table in the CLI,
/// which is the client that supports it). Keeping the common table here means the desktop page and the CLI setting
/// contract cannot drift apart.
pub fn visible_equalizer_bands(stored_bands: usize) -> Option<&'static [u16]> {
    match stored_bands {
        8 | 10 => Some(&COMMON_BAND_HZ),
        _ => None,
    }
}

pub fn parse_profiles(text: &str) -> Option<Vec<TransferProfile>> {
    equalizer_profiles::parse_profiles(text.trim()).ok()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportStatus {
    New,
    Replaces,
    WrongBandCount,
    OutOfRange,
}

impl ImportStatus {
    pub fn is_valid(self) -> bool {
        matches!(self, Self::New | Self::Replaces)
    }
}

/// What importing would do with each profile, checked the way the library checks it: the device's number of bands,
/// and each value within its range once scaled to the device's precision. Without the device's equalizer (while only
/// one earbud is connected) only the names are compared, and the library checks the rest.
pub fn preview_import(
    profiles: &[TransferProfile],
    existing_names: &[&str],
    equalizer: Option<&Equalizer>,
) -> Vec<ImportStatus> {
    let constraints = equalizer.map(ProfileConstraints::from);
    profiles
        .iter()
        .map(|profile| {
            match constraints
                .as_ref()
                .map(|limits| equalizer_profiles::validate_profile(profile, limits))
            {
                Some(Err(ProfileValidationError::WrongBandCount { .. })) => {
                    ImportStatus::WrongBandCount
                }
                Some(Err(ProfileValidationError::OutOfRange { .. })) => ImportStatus::OutOfRange,
                _ if existing_names.contains(&profile.name.as_str()) => ImportStatus::Replaces,
                _ => ImportStatus::New,
            }
        })
        .collect()
}

/// A value the user typed, in decibels with a point or a comma, in device units. Rejects overflow, values out of the
/// device's range and precision the device can not represent.
pub fn parse_equalizer_value(text: &str, equalizer: &Equalizer) -> Option<i16> {
    let text = text.trim().replace(',', ".");
    let (negative, digits) = match text
        .strip_prefix('-')
        .or_else(|| text.strip_prefix('\u{2212}'))
    {
        Some(rest) => (true, rest.to_string()),
        None => (false, text.strip_prefix('+').unwrap_or(&text).to_string()),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
    if whole.is_empty() && fraction.is_empty()
        || !whole
            .chars()
            .chain(fraction.chars())
            .all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let places = usize::try_from(equalizer.fraction_digits).ok()?;
    // digits past the device's precision may only be zeros
    let (kept, dropped) = fraction.split_at(fraction.len().min(places));
    if dropped.chars().any(|c| c != '0') {
        return None;
    }
    let mut units: i64 = 0;
    for c in whole
        .chars()
        .chain(kept.chars())
        .chain(std::iter::repeat_n('0', places - kept.len()))
    {
        units = units
            .checked_mul(10)?
            .checked_add(i64::from(c.to_digit(10)?))?;
    }
    let units = if negative { -units } else { units };
    (i64::from(equalizer.min)..=i64::from(equalizer.max))
        .contains(&units)
        .then_some(units as i16)
}

/// A device value in decibels with a point and no trailing zeros: 134 with one fraction digit is "13.4".
pub fn format_equalizer_value(value: i16, fraction_digits: i16) -> String {
    let places = usize::try_from(fraction_digits).unwrap_or(0);
    let magnitude = i32::from(value).unsigned_abs();
    let text = format!("{magnitude:0width$}", width = places + 1);
    let (whole, fraction) = text.split_at(text.len() - places);
    let fraction = fraction.trim_end_matches('0');
    let sign = if value < 0 { "-" } else { "" };
    if fraction.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{fraction}")
    }
}

/// A band's frequency without its unit, and whether it is in kilohertz: 1600 Hz is ("1.6", true).
pub fn frequency(hz: u16) -> (String, bool) {
    if hz < 1000 {
        (hz.to_string(), false)
    } else {
        let khz = format!("{}.{:03}", hz / 1000, hz % 1000);
        (
            khz.trim_end_matches('0').trim_end_matches('.').to_string(),
            true,
        )
    }
}

/// Old profiles still to move over: one that has a custom profile of the same name was moved already.
pub fn unmigrated<'a, T>(legacy: &'a [(String, T)], custom_names: &[&str]) -> Vec<&'a (String, T)> {
    legacy
        .iter()
        .filter(|(name, _)| !custom_names.contains(&name.as_str()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn equalizer() -> Equalizer {
        Equalizer {
            band_hz: vec![100, 200, 400, 800, 1600, 3200, 6400, 12800].into(),
            fraction_digits: 1,
            min: -120,
            max: 134,
        }
    }

    fn profile(name: &str, values: &[f64]) -> TransferProfile {
        TransferProfile {
            name: name.to_string(),
            volume_adjustments: values.to_vec(),
        }
    }

    const FLAT: [f64; 8] = [0.0; 8];

    #[test]
    fn reads_the_library_export_format() {
        let json = r#"[{"name": "test profile", "volumeAdjustments": [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7]}]"#;
        assert_eq!(
            Some(vec![profile(
                "test profile",
                &[0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7]
            )]),
            parse_profiles(json)
        );
    }

    #[test]
    fn written_profiles_read_back_the_same() {
        let profiles = vec![
            profile("a", &FLAT),
            profile("b", &[-12.0, 13.4, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0]),
        ];
        assert_eq!(
            Some(profiles.clone()),
            parse_profiles(&profiles_json(&profiles))
        );
    }

    #[test]
    fn text_that_is_not_a_profiles_file_is_rejected() {
        assert_eq!(None, parse_profiles("hello"));
        assert_eq!(None, parse_profiles(r#"{"name": "not a list"}"#));
        assert_eq!(None, parse_profiles(r#"[{"name": "no values"}]"#));
    }

    #[test]
    fn preview_says_what_importing_would_do() {
        let preview = preview_import(
            &[
                profile("new", &FLAT),
                profile("saved", &FLAT),
                profile("short", &[1.0, 2.0]),
                profile("loud", &[20.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            ],
            &["saved"],
            Some(&equalizer()),
        );
        assert_eq!(
            vec![
                ImportStatus::New,
                ImportStatus::Replaces,
                ImportStatus::WrongBandCount,
                ImportStatus::OutOfRange
            ],
            preview
        );
    }

    #[test]
    fn the_range_is_checked_at_the_device_precision_like_the_library() {
        let status = |value| {
            preview_import(
                &[profile("p", &[value, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0])],
                &[],
                Some(&equalizer()),
            )[0]
        };
        assert_eq!(ImportStatus::New, status(13.4));
        assert_eq!(ImportStatus::New, status(-12.04));
        // -12.05 rounds away from zero to -121, past the minimum of -120
        assert_eq!(ImportStatus::OutOfRange, status(-12.05));
        assert_eq!(ImportStatus::OutOfRange, status(f64::NAN));
    }

    #[test]
    fn without_the_equalizer_only_names_are_compared() {
        let preview = preview_import(
            &[profile("short", &[1.0]), profile("saved", &[1.0])],
            &["saved"],
            None,
        );
        assert_eq!(vec![ImportStatus::New, ImportStatus::Replaces], preview);
    }

    #[test]
    fn values_are_scaled_to_the_device() {
        assert_eq!(
            vec![-120, 134, 5, 0],
            device_values(&profile("p", &[-12.0, 13.4, 0.5, 0.0]), 1)
        );
        assert_eq!(vec![-12.0, 13.4, 0.5], decibels(&[-120, 134, 5], 1));
    }

    #[test]
    fn old_profiles_with_a_saved_profile_of_the_same_name_were_moved_already() {
        let legacy = vec![("Old".to_string(), 1), ("Moved".to_string(), 2)];
        assert_eq!(vec![&legacy[0]], unmigrated(&legacy, &["Moved"]));
    }

    #[test]
    fn accepts_device_limits_and_a_decimal_comma() {
        let eq = Equalizer {
            band_hz: vec![100].into(),
            fraction_digits: 1,
            min: -120,
            max: 134,
        };
        assert_eq!(Some(-120), parse_equalizer_value("-12", &eq));
        assert_eq!(Some(134), parse_equalizer_value("13.4", &eq));
        assert_eq!(Some(25), parse_equalizer_value(" 2,5 ", &eq));
        assert_eq!(Some(0), parse_equalizer_value("0.0", &eq));
        assert_eq!(Some(-15), parse_equalizer_value("\u{2212}1,5", &eq));
    }

    #[test]
    fn rejects_values_that_would_overflow_or_require_rounding() {
        let eq = Equalizer {
            band_hz: vec![100].into(),
            fraction_digits: 1,
            min: -120,
            max: 134,
        };
        for text in [
            "13.5",
            "-12.1",
            "6553.6",
            "1.01",
            "",
            "-",
            "NaN",
            "1.2.3",
            "99999999999999999999",
        ] {
            assert_eq!(None, parse_equalizer_value(text, &eq), "{text}");
        }
    }

    #[test]
    fn formats_stored_values_without_changing_device_precision() {
        assert_eq!("13.4", format_equalizer_value(134, 1));
        assert_eq!("-12", format_equalizer_value(-120, 1));
        assert_eq!("0.25", format_equalizer_value(25, 2));
        assert_eq!("0", format_equalizer_value(0, 1));
        assert_eq!("-0.5", format_equalizer_value(-5, 1));
        assert_eq!("6", format_equalizer_value(6, 0));
    }

    #[test]
    fn the_visible_bands_are_the_measured_common_curve() {
        let bands = visible_equalizer_bands(10).expect("the legacy family shows the common curve");
        assert_eq!(
            &[100, 200, 400, 800, 1600, 3200, 6400, 12800],
            bands,
            "the measured common curve both clients show"
        );
        assert_eq!(
            Some(bands),
            visible_equalizer_bands(8),
            "the eight-band layouts store and show the same bands"
        );
        // The Motion+ nine-band table is the CLI's own layout; the desktop page refuses that whole-decibel scale.
        assert_eq!(None, visible_equalizer_bands(9));
        assert_eq!(None, visible_equalizer_bands(4));
    }

    #[test]
    fn frequencies_switch_to_kilohertz_at_one_thousand() {
        assert_eq!(("800".to_string(), false), frequency(800));
        assert_eq!(("1.6".to_string(), true), frequency(1600));
        assert_eq!(("1".to_string(), true), frequency(1000));
        assert_eq!(("12.8".to_string(), true), frequency(12800));
    }

    /// Every identifier the modular core's factory-preset tables carry has the window's words; a client that reads
    /// only the confirmed state shows the same names as the release clients.
    #[test]
    fn every_factory_preset_the_core_tables_name_has_the_windows_words() {
        let mut names = Vec::new();
        for model in openscl4_models::registry::DRIVERS {
            for preset in factory_presets(model) {
                names.push(preset.name);
            }
        }
        assert!(!names.is_empty());
        for name in names {
            let label = factory_preset_label(name);
            assert!(
                label.as_deref().is_some_and(|label| !label.is_empty()),
                "{name} has a label"
            );
        }
        assert_eq!(None, factory_preset_label("SomePresetNoDeviceUses"));
    }

    /// The page's factory tables are the core's own tables, entry for entry, on every model that has one, and a
    /// model without a core table gets no chips rather than invented presets. If the core table or the model list
    /// changes, this test fails instead of the page showing a stale table.
    #[test]
    fn the_page_preset_tables_are_the_core_tables() {
        let mut tables = 0;
        for model in openscl4_models::registry::DRIVERS {
            let page = factory_presets(model);
            let Some(core) = openscl4_models::factory_presets(model) else {
                assert!(page.is_empty(), "{model:?} has no core table");
                continue;
            };
            tables += 1;
            assert_eq!(core.len(), page.len(), "{model:?}");
            let stored = model.equalizer_bands();
            for (preset, core) in page.iter().zip(core) {
                assert_eq!(core.id, preset.setting.preset_id, "{model:?} {}", core.name);
                assert_eq!(core.name, preset.name, "{model:?}");
                let mut curve = core.volume_adjustments;
                // The core's write rule refuses a non-zero band past the stored layout, and the release window
                // never sent the common table's invisible-band sentinel to the eight-band families.
                curve[stored..].fill(0);
                assert_eq!(
                    curve, preset.setting.volume_adjustments,
                    "{model:?} {}",
                    core.name
                );
            }
        }
        assert_eq!(
            39, tables,
            "the 39 models whose legacy registration has a factory table"
        );
        // The A3909's named table carries the same identifiers the legacy module names; the page shows
        // them, not a fallback.
        let a3909 = factory_presets(ModelDriver::A3909);
        assert_eq!(
            Some("SoundcoreSignature"),
            a3909.first().map(|preset| preset.name)
        );
        assert_eq!(
            Some("TrebleReducer"),
            a3909.last().map(|preset| preset.name)
        );
        assert_eq!(22, a3909.len());
    }

    /// The core's factory tables are the legacy registrations' own tables, entry for entry. This is the provenance
    /// of the copied data: a wrong curve or name fails here instead of reaching the release clients, and a model
    /// that was mapped to the wrong legacy table fails too.
    #[test]
    fn the_core_factory_tables_are_the_legacy_registrations() {
        use crate::devices::soundcore::{
            a3005, a3035, a3040, a3062, a3116, a3330, a3876, a3909, a3944, a3952,
            common::modules::equalizer::{
                EqualizerPreset, common_settings, common_settings_type_2,
            },
            d1101,
        };

        fn entries<const BANDS: usize, const MIN: i16, const MAX: i16, const DIGITS: u8>(
            presets: &[EqualizerPreset<BANDS, MIN, MAX, DIGITS>],
        ) -> Vec<(u16, &'static str, [i16; BANDS])> {
            presets
                .iter()
                .map(|preset| {
                    (
                        preset.id,
                        preset.name,
                        *preset.volume_adjustments.adjustments(),
                    )
                })
                .collect()
        }

        fn check(model: ModelDriver, legacy: Vec<(u16, &'static str, [i16; 10])>) {
            let core = openscl4_models::factory_presets(model).expect("a factory table");
            assert_eq!(legacy.len(), core.len(), "{model:?} entry count");
            for (index, ((id, name, curve), preset)) in legacy.iter().zip(core).enumerate() {
                assert_eq!(*id, preset.id, "{model:?} entry {index}");
                assert_eq!(*name, preset.name, "{model:?} entry {index}");
                assert_eq!(*curve, preset.volume_adjustments, "{model:?} {name}");
            }
        }

        let common = entries(&common_settings().presets);
        for model in [
            ModelDriver::A3004,
            ModelDriver::A3027,
            ModelDriver::A3028,
            ModelDriver::A3029,
            ModelDriver::A3030,
            ModelDriver::A3031,
            ModelDriver::A3033,
            ModelDriver::A3926,
            ModelDriver::A3930,
            ModelDriver::A3931,
            ModelDriver::A3933,
            ModelDriver::A3935,
            ModelDriver::A3939,
            ModelDriver::A3945,
            ModelDriver::A3951,
        ] {
            check(model, common.clone());
        }

        let type_2 = entries(&common_settings_type_2().presets);
        for model in [
            ModelDriver::A3388,
            ModelDriver::A3936,
            ModelDriver::A3947,
            ModelDriver::A3948,
            ModelDriver::A3953,
            ModelDriver::A3954,
            ModelDriver::A3955,
            ModelDriver::A3957,
            ModelDriver::A3959,
            ModelDriver::A3968,
            ModelDriver::D1202,
            ModelDriver::D1202C,
        ] {
            check(model, type_2.clone());
        }

        // The models whose registration names its own table, and the two model modules the core keeps.
        check(
            ModelDriver::A3005,
            entries(&a3005::equalizer_settings().presets),
        );
        check(
            ModelDriver::A3035,
            entries(&a3035::legacy_equalizer_settings().presets),
        );
        check(
            ModelDriver::A3040,
            entries(&a3040::legacy_equalizer_settings().presets),
        );
        check(
            ModelDriver::A3062,
            entries(&a3062::legacy_equalizer_settings().presets),
        );
        check(
            ModelDriver::A3330,
            entries(&a3330::equalizer_settings().presets),
        );
        check(
            ModelDriver::A3876,
            entries(&a3876::equalizer_settings().presets),
        );
        check(
            ModelDriver::A3944,
            entries(&a3944::equalizer_settings().presets),
        );
        check(
            ModelDriver::A3952,
            entries(&a3952::equalizer_settings().presets),
        );
        check(
            ModelDriver::D1101,
            entries(&d1101::equalizer_settings().presets),
        );
        // The A3116 legacy table is a nine-band whole-decibel scale with flat curves; the core keeps the shared
        // ten-band shape, so the measured first nine bands are compared and the tenth stays zero.
        let a3116_legacy = entries(&a3116::modules::equalizer::module_settings().presets);
        let a3116_core =
            openscl4_models::factory_presets(ModelDriver::A3116).expect("the six-entry table");
        assert_eq!(a3116_legacy.len(), a3116_core.len());
        for (index, ((id, name, curve), preset)) in a3116_legacy.iter().zip(a3116_core).enumerate()
        {
            assert_eq!(*id, preset.id, "A3116 entry {index}");
            assert_eq!(*name, preset.name, "A3116 entry {index}");
            let mut expected = [0; 10];
            expected[..curve.len()].copy_from_slice(curve);
            assert_eq!(expected, preset.volume_adjustments, "A3116 {name}");
        }
        // The A3949 registration starts from the type-2 table and only changes the custom-preset marker.
        check(ModelDriver::A3949, type_2);

        // The A3909 legacy table is the eight-band whole-decibel scale; the core keeps tenths of a decibel and the
        // same shared names, so the values are scaled before they are compared.
        let a3909_legacy = entries(&a3909::legacy_equalizer_settings().presets);
        let a3909_core =
            openscl4_models::factory_presets(ModelDriver::A3909).expect("the named A3909 table");
        assert_eq!(a3909_legacy.len(), a3909_core.len());
        for (index, ((id, name, curve), preset)) in a3909_legacy.iter().zip(a3909_core).enumerate()
        {
            assert_eq!(*id, preset.id, "A3909 entry {index}");
            assert_eq!(*name, preset.name, "A3909 entry {index}");
            let mut expected = [0; 10];
            for (band, gain) in curve.iter().enumerate() {
                expected[band] = gain * 10;
            }
            assert_eq!(expected, preset.volume_adjustments, "A3909 {name}");
        }

        assert!(
            openscl4_models::factory_presets(ModelDriver::D1301).is_none(),
            "the Sleep A30 registration has no factory table"
        );
    }

    /// The page's read-only rule is the core's own custom-curve rule: the shared helper must not drift from the core
    /// when a model's write capability or its custom marker changes.
    #[test]
    fn the_page_write_rule_matches_the_core_custom_curve_rule() {
        assert!(
            !custom_equalizer_curve_writable(ModelDriver::A3949),
            "the A3949 has no custom preset, so its curve stays read-only"
        );
        assert!(
            custom_equalizer_curve_writable(ModelDriver::A3116),
            "the Motion+ writes a user curve under its own marker"
        );
        assert!(
            custom_equalizer_curve_writable(ModelDriver::A3909),
            "the A3909 keeps its acknowledgement-only user curve"
        );
        // The models whose measured curve is the shared ten-band layout keep the user editor.
        for model in [
            ModelDriver::A3062,
            ModelDriver::A3931,
            ModelDriver::A3954,
            ModelDriver::D1202,
        ] {
            assert!(custom_equalizer_curve_writable(model), "{model:?}");
        }
        // Every model that writes an equalizer at all is decided by the core's own write rule; the A3949 alone is
        // refused a user curve because its legacy registration has no custom preset.
        for model in [
            ModelDriver::A3949,
            ModelDriver::A3116,
            ModelDriver::A3909,
            ModelDriver::A3062,
            ModelDriver::A3954,
            ModelDriver::A3931,
            ModelDriver::D1202,
        ] {
            let preset_id = if model == ModelDriver::A3116 {
                A3116_CUSTOM_PRESET_ID
            } else {
                LEGACY_CUSTOM_PRESET_ID
            };
            assert_eq!(
                model.equalizer_is_writable(EqualizerSetting {
                    preset_id,
                    volume_adjustments: [0; EQUALIZER_BANDS],
                }),
                custom_equalizer_curve_writable(model),
                "{model:?}"
            );
        }
    }
}
