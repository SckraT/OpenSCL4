//! The equalizer page: the device's profiles, its bands on a chart, the saved profiles and moving them in and out.

use std::borrow::Cow;

use openscl4_models::{
    EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN, EqualizerSetting, ModelDriver,
};
use openscq30_lib::settings::{Equalizer, Setting, SettingId, Value};

use crate::{
    EqBand, EqLine, EqProfile, ImportItem, ModeOption,
    controller::DeviceSnapshot,
    curve,
    model::{
        equalizer::{
            ImportStatus, TransferProfile, device_values, format_equalizer_value, frequency,
            parse_profiles, preview_import,
        },
        legacy::LegacyEqualizerProfile,
    },
    overview,
};

/// The legacy marker for user-defined equalizer gains, shared with the core driver and the CLI contract.
///
/// The common legacy equalizer registrations report `custom_preset_id: 0xfefe` for a user-defined curve, and the
/// measured `03 87` write carries that id in front of the ten bands. The marker only builds the write of a custom
/// curve; availability stays with the model and the session. The value lives in the modular core once
/// (`openscl4_models::LEGACY_CUSTOM_PRESET_ID`) instead of a desktop-local literal.
pub use openscl4_models::LEGACY_CUSTOM_PRESET_ID as CUSTOM_PRESET_ID;

/// The equalizer metadata of a modular session's confirmed curve, in tenths of a decibel.
///
/// The release page's [`Equalizer`] comes from the legacy device object; the modular snapshot reports the curve and
/// the model only, so the visible frequencies, the fraction digits and the range are rebuilt here from the core's
/// own band rule and gain constants. The visible band table is the shared
/// [`openscq30_lib::client::equalizer::visible_equalizer_bands`] rule the CLI setting contract exposes as well, so the
/// two clients cannot drift apart. `None` means the model's curve has no visible layout in this client (currently only
/// the A3116's whole-decibel legacy scale), so the page has nothing to show.
pub fn core_equalizer(model: ModelDriver) -> Option<Equalizer> {
    let band_hz: &'static [u16] =
        openscq30_lib::client::equalizer::visible_equalizer_bands(model.equalizer_bands())?;
    // Only the A3116 uses whole decibels and another range in the legacy registration; its nine-band stored curve is
    // already refused by the shared band rule above. The measured layouts share the core's tenths of a decibel and
    // its measured bounds.
    Some(Equalizer {
        band_hz: Cow::Borrowed(band_hz),
        fraction_digits: 1,
        min: EQUALIZER_MIN_GAIN,
        max: EQUALIZER_MAX_GAIN,
    })
}

/// The visible gains of a stored curve: the first as many values as the equalizer shows.
pub fn visible_values(curve: &EqualizerSetting, equalizer: &Equalizer) -> Vec<i16> {
    curve
        .volume_adjustments
        .iter()
        .copied()
        .take(equalizer.band_hz.len())
        .collect()
}

/// A custom curve of the given visible gains, padded with flat stored bands the device does not show.
pub fn custom_curve(gains: &[i16]) -> EqualizerSetting {
    let mut volume_adjustments = [0; EQUALIZER_BANDS];
    for (band, gain) in volume_adjustments.iter_mut().zip(gains) {
        *band = *gain;
    }
    EqualizerSetting {
        preset_id: CUSTOM_PRESET_ID,
        volume_adjustments,
    }
}

/// How many of the device's profiles show before "All profiles".
pub const SHOWN_PRESETS: usize = 8;

/// Whether the profile at `index` is listed on a page that is collapsed: the first few do, and the one in effect does
/// wherever it is. The release page and the closed pilot's factory chips read the same rule, so both show the same cut.
pub fn preset_shown(index: usize, expanded: bool, is_current: bool) -> bool {
    expanded || index < SHOWN_PRESETS || is_current
}

/// The chart's path commands are in a box of this size; the window stretches it to the chart.
const CHART_WIDTH: f32 = 600.0;
const CHART_HEIGHT: f32 = 200.0;
/// The part of the chart's height above the highest and below the lowest value, so the points are not cut off.
const CHART_MARGIN: f32 = 0.06;

/// Numbers as the language writes them: a comma for Russian, and a real minus sign.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Numbers {
    pub comma: bool,
}

impl Numbers {
    fn decimal(self, text: &str) -> String {
        if self.comma {
            text.replace('.', ",")
        } else {
            text.to_string()
        }
    }

