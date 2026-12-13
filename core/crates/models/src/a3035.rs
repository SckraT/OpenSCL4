//! Soundcore Space One (A3035) driver layout.
//!
//! The measured 95-byte state reports the multipoint flag in its settings
//! snapshot and the shared legacy `0B 01` container backs the peer list. The
//! per-peer connect (`0B 82`) and disconnect (`0B 81`) actions send the
//! addressed record's six address bytes without waiting for a response, as the
//! legacy shared state modifier does, so the session decides and confirms them
//! from fresh complete lists.

use crate::{
    AmbientSoundModeCycle, BatteryLevels, DeviceState, DoublePressConfiguration, EqualizerSetting,
    FirmwareVersion, LimitHighVolume, ModelDriver, ModelError, RedactedSerial, SettingsSnapshot,
    SoundMode, SoundModeControls, VolumeLimitRefreshRate, apply_drc, band_byte, band_gain,
    battery_percent, decode_flag,
};

/// Body length of the measured A3035 state response.
pub const STATE_LENGTH: usize = 95;
const BATTERY: usize = 0;
const FIRMWARE: std::ops::Range<usize> = 2..7;
const SERIAL: std::ops::Range<usize> = 7..23;
/// Body offsets of the preset id in the measured state layout.
pub const A3035_EQUALIZER_PRESET: std::ops::Range<usize> = 23..25;
/// Body offsets of the ten band gains in the measured state layout.
pub const A3035_EQUALIZER_BANDS: std::ops::Range<usize> = 25..35;
const HEAR_ID_VOLUME: std::ops::Range<usize> = 38..48;
const HEAR_ID_TIME: std::ops::Range<usize> = 48..52;
const HEAR_ID_TYPE: usize = 52;
const HEAR_ID_CUSTOM: std::ops::Range<usize> = 53..63;
const HEAR_ID_GENRE: usize = 63;
/// Body offset of the double-press button action.
pub const A3035_BUTTON_CONFIGURATION: usize = 67;
/// Body offset of the ambient sound mode cycle flags.
pub const A3035_SOUND_MODE_CYCLE: usize = 68;
/// Body offsets of the mode and its five controls in the measured layout.
pub const A3035_SOUND_MODE_FIELDS: std::ops::Range<usize> = 69..75;
/// Body offset of the auto play/pause flag.
pub const A3035_AUTO_PLAY_PAUSE: usize = 76;
/// Body offset of the LDAC flag.
pub const A3035_LDAC: usize = 81;
/// Body offset of the dual-connections enabled flag.
pub const A3035_DUAL_CONNECTIONS: usize = 82;
/// Body offsets of the auto power off flag and duration index.
pub const A3035_AUTO_POWER_OFF: std::ops::Range<usize> = 85..87;
/// Body offsets of the high-volume limiter fields.
pub const A3035_LIMIT_HIGH_VOLUME: std::ops::Range<usize> = 87..90;
/// Body offset of the ambient sound mode voice prompt flag.
pub const A3035_VOICE_PROMPT: usize = 90;
/// Body offset of the power-on battery notice flag.
pub const A3035_BATTERY_ALERT: usize = 91;

const BATTERY_SCALE: u8 = 5;
/// Number of equalizer bands carried by the family's curve.
pub const EQUALIZER_BAND_COUNT: usize = 10;
/// Length of the measured equalizer write body.
const EQUALIZER_WRITE_LENGTH: usize = 53;

pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the body has the exact measured state layout.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::A3035) {
        return Err(ModelError::UnknownModel);
    }
    let sound_mode_fields: [u8; 6] = body[A3035_SOUND_MODE_FIELDS]
        .try_into()
        .map_err(|_| ModelError::IncompleteState)?;
    let sound_mode = SoundMode::decode(sound_mode_fields[0])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    // The legacy structure reads the packed controls and clamps both values to 1–5.
    let packed = sound_mode_fields[1];
    let custom_noise_canceling = ((packed >> 4).clamp(1, 5)) << 4;
    let adaptive_noise_canceling = (packed & 0x0f).clamp(1, 5);
    let noise_canceling_mode = match sound_mode_fields[3] {
        0 | 1 => sound_mode_fields[3],
        _ => 0,
    };
    let wind_noise_reduction = u8::from(sound_mode_fields[4] == 1);
    let custom_transparency = sound_mode_fields[5].clamp(1, 5);
    let auto_power_off = crate::auto_power_off_fields(&body[A3035_AUTO_POWER_OFF]);
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3035,
        battery: BatteryLevels {
            device: battery_percent(body[BATTERY], BATTERY_SCALE, 0)?,
            left: None,
            right: None,
            case: None,
        },
        battery_charging: None,
        battery_charging_left: None,
        battery_charging_right: None,
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::A3035([
            custom_noise_canceling | adaptive_noise_canceling,
            noise_canceling_mode,
            wind_noise_reduction,
            custom_transparency,
        ])),
        equalizer: equalizer_setting(body),
        equalizer_left: equalizer_setting(body),
        equalizer_right: None,
        tws_connected: None,
        host_device: None,
        buttons: None,
        family_buttons: None,
        touch_tone: None,
        side_tone: None,
        gaming_mode: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: None,
        dual_connections: None,
        auto_power_off,
        case_features: None,
        spatial_audio: None,
        sound_leak_compensation: None,
        surround_sound: None,
        touch_lock: None,
        case_language: None,
        press_sensitivity: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        firmware_device: FirmwareVersion::parse(&body[FIRMWARE])?,
        firmware_left: None,
        firmware_right: None,
        firmware_case: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot {
            button_double_press: DoublePressConfiguration::decode(body[A3035_BUTTON_CONFIGURATION]),
            ambient_sound_mode_cycle: Some(AmbientSoundModeCycle::decode(
                body[A3035_SOUND_MODE_CYCLE],
            )),
            limit_high_volume: limit_high_volume(body),
            dual_connections: decode_flag(body[A3035_DUAL_CONNECTIONS]),
            ldac: decode_flag(body[A3035_LDAC]),
            auto_play_pause: decode_flag(body[A3035_AUTO_PLAY_PAUSE]),
            battery_alert: decode_flag(body[A3035_BATTERY_ALERT]),
            voice_prompt: decode_flag(body[A3035_VOICE_PROMPT]),
            low_battery_prompt: None,
            wearing_tone: None,
            ambient_sound_prompt: None,
            dolby_audio: None,
            ..SettingsSnapshot::default()
        },
        paired: None,
    })
}

/// Reads the ten-band curve. A band block that starts with the absent marker
/// reports no curve.
fn equalizer_setting(body: &[u8]) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3035_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; EQUALIZER_BAND_COUNT] = body.get(A3035_EQUALIZER_BANDS)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments: bands.map(band_gain),
    })
}

/// The value the measured packed block reports for one managed sound-mode field.
///
/// The measured controls are already decoded and clamped by [`decode_state`], so
/// the reported values are the ones the legacy structure would expose. A field
/// whose byte lies outside the model's legacy table reports nothing.
pub fn managed_value(controls: [u8; 4], field: crate::ManagedSoundModeField) -> Option<u8> {
    use crate::ManagedSoundModeField as Field;
    let [packed, noise_canceling_mode, wind, custom_transparency] = controls;
    match field {
        Field::ManualNoiseCanceling => Some((packed >> 4).clamp(1, 5)),
        Field::AdaptiveNoiseCancelingLevel => Some((packed & 0x0f).clamp(1, 5)),
        Field::ManualTransparency => Some(custom_transparency),
        Field::NoiseCancelingMode => (noise_canceling_mode <= 1).then_some(noise_canceling_mode),
        Field::WindNoiseSuppression => (wind <= 1).then_some(wind),
        Field::TransparencyMode
        | Field::MultiSceneNoiseCanceling
        | Field::RealTimeAdaptiveNoiseCanceling => None,
    }
}

