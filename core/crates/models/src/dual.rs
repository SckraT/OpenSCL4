//! Shared decoding for dual-battery models that keep the serial at body offset 16.
//!
//! A3936, A3952 and A3968 share the legacy layout: TWS status, two battery
//! levels and charging flags, a dual firmware version, the serial, an equalizer
//! configuration, a 16-byte hear-id block and a six-byte sound-mode block. The
//! fields this module reads are the ones whose offsets the legacy parsers fix;
//! every offset lives in the model's [`DualLayout`].

use std::ops::Range;

use crate::{
    AUTO_POWER_OFF_DURATION_COUNT, AmbientSoundModeCycle, AmbientSoundModeCycleState, AutoPowerOff,
    BatteryLevels, DeviceState, DualButton, DualButtonConfiguration, EQUALIZER_BANDS,
    EqualizerSetting, FirmwareVersion, HostDevice, ModelDriver, ModelError, SettingsSnapshot,
    SoundMode, SoundModeControls, TwsStatus, battery_percent,
};

/// Serial offset shared by the dual-battery state layouts.
pub const SERIAL: Range<usize> = 16..32;
/// Length of the six-byte sound-mode block these models write as a whole.
pub const SOUND_MODE_BLOCK: usize = 6;
/// Length of a firmware version string on the wire.
const FIRMWARE_LENGTH: usize = 5;
/// Length of the hear-id block of the shared state layout.
const HEAR_ID_BLOCK: usize = 48;
/// The two hear-id curves inside the block.
const HEAR_ID_VOLUME: Range<usize> = 1..21;
/// The hear-id measurement time inside the block.
const HEAR_ID_TIME: Range<usize> = 21..25;
/// The hear-id type byte inside the block.
const HEAR_ID_TYPE: usize = 25;
/// The two hear-id custom curves inside the block.
const HEAR_ID_CUSTOM: Range<usize> = 26..46;
/// The favourite music genre inside the block.
const HEAR_ID_GENRE: Range<usize> = 46..48;
/// Length of the equalizer write body the legacy builder produces.
const EQUALIZER_WRITE_LENGTH: usize = 92;
/// The largest band byte a present curve can carry.
const MAX_BAND_BYTE: u8 = (crate::EQUALIZER_MAX_GAIN - crate::EQUALIZER_MIN_GAIN) as u8;

/// Where a dual-battery model keeps each field in its state body.
pub struct DualLayout {
    /// Shortest confirmed body: the length the legacy serializer writes.
    pub state_length: usize,
    /// Bodies whose layout is confirmed, including recorded trailing data.
    pub confirmed_lengths: &'static [usize],
    /// First battery level byte; the second earbud follows it.
    pub battery: usize,
    /// Full-scale value of one battery step.
    pub battery_scale: u8,
    /// First firmware version byte; the right earbud version follows it.
    pub firmware: usize,
    /// First preset id byte of the equalizer configuration.
    pub equalizer_preset: usize,
    /// First band byte of the first equalizer channel.
    pub equalizer_bands: usize,
    /// Body offset of the age-range byte the legacy write echoes, when reported.
    pub age_range: Option<usize>,
    /// Body offset of the hear-id block the legacy write echoes.
    pub hear_id: usize,
    /// Charging-case level byte.
    pub case_battery: usize,
    /// Full-scale value of one charging-case step.
    pub case_battery_scale: u8,
    /// Offset added to a charging-case step before scaling.
    pub case_battery_offset: u8,
    /// Host-device byte; the TWS-connected flag follows it.
    pub tws_status: usize,
    /// First byte of the six-byte sound-mode block.
    pub sound_modes: usize,
    /// Ambient sound mode cycle byte.
    pub ambient_cycle: usize,
    /// Whether the cycle carries separate TWS-connected and disconnected values.
    pub tws_cycle: bool,
    /// First byte of the auto power off pair.
    pub auto_power_off: usize,
    /// First byte of the six-button status block.
    pub buttons: usize,
    /// Whether each button carries an enabled byte before its action byte.
    pub button_enabled_flags: bool,
    /// Gaming-mode flag, for a model whose state carries one.
    pub gaming_mode: Option<usize>,
    /// Value the legacy writer fixes for the sound-mode block's last byte.
    pub sound_mode_tail: Option<u8>,
}

