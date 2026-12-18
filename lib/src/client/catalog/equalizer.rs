//! The equalizer and saved-profile helpers of the setting catalog.

use std::borrow::Cow;

use openscl4_models::{A3116_CUSTOM_PRESET_ID, DeviceState, EqualizerSetting, ModelDriver};
use openscq30_lib::client::equalizer::factory_preset_label;
use openscq30_lib::settings::{Equalizer, Select, Setting};

use super::{CUSTOM_PRESET_ID, CommandTranslationError, NINE_BAND_HZ, Readout};

/// The visible equalizer bands of the model, in hertz.
pub fn equalizer_bands(model: ModelDriver) -> Option<&'static [u16]> {
    // The stored curve carries the preset bands, while the user-facing setting
    // exposes the visible ones: eight on the common layout and nine on the
    // Motion+. The common table is shared with the desktop client; the Motion+
    // layout is this client's own.
    match model.equalizer_bands() {
        9 => Some(&NINE_BAND_HZ),
        stored => openscq30_lib::client::equalizer::visible_equalizer_bands(stored),
    }
}

/// The user-facing equalizer scale of the model: fraction digits, minimum and
/// maximum.
///
/// The A3116 legacy registration uses whole decibels from -6 to 6 and the A3909
/// legacy registration whole decibels from -12 to 12; the measured models expose
/// the shared tenths-of-a-decibel curve. Both whole-decibel scales convert their
/// tenths through [`user_curve`] and [`state_curve`], so the published range,
/// the validator and the command all describe the same step.
pub(super) fn equalizer_scale(model: ModelDriver) -> (i16, i16, i16) {
    match model {
        ModelDriver::A3116 => (0, -6, 6),
        ModelDriver::A3909 => (0, -12, 12),
        _ => (1, -120, 134),
    }
}

/// Converts the shared tenths-of-a-decibel curve to the model's legacy scale.
pub(super) fn user_curve(model: ModelDriver, gains: &[i16]) -> Vec<i16> {
    match model {
        ModelDriver::A3116 | ModelDriver::A3909 => gains.iter().map(|gain| gain / 10).collect(),
        _ => gains.to_vec(),
    }
}

/// Converts a curve in the model's legacy scale to the shared tenths-of-a-decibel
/// curve.
fn state_curve(model: ModelDriver, gains: &[i16]) -> Result<Vec<i16>, CommandTranslationError> {
    gains
        .iter()
        .map(|gain| match model {
            ModelDriver::A3116 | ModelDriver::A3909 => {
                gain.checked_mul(10).ok_or(CommandTranslationError)
            }
            _ => Ok(*gain),
        })
        .collect()
}

/// The custom-curve preset id the model writes, or `None` without a custom curve.
fn custom_preset_id(model: ModelDriver) -> Option<u16> {
    match model {
        // The A3949 registration has no custom preset.
        ModelDriver::A3949 => None,
        // The Motion+ presets are one byte, so its custom marker is `0x0f`.
        ModelDriver::A3116 => Some(A3116_CUSTOM_PRESET_ID),
        _ => Some(CUSTOM_PRESET_ID),
    }
}

/// Whether the model exposes saved equalizer profiles and their import/export.
pub fn local_profiles_available(state: &DeviceState) -> bool {
    state.model.capabilities().equalizer_write && state.equalizer.is_some()
}

/// The constraint list an imported profile document is validated against.
///
/// The tuple is the band count, the fraction digits and the legacy-scale minimum
/// and maximum the imported decibel values are scaled into.
pub fn profile_constraints(state: &DeviceState) -> Option<(usize, i16, i16, i16)> {
    let bands = equalizer_bands(state.model)?;
    let (fraction_digits, min, max) = equalizer_scale(state.model);
    Some((bands.len(), fraction_digits, min, max))
}

/// The visible curve of the confirmed equalizer, in the model's legacy scale.
pub fn visible_curve(state: &DeviceState) -> Option<Vec<i16>> {
    let equalizer = state.equalizer?;
    let bands = equalizer_bands(state.model)?;
    Some(user_curve(
        state.model,
        &equalizer.volume_adjustments[..bands.len()],
    ))
}

/// The values an exported profile document reports for the selected profiles.
pub(super) fn export_profiles_json(
    state: &DeviceState,
    profiles: &[(String, Vec<i16>)],
    selection: &[String],
) -> String {
    let (fraction_digits, _, _) = equalizer_scale(state.model);
    let transferred = profiles
        .iter()
        .filter(|(name, _)| selection.contains(name))
        .map(
            |(name, values)| openscq30_lib::equalizer_profiles::TransferProfile {
                name: name.clone(),
                volume_adjustments: openscq30_lib::equalizer_profiles::decibels(
                    values,
                    fraction_digits,
                ),
            },
        )
        .collect::<Vec<_>>();
    openscq30_lib::equalizer_profiles::profiles_json(&transferred)
}