/// Builds the measured sound-mode body with one managed field changed.
///
/// Every other field is echoed from the confirmed controls. A field the packed
/// block does not report, or a value outside the model's legacy range, is a
/// typed refusal before any frame.
pub fn managed_write(
    mode: SoundMode,
    controls: [u8; 4],
    field: crate::ManagedSoundModeField,
    value: u8,
) -> Result<[u8; 6], ModelError> {
    use crate::ManagedSoundModeField as Field;
    let [packed, noise_canceling_mode, wind, custom_transparency] = controls;
    let (packed, noise_canceling_mode, wind, custom_transparency) = match field {
        Field::ManualNoiseCanceling if (1..=5).contains(&value) => (
            (value << 4) | (packed & 0x0f),
            noise_canceling_mode,
            wind,
            custom_transparency,
        ),
        Field::ManualTransparency if (1..=5).contains(&value) => {
            (packed, noise_canceling_mode, wind, value)
        }
        Field::NoiseCancelingMode if value <= 1 => (packed, value, wind, custom_transparency),
        Field::WindNoiseSuppression if value <= 1 => {
            (packed, noise_canceling_mode, value, custom_transparency)
        }
        _ => return Err(ModelError::InvalidSoundModeWrite),
    };
    sound_mode_write(
        mode,
        [packed, noise_canceling_mode, wind, custom_transparency],
    )
}

fn limit_high_volume(body: &[u8]) -> Option<LimitHighVolume> {
    let [enabled, db_limit, refresh_rate]: [u8; 3] =
        body.get(A3035_LIMIT_HIGH_VOLUME)?.try_into().ok()?;
    Some(LimitHighVolume {
        enabled: decode_flag(enabled)?,
        db_limit,
        refresh_rate: VolumeLimitRefreshRate::decode(refresh_rate)?,
    })
}

/// Builds the six-byte sound-mode write from the latest measured controls.
pub fn sound_mode_write(mode: SoundMode, controls: [u8; 4]) -> Result<[u8; 6], ModelError> {
    let [
        packed,
        noise_canceling_mode @ 0..=1,
        wind @ 0..=1,
        custom_transparency @ 1..=5,
    ] = controls
    else {
        return Err(ModelError::InvalidSoundModeWrite);
    };
    if mode == SoundMode::AirplaneMode
        || !(1..=5).contains(&(packed >> 4))
        || !(1..=5).contains(&(packed & 0x0f))
    {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    Ok([
        mode.wire(),
        packed,
        mode.wire(),
        noise_canceling_mode,
        wind,
        custom_transparency,
    ])
}

/// Builds the measured equalizer write from a fresh state response.
///
/// The write carries the requested curve, echoes the state's hear-id fields with
/// hear-id disabled so the curve takes effect, and ends with the curve after the
/// model's dynamic range compression.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable() || !has_confirmed_layout(state) {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let genre = state[HEAR_ID_GENRE];
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    // The favorite music genre is a little-endian u16 in the write body.
    body.extend_from_slice(&[genre, 0]);
    body.extend(setting.volume_adjustments.map(band_byte));
    // The measured write disables hear id so the requested curve is in effect.
    body.extend_from_slice(&[0xff, 0xff]);
    body.push(0);
    body.extend_from_slice(&voice_prompt_bytes(&state[HEAR_ID_VOLUME]));
    body.extend_from_slice(&state[HEAR_ID_TIME]);
    body.push(mapped_hear_id_type(state[HEAR_ID_TYPE]));
    body.extend_from_slice(&voice_prompt_bytes(&state[HEAR_ID_CUSTOM]));
    body.extend(apply_drc(setting.volume_adjustments).map(band_byte));
    body.push(0);
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

/// Encodes an optional ten-byte hear-id block the way the legacy builder does:
/// the absent marker keeps nine `FF` bytes and a zero last byte.
fn voice_prompt_bytes(block: &[u8]) -> [u8; EQUALIZER_BAND_COUNT] {
    let mut bytes = [0xff; EQUALIZER_BAND_COUNT];
    if block.first() != Some(&0xff) {
        bytes.copy_from_slice(block);
    } else {
        bytes[EQUALIZER_BAND_COUNT - 1] = 0;
    }
    bytes
}

/// The legacy parser maps an unknown hear-id type to its default, `Initial`.
const fn mapped_hear_id_type(byte: u8) -> u8 {
    match byte {
        0..=2 => byte,
        _ => 0,
    }
}