/// Reads the model-specific serial from the shared dual-battery offset.
pub fn state_serial(body: &[u8]) -> Result<crate::RedactedSerial<'_>, ModelError> {
    let serial = body.get(SERIAL).ok_or(ModelError::IncompleteState)?;
    let serial: &[u8; 16] = serial.try_into().map_err(|_| ModelError::IncompleteState)?;
    crate::RedactedSerial::parse(serial)
}

/// Whether the body is one of the layouts recorded for this model.
pub fn has_confirmed_layout(body: &[u8], layout: &DualLayout) -> bool {
    layout.confirmed_lengths.contains(&body.len())
}

/// Decodes the state fields shared by every dual-battery model.
pub fn decode_state(
    model: ModelDriver,
    body: &[u8],
    layout: &DualLayout,
) -> Result<DeviceState, ModelError> {
    if body.len() < layout.state_length {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(model) {
        return Err(ModelError::UnknownModel);
    }
    let sound_modes = sound_mode_block(body, layout)?;
    let sound_mode = SoundMode::decode(sound_modes[0])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[layout.battery], layout.battery_scale, 0)?,
            right: battery_percent(body[layout.battery + 1], layout.battery_scale, 0)?,
            case: case_battery(body, layout)?,
        },
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::Dual(sound_modes)),
        equalizer: equalizer_setting(body, layout, layout.equalizer_bands),
        equalizer_left: equalizer_setting(body, layout, layout.equalizer_bands),
        equalizer_right: equalizer_setting(body, layout, layout.equalizer_bands + EQUALIZER_BANDS),
        tws_connected: None,
        host_device: None,
        buttons: None,
        family_buttons: None,
        touch_tone: None,
        side_tone: None,
        tws_status: tws_status(body, layout),
        dual_buttons: decode_buttons(body, layout),
        ambient_sound_mode_cycle: Some(ambient_sound_mode_cycle(body, layout)),
        gaming_mode: gaming_mode(body, layout),
        auto_power_off: auto_power_off(body, layout),
        case_features: None,
        battery_charging: None,
        volume: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: None,
        dual_connections: None,
        settings: SettingsSnapshot::default(),
        paired: None,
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
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[layout.firmware..][..FIRMWARE_LENGTH])?,
        firmware_right: FirmwareVersion::parse(
            &body[layout.firmware + FIRMWARE_LENGTH..][..FIRMWARE_LENGTH],
        )?,
        firmware_case: None,
    })
}