    /// A value in decibels with all its fraction digits and a sign: "+13,4", "0,0", "−12,0".
    pub fn signed(self, value: i16, fraction_digits: i16) -> String {
        let digits = usize::try_from(fraction_digits).unwrap_or(0);
        let decibels = f64::from(value) / 10f64.powi(i32::from(fraction_digits));
        let text = format!("{:.digits$}", decibels.abs());
        let sign = match value.signum() {
            1 => "+",
            -1 => "\u{2212}",
            _ => "",
        };
        format!("{sign}{}", self.decimal(&text))
    }

    /// A value as the number field shows it: "13,4", "-1,5", "0".
    pub fn field(self, value: i16, fraction_digits: i16) -> String {
        self.decimal(&format_equalizer_value(value, fraction_digits))
    }
}

/// The device's equalizer with its values and whether it can be changed.
pub fn equalizer(snapshot: &DeviceSnapshot) -> Option<(&Equalizer, &[i16], bool)> {
    match snapshot.settings.get(&SettingId::VolumeAdjustments) {
        Some(Setting::Equalizer {
            setting,
            value,
            read_only,
        }) => Some((setting, value, *read_only)),
        _ => None,
    }
}

/// The values the page shows: the ones being dragged, or else the device's.
pub fn shown_values<'a>(snapshot: &'a DeviceSnapshot, draft: Option<&'a [i16]>) -> &'a [i16] {
    draft
        .or_else(|| equalizer(snapshot).map(|(_, values, _)| values))
        .unwrap_or_default()
}

/// The device's own profiles as chips, with the one in effect. Collapsed, only the first few show, and the one in
/// effect if it is further down.
pub fn presets(snapshot: &DeviceSnapshot, expanded: bool) -> (Vec<ModeOption>, String, usize) {
    let (select, value) = match snapshot.settings.get(&SettingId::PresetEqualizerProfile) {
        Some(
            Setting::PresetEqualizerProfileSelect { select, value, .. }
            | Setting::OptionalSelect {
                setting: select,
                value,
            },
        ) => (select, value.clone()),
        Some(Setting::Select { setting, value }) => (setting, Some(value.clone())),
        _ => return (Vec::new(), String::new(), 0),
    };
    let value = value.map(Cow::into_owned).unwrap_or_default();
    let options: Vec<ModeOption> = select
        .options
        .iter()
        .zip(&select.localized_options)
        .enumerate()
        .filter(|(index, (option, _))| preset_shown(*index, expanded, **option == value))
        .map(|(_, (option, label))| ModeOption {
            value: option.to_string().into(),
            label: label.clone().into(),
        })
        .collect();
    (options, value, select.options.len())
}

/// What choosing one of the device's profiles sends.
pub fn preset_value(snapshot: &DeviceSnapshot, value: &str) -> Option<Value> {
    let value = Cow::Owned(value.to_string());
    match snapshot.settings.get(&SettingId::PresetEqualizerProfile)? {
        Setting::Select { .. } => Some(Value::String(value)),
        _ => Some(Value::OptionalString(Some(value))),
    }
}

/// Each band's frequency and value, as the fields under the chart show them.
pub fn bands(equalizer: &Equalizer, values: &[i16], numbers: Numbers) -> Vec<EqBand> {
    equalizer
        .band_hz
        .iter()
        .zip(values)
        .map(|(hz, value)| band(*hz, *value, equalizer.fraction_digits, numbers))
        .collect()
}

pub fn band(hz: u16, value: i16, fraction_digits: i16, numbers: Numbers) -> EqBand {
    let (frequency, khz) = frequency(hz);
    EqBand {
        frequency: numbers.decimal(&frequency).into(),
        khz,
        value: i32::from(value),
        text: numbers.field(value, fraction_digits).into(),
    }
}

/// The chart's guides: the highest and lowest values, half of each, and zero.
pub fn lines(equalizer: &Equalizer, numbers: Numbers) -> Vec<EqLine> {
    let unit = 10f64.powi(i32::from(equalizer.fraction_digits));
    let half = |v: i16| ((f64::from(v) / 2.0 / unit).round() * unit) as i16;
    let mut values = vec![
        equalizer.max,
        half(equalizer.max),
        0,
        half(equalizer.min),
        equalizer.min,
    ];
    values.dedup();
    values
        .into_iter()
        .filter(|v| (equalizer.min..=equalizer.max).contains(v))
        .map(|value| EqLine {
            value: i32::from(value),
            label: numbers.signed(value, equalizer.fraction_digits).into(),
        })
        .collect()
}

