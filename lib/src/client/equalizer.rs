//! Equalizer values and the profile file format, as android/app/src/main/java/com/oppzippy/openscq30/ui/sound/
//! EqualizerProfileTransfer.kt and SoundEqualizerPage.kt handle them.

use std::collections::HashSet;

use openscl4_models::{
    A3116_CUSTOM_PRESET_ID, DeviceState, EQUALIZER_BANDS, EqualizerSetting,
    LEGACY_CUSTOM_PRESET_ID, ModelDriver,
};

use crate::equalizer_profiles::{self, ProfileConstraints, ProfileValidationError};
use crate::i18n::fl;
use crate::settings::Equalizer;

pub use crate::equalizer_profiles::{TransferProfile, decibels, device_values, profiles_json};

/// The window's words for a factory preset the modular core's tables name.
///
/// The core keeps each factory preset as its stable identifier (`SoundcoreSignature`,
/// `BassBooster`, ...). The words live here as the shared client's own data, independent of
/// the legacy driver registrations, so a client that reads only the modular confirmed state
/// still shows the window's names after the old drivers are removed. `None` for an identifier
/// no client table names, which a client leaves untranslated instead of guessing.
pub fn factory_preset_label(name: &str) -> Option<String> {
    Some(match name {
        "SoundcoreSignature" => fl!("soundcore-signature"),
        "Acoustic" => fl!("acoustic"),
        "BassBooster" => fl!("bass-booster"),
        "BassReducer" => fl!("bass-reducer"),
        "Classical" => fl!("classical"),
        "Podcast" => fl!("podcast"),
        "Dance" => fl!("dance"),
        "Deep" => fl!("deep"),
        "Electronic" => fl!("electronic"),
        "Flat" => fl!("flat"),
        "HipHop" => fl!("hip-hop"),
        "Jazz" => fl!("jazz"),
        "Latin" => fl!("latin"),
        "Lounge" => fl!("lounge"),
        "Piano" => fl!("piano"),
        "Pop" => fl!("pop"),
        "RnB" => fl!("rnb"),
        "Rock" => fl!("rock"),
        "SmallSpeakers" => fl!("small-speakers"),
        "SpokenWord" => fl!("spoken-word"),
        "TrebleBooster" => fl!("treble-booster"),
        "TrebleReducer" => fl!("treble-reducer"),
        "BassUp" => fl!("bass-up"),
        "BassOff" => fl!("bass-off"),
        "Voice" => fl!("voice"),
        "Heavy" => fl!("heavy"),
        "Classic" => fl!("classic"),
        "Original" => fl!("original"),
        "Balanced" => fl!("balanced"),
        "VolumeBooster" => fl!("volume-booster"),
        _ => return None,
    })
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

/// Prefer the exact key, then a single older spelling with extra whitespace.
/// Only a new profile receives the trimmed spelling. Reject an ambiguous
/// alias even if one of the stored keys happens to have no padding.
pub fn profile_write_name<'a>(
    name: &'a str,
    stored: impl Iterator<Item = &'a str>,
) -> Option<&'a str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut matched = None;
    let mut ambiguous = false;
    for key in stored {
        if key == name {
            return Some(key);
        }
        if key.trim() == trimmed {
            ambiguous = matched.is_some();
            matched = Some(key);
        }
    }
    (!ambiguous).then_some(matched.unwrap_or(trimmed))
}

/// A file must be unambiguous even in a fresh library. A mixed document
/// with "A" and " A " cannot safely round-trip between clients.
fn distinct_names(profiles: &[TransferProfile]) -> bool {
    let mut seen = HashSet::new();
    !profiles.is_empty()
        && profiles.iter().all(|profile| {
            let name = profile.name.trim();
            !name.is_empty() && seen.insert(name)
        })
}