/// Builds the six-byte sound-mode write from the latest measured block.
///
/// Only the ambient mode changes; the legacy migration planner writes the whole
/// block from the target state, and a single ambient-mode change leaves every
/// other field as the device reported it. The last byte is kept for the models
/// whose writer preserves it, and fixed for the model whose writer replaces an
/// unexposed byte.
pub fn sound_mode_write(
    mode: SoundMode,
    block: [u8; SOUND_MODE_BLOCK],
    layout: &DualLayout,
) -> Result<[u8; SOUND_MODE_BLOCK], ModelError> {
    if mode == SoundMode::AirplaneMode {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    let mut body = block;
    body[0] = mode.wire();
    if let Some(tail) = layout.sound_mode_tail {
        body[SOUND_MODE_BLOCK - 1] = tail;
    }
    Ok(body)
}

fn sound_mode_block(
    body: &[u8],
    layout: &DualLayout,
) -> Result<[u8; SOUND_MODE_BLOCK], ModelError> {
    body.get(layout.sound_modes..layout.sound_modes + SOUND_MODE_BLOCK)
        .and_then(|block| block.try_into().ok())
        .ok_or(ModelError::IncompleteState)
}

/// Builds the legacy `03 87` equalizer write from a fresh state response.
///
/// The legacy setting handler sends the requested curve for both channels and
/// echoes the state's hear-id block with hear id disabled, so the curve takes
/// effect. The body ends with the DRC-adjusted curve the legacy encoder appends.
/// The `03 86` variant for a state without hear-id support is not transferred.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    body: &[u8],
    layout: &DualLayout,
    force_hear_id: bool,
) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if body.len() < layout.state_length {
        return Err(ModelError::IncompleteState);
    }
    // The legacy setting handler only writes the equalizer while both earbuds are
    // connected, and an unrecognized TWS byte is not a confirmed state.
    let tws = tws_status(body, layout).ok_or(ModelError::InvalidEqualizerWrite)?;
    if tws.connected != Some(true) {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let age_range = match layout.age_range {
        Some(offset) => *body.get(offset).ok_or(ModelError::IncompleteState)?,
        // The A3968 state parser does not read an age range; the legacy state
        // keeps its default, which supports hear id.
        None => 0,
    };
    if !force_hear_id && age_range == u8::MAX {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let hear_id = body
        .get(layout.hear_id..layout.hear_id + HEAR_ID_BLOCK)
        .ok_or(ModelError::IncompleteState)?;
    let bands: [u8; EQUALIZER_BANDS] = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let drc: [u8; EQUALIZER_BANDS] =
        apply_drc(setting.volume_adjustments).map(EqualizerSetting::band_byte);
    let mut write = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    write.extend_from_slice(&setting.preset_id.to_le_bytes());
    write.extend_from_slice(&hear_id[HEAR_ID_GENRE]);
    write.extend_from_slice(&bands);
    write.extend_from_slice(&bands);
    // The family state carries no gender field; the legacy state keeps its default.
    write.push(0);
    write.push(age_range);
    write.push(0);
    write.extend_from_slice(&hear_id_channel(&hear_id[HEAR_ID_VOLUME], 0));
    write.extend_from_slice(&hear_id_channel(&hear_id[HEAR_ID_VOLUME], 1));
    write.extend_from_slice(&hear_id[HEAR_ID_TIME]);
    write.push(hear_id[HEAR_ID_TYPE]);
    write.extend_from_slice(&hear_id_channel(&hear_id[HEAR_ID_CUSTOM], 0));
    write.extend_from_slice(&hear_id_channel(&hear_id[HEAR_ID_CUSTOM], 1));
    write.extend_from_slice(&drc);
    write.extend_from_slice(&drc);
    debug_assert_eq!(write.len(), EQUALIZER_WRITE_LENGTH);
    Ok(write)
}

/// Re-encodes one hear-id curve the way the legacy serializer does.
///
/// A channel whose first byte is the absent marker is written as ten absent
/// bytes; a present channel is decoded and clamped to the writable range, so an
/// out-of-range band byte becomes the largest representable one.
fn hear_id_channel(block: &[u8], channel: usize) -> [u8; EQUALIZER_BANDS] {
    let start = channel * EQUALIZER_BANDS;
    let raw: [u8; EQUALIZER_BANDS] = block[start..start + EQUALIZER_BANDS]
        .try_into()
        .expect("the hear-id block holds two curves");
    if raw[0] == u8::MAX {
        [u8::MAX; EQUALIZER_BANDS]
    } else {
        raw.map(|byte| byte.min(MAX_BAND_BYTE))
    }
}

/// The legacy dynamic-range-compression curve appended to the equalizer write.
///
/// It is the reference formula from the legacy `VolumeAdjustments::apply_drc`;
/// the last two bands revert to the legacy defaults.
fn apply_drc(gains: [i16; EQUALIZER_BANDS]) -> [i16; EQUALIZER_BANDS] {
    const SMALLER_COEFFICIENT: f64 = 0.85;
    const LARGER_COEFFICIENT: f64 = 0.95;
    const BAND_COEFFICIENTS: [[f64; 8]; 8] = [
        [
            1.26,
            -0.71 * SMALLER_COEFFICIENT,
            0.177,
            -0.0494,
            0.0345,
            -0.0197,
            0.0075,
            -0.00217,
        ],
        [
            -0.71 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            0.0,
            0.204,
            -0.068,
            0.045,
            -0.0235,
            0.0075,
        ],
        [
            0.177,
            -0.81 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            -0.81 * SMALLER_COEFFICIENT,
            0.208,
            -0.07,
            0.045,
            -0.0197,
        ],
        [
            -0.0494,
            0.204,
            0.0,
            1.73 * LARGER_COEFFICIENT,
            -0.82 * SMALLER_COEFFICIENT,
            0.208,
            -0.068,
            0.0345,
        ],
        [
            0.0345,
            -0.068,
            0.208,
            -0.82 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            0.0,
            0.204,
            -0.0494,
        ],
        [
            -0.0197,
            0.045,
            -0.07,
            0.208,
            -0.81 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            -0.81 * SMALLER_COEFFICIENT,
            0.177,
        ],
        [
            0.0075,
            -0.0235,
            0.045,
            -0.068,
            0.204,
            0.0,
            1.83 * LARGER_COEFFICIENT,
            -0.71 * SMALLER_COEFFICIENT,
        ],
        [
            -0.00217,
            0.0075,
            -0.0197,
            0.0345,
            -0.0494,
            0.177,
            -0.71 * SMALLER_COEFFICIENT,
            1.5,
        ],
    ];
    const BAND_DEFAULTS: [i16; EQUALIZER_BANDS] = [0, 0, 0, 0, 0, 0, 0, 0, 0, -120];

    let adjustments = gains.map(|gain| f64::from(gain) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;
    let mut result = BAND_DEFAULTS;
    for (band, coefficients) in BAND_COEFFICIENTS.iter().enumerate() {
        let sum = adjustments
            .iter()
            .take(8)
            .enumerate()
            .fold(0.0, |acc, (index, adjustment)| {
                if (band == 1 || band == 3) && index == 2 {
                    acc - lows_subtraction
                } else if (band == 4 || band == 6) && index == 5 {
                    acc - highs_subtraction
                } else {
                    acc + adjustment * coefficients[index]
                }
            });
        result[band] = (sum / 10.0 * 10.0).round() as i16;
    }
    result.map(|gain| gain.clamp(crate::EQUALIZER_MIN_GAIN, crate::EQUALIZER_MAX_GAIN))
}

/// Reads one channel's curve. A band block that starts with the absent marker
/// reports no curve.
fn equalizer_setting(
    body: &[u8],
    layout: &DualLayout,
    bands_offset: usize,
) -> Option<EqualizerSetting> {
    let preset: [u8; 2] = body
        .get(layout.equalizer_preset..layout.equalizer_preset + 2)?
        .try_into()
        .ok()?;
    let bands: [u8; EQUALIZER_BANDS] = body
        .get(bands_offset..bands_offset + EQUALIZER_BANDS)?
        .try_into()
        .ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

fn case_battery(body: &[u8], layout: &DualLayout) -> Result<Option<u8>, ModelError> {
    let raw = *body
        .get(layout.case_battery)
        .ok_or(ModelError::IncompleteState)?;
    battery_percent(raw, layout.case_battery_scale, layout.case_battery_offset)
}

/// Reads the auto power off pair. An unrecognized flag or a duration index
/// outside the model's table is not reported as a confirmed value.
fn auto_power_off(body: &[u8], layout: &DualLayout) -> Option<AutoPowerOff> {
    let enabled = match *body.get(layout.auto_power_off)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let duration = *body.get(layout.auto_power_off + 1)?;
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

fn gaming_mode(body: &[u8], layout: &DualLayout) -> Option<bool> {
    match *body.get(layout.gaming_mode?)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn tws_status(body: &[u8], layout: &DualLayout) -> Option<TwsStatus> {
    // An unrecognized host or connected byte is reported as unknown instead of
    // being defaulted, so a TWS-dependent write is not confirmed from it.
    let host = *body.get(layout.tws_status)?;
    let connected = *body.get(layout.tws_status + 1)?;
    Some(TwsStatus {
        host: match host {
            0 => HostDevice::Left,
            1 => HostDevice::Right,
            _ => return None,
        },
        connected: match connected {
            0 => Some(false),
            1 => Some(true),
            _ => return None,
        },
    })
}

/// Decodes the six-button TWS-aware block in [`DualButton::ALL`] order.
fn decode_buttons(body: &[u8], layout: &DualLayout) -> Option<DualButtonConfiguration> {
    let width = if layout.button_enabled_flags { 2 } else { 1 };
    let block = body.get(layout.buttons..layout.buttons + DualButton::ALL.len() * width)?;
    let mut bytes = [0; 12];
    bytes[..block.len()].copy_from_slice(block);
    Some(DualButtonConfiguration::new(
        bytes,
        layout.button_enabled_flags,
    ))
}

fn ambient_sound_mode_cycle(body: &[u8], layout: &DualLayout) -> AmbientSoundModeCycleState {
    let byte = body[layout.ambient_cycle];
    if layout.tws_cycle {
        // The legacy TWS cycle keeps the connected modes in the low nibble.
        AmbientSoundModeCycleState::Tws {
            enabled: AmbientSoundModeCycle::decode(byte & 0x0f),
            disconnected: AmbientSoundModeCycle::decode(byte >> 4),
        }
    } else {
        AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle::decode(byte))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: DualLayout = DualLayout {
        state_length: 40,
        confirmed_lengths: &[40],
        battery: 2,
        battery_scale: 5,
        tws_status: 0,
        firmware: 6,
        equalizer_preset: 32,
        equalizer_bands: 34,
        age_range: Some(54),
        hear_id: 55,
        case_battery: 37,
        case_battery_scale: 5,
        case_battery_offset: 0,
        sound_modes: 0,
        ambient_cycle: 1,
        tws_cycle: false,
        auto_power_off: 38,
        buttons: 2,
        button_enabled_flags: true,
        gaming_mode: None,
        sound_mode_tail: None,
    };

    #[test]
    fn reads_the_cycle_bits_from_the_low_three_bits() {
        assert_eq!(
            AmbientSoundModeCycle::decode(0b101),
            AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            }
        );
        assert_eq!(
            AmbientSoundModeCycle::decode(0),
            AmbientSoundModeCycle {
                noise_canceling: false,
                transparency: false,
                normal: false,
            }
        );
    }

    #[test]
    fn the_sport_model_keeps_a_fixed_sound_mode_tail() {
        let layout = DualLayout {
            sound_mode_tail: Some(0xff),
            ..LAYOUT
        };
        assert_eq!(
            sound_mode_write(
                SoundMode::Transparency,
                [0x02, 0x30, 0, 0, 1, 0x36],
                &layout
            ),
            Ok([0x01, 0x30, 0, 0, 1, 0xff])
        );
        assert_eq!(
            sound_mode_write(
                SoundMode::AirplaneMode,
                [0x02, 0x30, 0, 0, 1, 0x36],
                &layout
            ),
            Err(ModelError::InvalidSoundModeWrite)
        );
    }

    #[test]
    fn the_space_model_keeps_every_other_sound_mode_byte() {
        assert_eq!(
            sound_mode_write(SoundMode::NoiseCanceling, [0x02, 0x30, 0, 0, 1, 3], &LAYOUT),
            Ok([0x00, 0x30, 0, 0, 1, 3])
        );
    }
}