/// Where the chart's drawn region starts and ends, as the free width on each side of it, as a fraction of the chart.
///
/// The bands sit at the middle of equal columns, so the first and last band centres are one half-column from the
/// chart's edges. The fill, the curve, the grid and the guides all end there: the card keeps the same free width on
/// both sides and no grid line runs past the curve to the right edge (#344). The window insets the guides by this
/// value (`AppState.eq-chart-inset`), so the two cannot disagree about where the plot stops. No band and a single
/// band both have no drawn width, so they report the middle.
pub fn chart_inset(count: usize) -> f32 {
    0.5 / count.max(1) as f32
}

/// Where a band's point is on the chart, as fractions of its width and height. The window places the points, the
/// sliders and the fields the same way.
fn point(index: usize, count: usize, value: i16, min: i16, max: i16) -> (f32, f32) {
    let x = (index as f32 + 0.5) / count.max(1) as f32;
    let fraction = f32::from(value.clamp(min, max) - min) / f32::from((max - min).max(1));
    let y = CHART_MARGIN + (1.0 - fraction) * (1.0 - 2.0 * CHART_MARGIN);
    (x, y)
}

/// The curve through the bands, and the area under it, as path commands for the chart. The curve starts and ends on
/// the outer bands' centres, and the fill closes the same region at its own bottom corners, so the card's free width
/// on each side is one half-column and the grid can not run past the drawn curve (#344).
pub fn chart(values: &[i16], min: i16, max: i16) -> (String, String) {
    if values.is_empty() || max <= min {
        return (String::new(), String::new());
    }
    let points: Vec<(f32, f32)> = (0..values.len())
        .map(|i| {
            let (x, y) = point(i, values.len(), values[i], min, max);
            (x * CHART_WIDTH, y * CHART_HEIGHT)
        })
        .collect();
    let line = curve::smooth_path(&points);
    let inset = chart_inset(values.len());
    let first = inset * CHART_WIDTH;
    let last = CHART_WIDTH - first;
    // The fill walks the same segments as the line, so its top edge can not drift from the stroke, but it starts and
    // ends at its own bottom corners: a contour that starts on the curve puts its first and closing edges on the
    // stroke, which a renderer draws as a gap between the fill and the line wherever the curve runs flat.
    let area = format!(
        "M {first:.1} {CHART_HEIGHT:.1} L {first:.1} {:.1}{} L {last:.1} {CHART_HEIGHT:.1} Z",
        points[0].1,
        curve::smooth_segments(&points),
    );
    (line, area)
}

/// A profile's curve drawn small beside its name. It fits the curve around 0 dB with at least ±2 dB, since across the
/// device's whole range most profiles would look flat.
pub fn mini_curve(values: &[i16], equalizer: &Equalizer) -> String {
    if values.len() < 2 || equalizer.min >= equalizer.max {
        return String::new();
    }
    let clamped: Vec<i16> = values
        .iter()
        .map(|v| (*v).clamp(equalizer.min, equalizer.max))
        .collect();
    let minimum_span = (2.0 * 10f64.powi(i32::from(equalizer.fraction_digits))) as i16;
    let span = clamped
        .iter()
        .map(|v| v.saturating_abs())
        .max()
        .unwrap_or(0)
        .max(minimum_span);
    overview::curve(&clamped, -span, span, 600.0, 100.0)
}

/// The names of the saved profiles, in the device's order.
pub fn saved_names(snapshot: &DeviceSnapshot) -> Vec<String> {
    match snapshot.settings.get(&SettingId::CustomEqualizerProfile) {
        Some(Setting::ModifiableSelect { setting, .. }) => {
            setting.options.iter().map(ToString::to_string).collect()
        }
        _ => Vec::new(),
    }
}

/// The saved profiles with their values. The library only gives the values of the profiles selected for export, so
/// the app keeps all of them selected there (see `export_selection`) and picks what to export itself.
pub fn saved_profiles(snapshot: &DeviceSnapshot) -> Vec<TransferProfile> {
    let exported = match snapshot
        .settings
        .get(&SettingId::ExportCustomEqualizerProfilesOutput)
    {
        Some(Setting::Information { value, .. }) => parse_profiles(value).unwrap_or_default(),
        _ => Vec::new(),
    };
    saved_names(snapshot)
        .into_iter()
        .map(|name| {
            exported
                .iter()
                .find(|p| p.name == name)
                .cloned()
                .unwrap_or(TransferProfile {
                    name,
                    volume_adjustments: Vec::new(),
                })
        })
        .collect()
}