/// Validate the entire document before either client mutates its store.
/// Keep the original name until the write can resolve it against saved keys.
pub fn validated_import<'a>(
    profiles: &'a [TransferProfile],
    limits: &ProfileConstraints,
) -> Option<Vec<(&'a str, Vec<i16>)>> {
    if !distinct_names(profiles) {
        return None;
    }
    profiles
        .iter()
        .map(|profile| {
            let values = equalizer_profiles::validate_profile(profile, limits).ok()?;
            Some((profile.name.as_str(), values))
        })
        .collect()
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
/// An empty preview rejects files with blank, duplicate or ambiguous names as a whole.
pub fn preview_import(
    profiles: &[TransferProfile],
    existing_names: &[&str],
    equalizer: Option<&Equalizer>,
) -> Vec<ImportStatus> {
    if !distinct_names(profiles) {
        return Vec::new();
    }
    let constraints = equalizer.map(ProfileConstraints::from);
    let mut statuses = Vec::with_capacity(profiles.len());
    for profile in profiles {
        let Some(name) = profile_write_name(&profile.name, existing_names.iter().copied()) else {
            return Vec::new();
        };
        statuses.push(
            match constraints
                .as_ref()
                .map(|limits| equalizer_profiles::validate_profile(profile, limits))
            {
                Some(Err(ProfileValidationError::WrongBandCount { .. })) => {
                    ImportStatus::WrongBandCount
                }
                Some(Err(ProfileValidationError::OutOfRange { .. })) => ImportStatus::OutOfRange,
                _ if existing_names.contains(&name) => ImportStatus::Replaces,
                _ => ImportStatus::New,
            },
        );
    }
    statuses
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
        .filter(|(name, _)| {
            profile_write_name(name, custom_names.iter().copied())
                .is_some_and(|key| !custom_names.contains(&key))
        })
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
    fn both_clients_share_the_same_cyrillic_profile_document() {
        let reference = include_str!("../../tests/fixtures/profile_exchange.json").trim();
        let profiles = vec![
            profile("В дороге", &[-12.0, 0.0, 13.4, 0.0, 0.0, 0.0, 0.0, 0.0]),
            profile("Тихий", &FLAT),
        ];
        assert_eq!(reference, profiles_json(&profiles));
        assert_eq!(Some(profiles.clone()), parse_profiles(reference));
        assert_eq!(
            vec![ImportStatus::Replaces, ImportStatus::New],
            preview_import(&profiles, &["В дороге"], Some(&equalizer())),
        );
    }

    #[test]
    fn text_that_is_not_a_profiles_file_is_rejected() {
        assert_eq!(None, parse_profiles("hello"));
        assert_eq!(None, parse_profiles(r#"{"name": "not a list"}"#));
        assert_eq!(None, parse_profiles(r#"[{"name": "no values"}]"#));
    }

    #[test]
    fn a_unique_legacy_key_is_used_unless_an_exact_key_disambiguates_the_choice() {
        let resolve = |name| profile_write_name(name, [" Дом ", "Дом ", "Дом"].into_iter());
        assert_eq!(resolve("Дом"), Some("Дом"));
        assert_eq!(resolve(" Дом "), Some(" Дом "));
        assert_eq!(resolve("  Дом  "), None);
        assert_eq!(resolve(" В дороге "), Some("В дороге"));
        assert_eq!(resolve(" "), None);
        assert_eq!(
            profile_write_name("Дом", [" Дом "].into_iter()),
            Some(" Дом ")
        );
    }

    #[test]
    fn a_profile_file_requires_distinct_non_blank_names_after_trimming() {
        for invalid in ["", "  ", "\u{2003}", "Дом", "\tДом\u{a0}"] {
            let rows = [profile("Дом", &FLAT), profile(invalid, &FLAT)];
            assert!(preview_import(&rows, &[], None).is_empty(), "{invalid:?}");
        }
        let rows = [profile(" Дом ", &FLAT), profile("Д ом", &FLAT)];
        assert_eq!(
            preview_import(&rows, &["Дом"], None),
            [ImportStatus::Replaces, ImportStatus::New]
        );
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
        let legacy = vec![
            ("Old".to_string(), 1),
            ("Moved".to_string(), 2),
            (" Moved ".to_string(), 3),
            ("  ".to_string(), 4),
        ];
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
    /// only the confirmed state shows the same names as the release clients. The recorded reference names all 30
    /// distinct presets, and every one of them is checked entry for entry.
    #[test]
    fn every_factory_preset_the_core_tables_name_has_the_windows_words() {
        let reference = equalizer_reference();
        let labels = reference["labels"].as_object().expect("labels object");
        assert_eq!(
            30,
            labels.len(),
            "the reference records the client words for every preset"
        );
        let mut names = Vec::new();
        for model in openscl4_models::registry::DRIVERS {
            for preset in factory_presets(model) {
                names.push(preset.name);
            }
        }
        assert!(!names.is_empty());
        let mut distinct = std::collections::BTreeSet::new();
        for name in &names {
            distinct.insert(*name);
            let Some(recorded) = labels.get(*name).and_then(serde_json::Value::as_str) else {
                panic!("{name} recorded label");
            };
            let Some(client) = factory_preset_label(name) else {
                panic!("{name} client label");
            };
            assert_eq!(recorded, client, "{name} has the window's words");
        }
        assert_eq!(30, distinct.len(), "the core tables name 30 presets");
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
        let a3909_presets = factory_presets(ModelDriver::A3909);
        assert_eq!(
            Some("SoundcoreSignature"),
            a3909_presets.first().map(|preset| preset.name)
        );
        assert_eq!(
            Some("TrebleReducer"),
            a3909_presets.last().map(|preset| preset.name)
        );
        assert_eq!(22, a3909_presets.len());
    }

    fn equalizer_reference() -> serde_json::Value {
        serde_json::from_str(include_str!("fixtures/equalizer_reference.json"))
            .expect("the recorded equalizer reference is JSON")
    }

    fn reference_model(code: &str) -> ModelDriver {
        openscl4_models::registry::DRIVERS
            .iter()
            .copied()
            .find(|model| format!("{model:?}") == code)
            .unwrap_or_else(|| panic!("the reference names a known model: {code}"))
    }

    fn parse_preset_rows(rows: &serde_json::Value) -> Vec<(u16, String, [i16; EQUALIZER_BANDS])> {
        rows.as_array()
            .expect("preset rows")
            .iter()
            .map(|row| {
                let row = row.as_array().expect("preset row");
                let id = u16::try_from(row[0].as_u64().expect("preset id")).expect("u16 id");
                let name = row[1].as_str().expect("preset name").to_string();
                let curve: [i16; EQUALIZER_BANDS] = row[2]
                    .as_array()
                    .expect("curve array")
                    .iter()
                    .map(|gain| i16::try_from(gain.as_i64().expect("gain")).expect("i16 gain"))
                    .collect::<Vec<_>>()
                    .try_into()
                    .expect("the shared ten-band curve");
                (id, name, curve)
            })
            .collect()
    }

    fn reference_visible_bands(value: &serde_json::Value) -> Option<Vec<u16>> {
        value.as_array().map(|bands| {
            bands
                .iter()
                .map(|band| u16::try_from(band.as_u64().expect("band hz")).expect("u16 hz"))
                .collect()
        })
    }

    /// The recorded model mapping covers every driver, including the one with no factory table.
    #[test]
    fn the_core_factory_tables_are_the_recorded_reference() {
        let reference = equalizer_reference();
        let tables = reference["tables"].as_object().expect("tables object");
        let models = reference["models"].as_object().expect("models object");
        assert_eq!(
            openscl4_models::registry::DRIVERS.len(),
            models.len(),
            "the recorded reference names every registered model"
        );
        for (code, entry) in models {
            let model = reference_model(code);
            let stored = usize::try_from(entry["storedBands"].as_u64().expect("stored bands"))
                .expect("stored band count");
            assert_eq!(stored, model.equalizer_bands(), "{code} stored bands");
            let visible = reference_visible_bands(&entry["visibleBands"]);
            assert_eq!(
                visible.as_deref(),
                visible_equalizer_bands(stored),
                "{code} visible bands"
            );
            assert_eq!(
                entry["customCurveWritable"]
                    .as_bool()
                    .expect("writable flag"),
                custom_equalizer_curve_writable(model),
                "{code} custom curve writable"
            );
            if let Some(table) = entry["table"].as_str() {
                assert!(tables.contains_key(table), "{code} names a recorded table");
            } else {
                assert!(
                    openscl4_models::factory_presets(model).is_none(),
                    "{code} has no factory table"
                );
                assert!(
                    factory_presets(model).is_empty(),
                    "{code} shows no factory presets"
                );
            }
        }
        // The A3949 registration starts from the type-2 table and only changes the custom-preset marker.
        assert_eq!(models["A3949"]["table"], "commonType2");
        assert_eq!(models["A3949"]["customCurveWritable"], false);
        assert_eq!(models["D1301"]["table"], serde_json::Value::Null);
    }

    /// Compare the core with the fixed registrations audited at the revision in the fixture.
    /// Keep this evidence entry point for the CLI and Desktop parity matrix.
    #[test]
    fn the_core_factory_tables_are_the_legacy_registrations() {
        assert_factory_registrations(&equalizer_reference());
    }

    fn assert_factory_registrations(reference: &serde_json::Value) {
        let tables = reference["tables"].as_object().expect("tables object");
        let models = reference["models"].as_object().expect("models object");
        let mut used = std::collections::BTreeSet::new();
        for (code, entry) in models {
            let Some(table) = entry["table"].as_str() else {
                assert_eq!(code, "D1301", "only Sleep A30 has no factory presets");
                continue;
            };
            used.insert(table);
            let expected = parse_preset_rows(&tables[table]);
            let core = openscl4_models::factory_presets(reference_model(code))
                .unwrap_or_else(|| panic!("{code} has a factory table"));
            assert_eq!(expected.len(), core.len(), "{code} entry count");
            for (index, ((id, name, curve), preset)) in expected.iter().zip(core).enumerate() {
                assert_eq!(*id, preset.id, "{code} entry {index}");
                assert_eq!(name.as_str(), preset.name, "{code} entry {index}");
                assert_eq!(*curve, preset.volume_adjustments, "{code} {name} bands");
            }
        }
        assert_eq!(13, used.len(), "all recorded tables are exercised");
        assert_eq!(used.len(), tables.len(), "unused reference table");
    }

    #[test]
    #[should_panic(expected = "A3004 SoundcoreSignature bands")]
    fn rejects_a_changed_reference_band() {
        let mut reference = equalizer_reference();
        reference["tables"]["common"][0][2][0] = 10.into();
        assert_factory_registrations(&reference);
    }

    #[test]
    #[should_panic(expected = "A3909 entry count")]
    fn rejects_a_missing_reference_preset() {
        let mut reference = equalizer_reference();
        reference["tables"]["A3909"]
            .as_array_mut()
            .expect("A3909 rows")
            .remove(1);
        assert_factory_registrations(&reference);
    }

    /// The client's factory presets, labels, visible bands and write rule match the recorded reference for the
    /// standard table, the Motion+ (A3116), A3876, D1101, the A3949 restriction and the unchanged control models.
    #[test]
    fn the_page_factory_presets_match_the_recorded_client_reference() {
        let reference = equalizer_reference();
        let client = reference["client"].as_object().expect("client object");
        let labels = reference["labels"].as_object().expect("labels object");
        assert_eq!(
            30,
            labels.len(),
            "the reference records the client words for every preset"
        );
        for (name, label) in labels {
            assert_eq!(
                label.as_str(),
                factory_preset_label(name).as_deref(),
                "{name} label"
            );
        }
        assert_eq!(None, factory_preset_label("SomePresetNoDeviceUses"));

        // (model, user curve writable, number of factory presets).
        let required = [
            ("A3004", true, 22),
            ("A3116", true, 6),
            ("A3876", true, 22),
            ("D1101", true, 6),
            ("A3949", false, 22),
            ("A3954", true, 22),
            ("D1301", false, 0),
        ];
        assert_eq!(required.len(), client.len());
        for (code, writable, count) in required {
            let entry = client
                .get(code)
                .unwrap_or_else(|| panic!("the reference records {code}"));
            let model = reference_model(code);
            let stored = usize::try_from(entry["storedBands"].as_u64().expect("stored bands"))
                .expect("stored band count");
            assert_eq!(stored, model.equalizer_bands(), "{code} stored bands");
            let visible = reference_visible_bands(&entry["visibleBands"]);
            assert_eq!(
                visible.as_deref(),
                visible_equalizer_bands(stored),
                "{code} visible bands"
            );
            assert_eq!(
                writable,
                custom_equalizer_curve_writable(model),
                "{code} custom curve writable"
            );
            assert_eq!(
                entry["customCurveWritable"]
                    .as_bool()
                    .expect("writable flag"),
                writable,
                "{code} recorded writable flag"
            );
            let expected = parse_preset_rows(&entry["presets"]);
            assert_eq!(count, expected.len(), "{code} preset count");
            let actual = factory_presets(model);
            assert_eq!(expected.len(), actual.len(), "{code} preset count");
            for ((id, name, curve), preset) in expected.iter().zip(&actual) {
                assert_eq!(*id, preset.setting.preset_id, "{code} {name} identifier");
                assert_eq!(name.as_str(), preset.name, "{code} {name} name");
                assert_eq!(
                    *curve, preset.setting.volume_adjustments,
                    "{code} {name} curve"
                );
                let Some(recorded) = labels
                    .get(name.as_str())
                    .and_then(serde_json::Value::as_str)
                else {
                    panic!("{code} {name} recorded label");
                };
                let Some(client) = factory_preset_label(preset.name) else {
                    panic!("{code} {name} client label");
                };
                assert_eq!(recorded, client, "{code} {name} label");
            }
        }
        // The Motion+ presets rewrite the flat nine-band curve and pad the invisible tenth band.
        assert!(
            factory_presets(ModelDriver::A3116)
                .iter()
                .all(|preset| { preset.setting.volume_adjustments == [0; EQUALIZER_BANDS] }),
            "the Motion+ presets stay flat"
        );
        // The A3949 refuses a user curve because its registration has no custom preset; the control models keep it.
        assert!(!custom_equalizer_curve_writable(ModelDriver::A3949));
        assert!(custom_equalizer_curve_writable(ModelDriver::A3004));
        assert!(custom_equalizer_curve_writable(ModelDriver::A3954));
        assert!(factory_presets(ModelDriver::D1301).is_empty());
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