/// The local profile selected when the reported curve matches a stored one.
fn current_custom_profile(state: &DeviceState, profiles: &[(String, Vec<i16>)]) -> Option<String> {
    let equalizer = state.equalizer?;
    if Some(equalizer.preset_id) != custom_preset_id(state.model) {
        return None;
    }
    let curve = visible_curve(state)?;
    profiles
        .iter()
        .find(|(_, stored)| normalized_profile_curve(stored, curve.len()) == curve)
        .map(|(name, _)| name.clone())
}

/// Normalizes a stored curve to the model's visible band count.
///
/// Old installations saved shorter or longer curves than the connected model
/// exposes. The legacy handler padded a short curve with zeros and truncated a
/// longer one to the visible bands instead of rejecting the profile, so a saved
/// profile keeps applying after the band layout of a model changes.
pub(super) fn normalized_profile_curve(stored: &[i16], bands: usize) -> Vec<i16> {
    let mut curve = stored.iter().copied().take(bands).collect::<Vec<_>>();
    curve.resize(bands, 0);
    curve
}

pub(super) fn custom_equalizer_profile_setting(
    state: &DeviceState,
    readout: &Readout,
) -> Option<Setting> {
    if !custom_profile_writable(state) {
        return None;
    }
    let profiles = readout.profiles.as_ref()?;
    let names = profiles
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    Some(Setting::ModifiableSelect {
        setting: Select {
            options: names
                .iter()
                .map(|name| Cow::Owned((*name).to_owned()))
                .collect(),
            localized_options: names.iter().map(|name| (*name).to_owned()).collect(),
        },
        value: current_custom_profile(state, profiles).map(Cow::Owned),
    })
}

/// Whether the model has a writable custom-marker curve.
fn custom_profile_writable(state: &DeviceState) -> bool {
    let Some(curve) = visible_curve(state) else {
        return false;
    };
    custom_curve_writable(state, &curve)
}

/// Whether the reported visible curve would be accepted as a custom write.
pub(super) fn custom_curve_writable(state: &DeviceState, visible: &[i16]) -> bool {
    custom_curve(state, visible).is_ok()
}

/// Builds the writable custom curve from the curve in the model's legacy scale.
pub(super) fn custom_curve(
    state: &DeviceState,
    visible: &[i16],
) -> Result<EqualizerSetting, CommandTranslationError> {
    let bands = equalizer_bands(state.model).ok_or(CommandTranslationError)?;
    if visible.len() != bands.len() {
        return Err(CommandTranslationError);
    }
    let mut volume_adjustments = [0i16; 10];
    volume_adjustments[..bands.len()].copy_from_slice(&state_curve(state.model, visible)?);
    let setting = EqualizerSetting {
        preset_id: custom_preset_id(state.model).ok_or(CommandTranslationError)?,
        volume_adjustments,
    };
    if state.model.equalizer_is_writable(setting) {
        Ok(setting)
    } else {
        Err(CommandTranslationError)
    }
}

/// The preset table the model exposes through `presetEqualizerProfile`.
///
/// The table comes from the shared client rule in `openscq30_lib::client::equalizer`, the same one the
/// desktop pilot's chips use: it reads the modular core's own factory table for the model, so the CLI
/// contract and the page cannot list different presets.
fn preset_table(model: ModelDriver) -> Option<Vec<(&'static str, EqualizerSetting)>> {
    let shared = openscq30_lib::client::equalizer::factory_presets(model);
    (!shared.is_empty()).then(|| {
        shared
            .into_iter()
            .map(|preset| (preset.name, preset.setting))
            .collect()
    })
}

pub(super) fn preset_equalizer_profile_setting(state: &DeviceState) -> Option<Setting> {
    let table = preset_table(state.model)?;
    let bands = equalizer_bands(state.model)?;
    let (fraction_digits, min, max) = equalizer_scale(state.model);
    let equalizer = state.equalizer?;
    let current = table
        .iter()
        .find(|(_, preset)| preset.preset_id == equalizer.preset_id)
        .map(|(name, _)| *name);
    let options = table.iter().map(|(name, _)| *name).collect::<Vec<_>>();
    let localized_options = options
        .iter()
        .map(|name| factory_preset_label(name).unwrap_or_else(|| (*name).to_owned()))
        .collect::<Vec<_>>();
    Some(Setting::PresetEqualizerProfileSelect {
        equalizer: Equalizer {
            band_hz: Cow::Borrowed(bands),
            fraction_digits,
            min,
            max,
        },
        select: Select {
            localized_options,
            options: options
                .iter()
                .map(|name| Cow::Owned((*name).to_owned()))
                .collect(),
        },
        presets: table
            .iter()
            .map(|(_, preset)| user_curve(state.model, &preset.volume_adjustments[..bands.len()]))
            .collect(),
        value: current.map(Cow::Borrowed),
    })
}

pub(super) fn preset_equalizer_profile(
    state: &DeviceState,
    name: &str,
) -> Option<EqualizerSetting> {
    preset_table(state.model)?
        .into_iter()
        .find(|(preset_name, _)| preset_name.eq_ignore_ascii_case(name))
        .map(|(_, preset)| preset)
}