/// What selects every saved profile for export, when some are not.
pub fn export_selection(snapshot: &DeviceSnapshot) -> Option<(SettingId, Value)> {
    let Some(Setting::MultiSelect { setting, values }) = snapshot
        .settings
        .get(&SettingId::ExportCustomEqualizerProfiles)
    else {
        return None;
    };
    let all_selected = setting.options.iter().all(|o| values.contains(o));
    (!all_selected).then(|| {
        (
            SettingId::ExportCustomEqualizerProfiles,
            Value::StringVec(setting.options.clone()),
        )
    })
}

/// The saved profile in effect: the device plays none of its own profiles and its values are the saved ones.
fn profile_in_effect(snapshot: &DeviceSnapshot) -> Option<String> {
    let preset_chosen = matches!(
        snapshot.settings.get(&SettingId::PresetEqualizerProfile),
        Some(
            Setting::PresetEqualizerProfileSelect { value: Some(_), .. }
                | Setting::OptionalSelect { value: Some(_), .. }
        )
    );
    match snapshot.settings.get(&SettingId::CustomEqualizerProfile) {
        Some(Setting::ModifiableSelect {
            value: Some(value), ..
        }) if !preset_chosen => Some(value.to_string()),
        _ => None,
    }
}

pub fn profiles(
    snapshot: &DeviceSnapshot,
    saved: &[TransferProfile],
    unchecked: &[String],
) -> Vec<EqProfile> {
    let in_effect = profile_in_effect(snapshot);
    let equalizer = equalizer(snapshot).map(|(eq, _, _)| eq);
    saved
        .iter()
        .map(|profile| {
            let values = equalizer.map(|eq| device_values(profile, eq.fraction_digits));
            EqProfile {
                name: profile.name.clone().into(),
                curve: match (equalizer, &values) {
                    (Some(eq), Some(values)) => mini_curve(values, eq).into(),
                    _ => Default::default(),
                },
                bands: profile.volume_adjustments.len() as i32,
                in_effect: in_effect.as_deref() == Some(profile.name.as_str()),
                export: !unchecked.contains(&profile.name),
            }
        })
        .collect()
}

/// The saved profile a new one of this name replaces, ignoring case as the mockup does.
pub fn existing_name<'a>(names: &'a [String], name: &str) -> Option<&'a str> {
    let name = name.to_lowercase();
    names
        .iter()
        .find(|n| n.to_lowercase() == name)
        .map(String::as_str)
}

/// The old profiles this device can take: not moved yet, and with as many bands as it has, since the library turns
/// down values for another number of bands.
pub fn movable_legacy<'a>(
    legacy: &'a [(String, LegacyEqualizerProfile)],
    snapshot: &DeviceSnapshot,
) -> Vec<&'a (String, LegacyEqualizerProfile)> {
    let Some((eq, _, _)) = equalizer(snapshot) else {
        return Vec::new();
    };
    if !snapshot
        .settings
        .contains_key(&SettingId::CustomEqualizerProfile)
    {
        return Vec::new();
    }
    let names = saved_names(snapshot);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    crate::model::equalizer::unmigrated(legacy, &names)
        .into_iter()
        .filter(|(_, profile)| profile.volume_offsets.len() == eq.band_hz.len())
        .collect()
}

/// The old profiles to move, drawn on this device's equalizer.
pub fn legacy_items(
    legacy: &[(String, LegacyEqualizerProfile)],
    snapshot: &DeviceSnapshot,
) -> Vec<EqProfile> {
    let Some((eq, _, _)) = equalizer(snapshot) else {
        return Vec::new();
    };
    movable_legacy(legacy, snapshot)
        .into_iter()
        .map(|(name, profile)| EqProfile {
            name: name.clone().into(),
            curve: mini_curve(&profile.volume_offsets, eq).into(),
            bands: profile.volume_offsets.len() as i32,
            in_effect: false,
            export: false,
        })
        .collect()
}

/// What importing the text would do with each profile; None when it is not a profiles file.
pub fn import_items(text: &str, snapshot: &DeviceSnapshot) -> Option<Vec<ImportItem>> {
    let profiles = parse_profiles(text)?;
    let names = saved_names(snapshot);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let equalizer = equalizer(snapshot).map(|(eq, _, _)| eq);
    let statuses = preview_import(&profiles, &names, equalizer);
    Some(
        profiles
            .iter()
            .zip(statuses)
            .map(|(profile, status)| ImportItem {
                name: profile.name.clone().into(),
                curve: equalizer
                    .filter(|_| status.is_valid())
                    .map(|eq| mini_curve(&device_values(profile, eq.fraction_digits), eq))
                    .unwrap_or_default()
                    .into(),
                status: match status {
                    ImportStatus::New => 0,
                    ImportStatus::Replaces => 1,
                    ImportStatus::WrongBandCount => 2,
                    ImportStatus::OutOfRange => 3,
                },
                bands: profile.volume_adjustments.len() as i32,
            })
            .collect(),
    )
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

    #[test]
    fn numbers_follow_the_language() {
        let ru = Numbers { comma: true };
        let en = Numbers::default();
        assert_eq!("+13,4", ru.signed(134, 1));
        assert_eq!("\u{2212}12.0", en.signed(-120, 1));
        assert_eq!("0.0", en.signed(0, 1));
        assert_eq!("-1,5", ru.field(-15, 1));
        assert_eq!("0", ru.field(0, 1));
        let band = band(1600, 25, 1, ru);
        assert_eq!(
            ("1,6", true, "2,5"),
            (band.frequency.as_str(), band.khz, band.text.as_str())
        );
    }

    #[test]
    fn the_guides_are_the_ends_their_halves_and_zero() {
        let values: Vec<i32> = lines(&equalizer(), Numbers::default())
            .iter()
            .map(|l| l.value)
            .collect();
        assert_eq!(vec![134, 70, 0, -60, -120], values);
    }

    #[test]
    fn the_chart_puts_each_band_over_its_column() {
        let (line, area) = chart(&[-120, 134], -120, 134);
        // two columns: their middles are at a quarter and three quarters of the width
        assert!(line.starts_with("M 150.0 188.0"), "{line}");
        assert!(line.ends_with("450.0 12.0"), "{line}");
        // the fill closes between its own corners, and its top edge is the walk the line is drawn along
        assert!(area.starts_with("M 150.0 200.0 L 150.0"), "{area}");
        assert!(area.ends_with("L 450.0 200.0 Z"), "{area}");
        assert!(area.contains(&line[2..]), "{area}");
        assert_eq!((String::new(), String::new()), chart(&[], -6, 6));
    }

    /// Every coordinate of a chart path in order: the move, the segments and the closing line.
    fn path_numbers(path: &str) -> Vec<f32> {
        path.split(|c: char| matches!(c, 'M' | 'C' | 'L' | 'Z') || c.is_whitespace())
            .filter(|part| !part.is_empty())
            .map(|part| part.parse().expect("a chart path number"))
            .collect()
    }

    /// The left and right edges of a chart path. The line starts with its move and ends on the last band; the area
    /// starts at its bottom-left corner and closes on its bottom-right one, so the first and last horizontal
    /// coordinates are the drawn region's own edges.
    fn x_bounds(path: &str) -> (f32, f32) {
        let numbers = path_numbers(path);
        (numbers[0], numbers[numbers.len() - 2])
    }

    #[test]
    fn the_drawn_region_starts_and_ends_on_the_outer_bands() {
        // #344: the fill, the curve, the grid and the guides share one drawn region. It runs from the first band's
        // centre to the last one's, so the card keeps exactly one half-column free on each side - the defect was the
        // grid and the guides continuing to the right edge after the fill had already ended. The box is stretched to
        // the window, so these are fractions of its width and the margins stay equal at 100, 110 and 125 %.
        for count in [8usize, 10] {
            let expected = CHART_WIDTH / (2.0 * count as f32);
            let inset = chart_inset(count);
            assert_eq!(0.5 / count as f32, inset, "the plot's own margin");
            let left = inset * CHART_WIDTH;
            let right = CHART_WIDTH - left;
            assert!(
                (left - expected).abs() < 0.001,
                "{count} bands: the plot starts one half-column in ({left} vs {expected})"
            );
            assert!(
                (right - (CHART_WIDTH - expected)).abs() < 0.001,
                "{count} bands: the plot ends one half-column before the edge ({right})"
            );
            let values = vec![0i16; count];
            let (line, area) = chart(&values, -120, 134);
            for path in [&line, &area] {
                let (first, last) = x_bounds(path);
                assert!(
                    (first - left).abs() < 0.05,
                    "{count} bands: the path starts on the first band's centre ({first} vs {left}): {path}"
                );
                assert!(
                    (last - right).abs() < 0.05,
                    "{count} bands: the path ends on the last band's centre ({last} vs {right}): {path}"
                );
            }
        }
        // A single band has no width to draw and no bands draw nothing; both keep the plot in the middle.
        assert_eq!(0.5, chart_inset(1));
        assert_eq!(0.5, chart_inset(0));
        assert_eq!((String::new(), String::new()), chart(&[], -120, 134));
    }

    #[test]
    fn a_flat_run_leaves_the_fill_closed_under_the_line() {
        // Both first bands at zero, which is where the area under the curve used to be drawn without one.
        let values = [0, 0, -20, -20, -20, 0, 30, 50];
        let (line, area) = chart(&values, -120, 134);
        let zero = line[2..].split(' ').nth(1).expect("the first y");
        // The first segment is straight across, at the height of the two bands.
        assert!(
            area.contains(&format!("L 37.5 {zero} C 62.5 {zero} 87.5 {zero}")),
            "{area}"
        );
        // An area of its own: it starts at the bottom left and comes back along the bottom, so no edge of it is the
        // stroke of a flat run.
        assert!(
            area.starts_with(&format!("M 37.5 200.0 L 37.5 {zero}")),
            "{area}"
        );
        assert!(area.ends_with("L 562.5 200.0 Z"), "{area}");
    }

    #[test]
    fn a_chart_of_zeros_is_still_a_band_under_the_line() {
        let values: [i16; 8] = [0; 8];
        let (line, area) = chart(&values, -120, 134);
        let zero = line[2..].split(' ').nth(1).expect("the first y");
        assert!(
            area.starts_with(&format!("M 37.5 200.0 L 37.5 {zero}")),
            "{area}"
        );
        assert!(area.ends_with("L 562.5 200.0 Z"), "{area}");
        assert!(area.contains(&line[2..]), "{area}");
    }

    #[test]
    fn small_curves_keep_at_least_two_decibels_each_way() {
        let flat_ish = mini_curve(&[0, 10, 0, 0, 0, 0, 0, 0], &equalizer());
        let steep = mini_curve(&[0, 100, 0, 0, 0, 0, 0, 0], &equalizer());
        // 1 dB of 2 dB reaches a quarter of the height above the middle; 10 dB of 10 dB reaches the top
        assert!(flat_ish.contains(" 27.0 "), "{flat_ish}");
        assert!(steep.contains(" 4.0 "), "{steep}");
        assert_eq!("", mini_curve(&[0], &equalizer()));
    }

    #[test]
    fn a_new_name_replaces_a_saved_one_whatever_its_case() {
        let names = vec!["Evening".to_string()];
        assert_eq!(Some("Evening"), existing_name(&names, "evening"));
        assert_eq!(None, existing_name(&names, "Morning"));
    }

    #[test]
    fn the_modular_core_uses_the_visible_measured_bands() {
        // The stored curve has the legacy family's ten bands; the page shows the measured eight of them from the
        // shared table both clients use.
        let equalizer =
            core_equalizer(ModelDriver::A3954).expect("the Liberty 4 Pro has a visible curve");
        assert_eq!(
            openscq30_lib::client::equalizer::visible_equalizer_bands(10)
                .expect("the common curve"),
            equalizer.band_hz.as_ref()
        );
        assert_eq!(
            (-120, 134, 1),
            (equalizer.min, equalizer.max, equalizer.fraction_digits)
        );
        // The Motion+ (A3116) is the only nine-band registration, and its whole-decibel legacy scale is refused by
        // the shared band rule: a nine-band model has no visible curve here rather than a Motion+ frequency table.
        let motion = core_equalizer(ModelDriver::A3116);
        assert_eq!(
            None, motion,
            "the whole-decibel legacy scale is not rebuilt here"
        );
        assert!(core_equalizer(ModelDriver::A3953).is_some());
        let mut curve = EqualizerSetting {
            preset_id: CUSTOM_PRESET_ID,
            volume_adjustments: [10; EQUALIZER_BANDS],
        };
        curve.volume_adjustments[9] = -120;
        assert_eq!(
            vec![10; equalizer.band_hz.len()],
            visible_values(&curve, &equalizer)
        );
    }

    #[test]
    fn a_custom_curve_is_padded_to_the_stored_band_count() {
        let curve = custom_curve(&[10, -20]);
        assert_eq!(CUSTOM_PRESET_ID, curve.preset_id);
        assert_eq!(10, curve.volume_adjustments.len());
        assert_eq!(&[10, -20], &curve.volume_adjustments[..2]);
        assert!(curve.volume_adjustments[2..].iter().all(|gain| *gain == 0));
    }
}
