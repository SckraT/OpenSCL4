//! The button-action and settings value types shared by the model drivers.

use std::fmt;

use crate::{
    AUTO_POWER_OFF_DURATION_COUNT, EQUALIZER_BANDS, EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN,
    EqualizerSetting, ModelError, SoundMode,
};

/// The double-press action a model exposes in its button configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    /// BassUp, the only action the family's state parser recognizes.
    BassUp,
}

impl ButtonAction {
    /// The wire value of an explicitly disabled action.
    pub const DISABLED: u8 = 0x0f;

    /// The action's wire value.
    pub const fn wire(self) -> u8 {
        match self {
            Self::BassUp => 7,
        }
    }

    /// Reads a known action from its wire value; the disabled marker is not an
    /// action, and an unrecognized byte is not reported as a confirmed value.
    pub fn decode(byte: u8) -> Option<Self> {
        match byte {
            7 => Some(Self::BassUp),
            _ => None,
        }
    }
}

/// The double-press button configuration reported by a model's measured state.
///
/// The explicit disabled marker and a recognized action are distinct values, so
/// only the marker confirms a disable request. An unknown byte is reported as
/// `None`, like a model that does not report the field at all; a write is
/// admitted only from a recognized configuration.
///
/// This is the single-byte double-press action of the A3035/A3040 family; it is
/// kept distinct from [`ButtonConfiguration`](crate::ButtonConfiguration), the multi-entry per-button state
/// of the separate-identity family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoublePressConfiguration {
    /// The action is explicitly disabled with the model's absent marker.
    Disabled,
    /// A recognized press action.
    Action(ButtonAction),
}

impl DoublePressConfiguration {
    /// Reads a configuration from the model's single configuration byte.
    pub fn decode(byte: u8) -> Option<Self> {
        if byte == ButtonAction::DISABLED {
            Some(Self::Disabled)
        } else {
            ButtonAction::decode(byte).map(Self::Action)
        }
    }
}

/// Which modes the device's ambient-mode cycle includes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientSoundModeCycle {
    /// Whether the cycle includes noise canceling.
    pub noise_canceling: bool,
    /// Whether the cycle includes transparency.
    pub transparency: bool,
    /// Whether the cycle includes normal sound.
    pub normal: bool,
}

impl AmbientSoundModeCycle {
    /// Reads the model's flag byte.
    pub const fn decode(byte: u8) -> Self {
        Self {
            noise_canceling: byte & 1 != 0,
            transparency: byte & 2 != 0,
            normal: byte & 4 != 0,
        }
    }

    /// Encodes the model's flag byte.
    pub const fn encode(self) -> u8 {
        (self.noise_canceling as u8) | ((self.transparency as u8) << 1) | ((self.normal as u8) << 2)
    }
}

/// How often the high-volume limiter refreshes its level reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeLimitRefreshRate {
    /// Every reading.
    RealTime,
    /// Every ten seconds.
    TenSeconds,
    /// Every minute.
    OneMinute,
}

impl VolumeLimitRefreshRate {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::RealTime => "RealTime",
            Self::TenSeconds => "10s",
            Self::OneMinute => "1m",
        }
    }

    /// Reads the model's wire value.
    ///
    /// Only the documented `0`, `1` and `2` values decode. Any other byte is
    /// not a rate, so it reports no confirmed value instead of falling back to
    /// `RealTime`: such a byte can neither prove a write nor admit one.
    pub const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::RealTime),
            1 => Some(Self::TenSeconds),
            2 => Some(Self::OneMinute),
            _ => None,
        }
    }

    /// Encodes the model's wire value.
    pub const fn encode(self) -> u8 {
        match self {
            Self::RealTime => 0,
            Self::TenSeconds => 1,
            Self::OneMinute => 2,
        }
    }
}

/// The high-volume limiter setting reported by the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitHighVolume {
    /// Whether the limiter is enabled.
    pub enabled: bool,
    /// The limit in decibels, on the model's five-decibel grid.
    pub db_limit: u8,
    /// How often the level reading refreshes.
    pub refresh_rate: VolumeLimitRefreshRate,
}

/// Additional settings decoded from a model's measured state.
///
/// A field is `None` when the model's state does not report that setting or
/// reports a value outside the documented set, so a write is admitted only for
/// values the device can confirm. A boolean flag therefore never decodes an
/// unknown byte as a disable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsSnapshot {
    /// The double-press button configuration, when the state reports a recognized value.
    pub button_double_press: Option<DoublePressConfiguration>,
    /// The ambient sound mode cycle flags, when the state reports them.
    pub ambient_sound_mode_cycle: Option<AmbientSoundModeCycle>,
    /// The high-volume limiter, when the state reports it.
    pub limit_high_volume: Option<LimitHighVolume>,
    /// Whether two simultaneous connections are enabled.
    pub dual_connections: Option<bool>,
    /// Whether LDAC is enabled.
    pub ldac: Option<bool>,
    /// Whether auto play/pause is enabled.
    pub auto_play_pause: Option<bool>,
    /// Whether the battery notice prompt is enabled.
    pub battery_alert: Option<bool>,
    /// Whether the voice prompt is enabled.
    pub voice_prompt: Option<bool>,
    /// Whether the low battery prompt is enabled.
    pub low_battery_prompt: Option<bool>,
    /// Whether the wearing tone is enabled.
    pub wearing_tone: Option<bool>,
    /// Whether the A3953 ambient sound mode prompt is enabled.
    pub ambient_sound_prompt: Option<bool>,
    /// Whether the A3953 wind-noise suppression flag is enabled.
    pub wind_noise_suppression: Option<bool>,
    /// Whether the Dolby Audio flag is enabled.
    pub dolby_audio: Option<bool>,
    /// Whether every button is enabled, when the model reports the flag in its
    /// bulk state. The D1301 wire flag is inverted: one disables the controls.
    pub buttons_enabled: Option<bool>,
    /// Whether the D1301 listening-mode prompt is enabled.
    pub listening_mode_prompt: Option<bool>,
    /// Whether the D1301 noise-canceling prompt is enabled.
    pub noise_canceling_prompt: Option<bool>,
    /// Whether the D1301 incoming-calls-during-Bluetooth-mode prompt is enabled.
    pub incoming_calls_during_bluetooth_mode: Option<bool>,
    /// Whether the D1301 auto-power-off prompt is enabled.
    pub auto_power_off_prompt: Option<bool>,
    /// Whether the shared surround-sound flag is enabled.
    pub surround_sound: Option<bool>,
}

/// Re-encodes raw band bytes through the measured gain scale.
///
/// The legacy structures clamp out-of-range raw values when they parse a curve,
/// so echoing a state must echo the clamped value.
pub fn canonical_band_bytes(bytes: &[u8]) -> [u8; EQUALIZER_BANDS] {
    let mut canonical = [0; EQUALIZER_BANDS];
    for (byte, raw) in canonical.iter_mut().zip(bytes) {
        let gain = EqualizerSetting::band_gain(*raw).clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN);
        *byte = EqualizerSetting::band_byte(gain);
    }
    canonical
}

/// Encodes the driver-compensated curve carried by a Liberty equalizer write.
///
/// The transform is a transcription of the legacy `VolumeAdjustments::apply_drc`
/// for the ten-tenths scale (the decompiled application's `HearId2Utils.b`).
/// The two invisible bands take that function's own defaults, not the requested
/// curve, matching the driver byte for byte.
pub fn drc_band_bytes(volume_adjustments: [i16; EQUALIZER_BANDS]) -> [u8; EQUALIZER_BANDS] {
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
    let adjustments = volume_adjustments.map(|gain| f64::from(gain) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;
    let compensated: [f64; 8] = std::array::from_fn(|band| {
        BAND_COEFFICIENTS[band]
            .iter()
            .take(8)
            .enumerate()
            .fold(0.0, |acc, (index, coefficient)| {
                if (band == 1 || band == 3) && index == 2 {
                    acc - lows_subtraction
                } else if (band == 4 || band == 6) && index == 5 {
                    acc - highs_subtraction
                } else {
                    acc + adjustments[index] * coefficient
                }
            })
    });
    // The transform itself is a ten-band curve with the invisible bands at its
    // own defaults, so they are written as 0 dB and the minimum gain.
    const BAND_DEFAULTS: [i16; EQUALIZER_BANDS] = [0, 0, 0, 0, 0, 0, 0, 0, 0, EQUALIZER_MIN_GAIN];
    let gains: [i16; EQUALIZER_BANDS] = std::array::from_fn(|band| {
        compensated
            .get(band)
            .map_or(BAND_DEFAULTS[band], |adjustment| {
                (adjustment / 10.0 * 10.0).round() as i16
            })
    });
    gains
        .map(|gain| EqualizerSetting::band_byte(gain.clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN)))
}

/// Auto power off value reported by the optional extra fields of the A3028
/// family or by the A3116 duration byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoPowerOff {
    /// Whether the device powers off after the selected idle duration.
    pub enabled: bool,
    /// Index into the model's duration table.
    pub duration: u8,
}

/// A requested auto power off change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoPowerOffSetting {
    /// Enable auto power off with an index into the model's duration table.
    Enabled(u8),
    /// Disable auto power off and keep the device's previous duration index.
    Disabled,
}

/// The wire request and the value that confirms an auto power off write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoPowerOffWrite {
    command: [u8; 2],
    body: Vec<u8>,
    expected: AutoPowerOff,
}

impl AutoPowerOffWrite {
    /// Creates a resolved write for the model's auto power off command.
    pub fn new(command: [u8; 2], body: Vec<u8>, expected: AutoPowerOff) -> Self {
        Self {
            command,
            body,
            expected,
        }
    }

    /// The command that carries the write.
    pub const fn command(&self) -> [u8; 2] {
        self.command
    }

    /// The command body.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(&self) -> AutoPowerOff {
        self.expected
    }
}

/// Reads a documented on/off flag byte.
///
/// Only `0` and `1` are known values. Any other byte reports no confirmed flag,
/// so it can neither confirm an enable nor a disable.
pub fn decode_flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the two-byte auto power off fields shared by the supporting models.
///
/// The legacy registrations of the A3028 family and of the A3035/A3040 use the
/// same half-hour duration table with [`AUTO_POWER_OFF_DURATION_COUNT`] entries.
/// Only a recognized enabled flag and an index inside that table produce a
/// confirmed value, so a disable never repeats an unchecked index.
pub fn auto_power_off_fields(fields: &[u8]) -> Option<AutoPowerOff> {
    let [enabled, duration]: [u8; 2] = fields.try_into().ok()?;
    let enabled = decode_flag(enabled)?;
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// Validates the unexposed ambient-sound-mode control bytes shared by the
/// four-byte families.
///
/// The legacy `SoundModes` structure accepts the documented noise-canceling and
/// transparency values and clamps the custom noise-canceling field, keeping
/// `255` as its unset marker.
pub fn ambient_sound_mode_controls(
    noise_canceling: u8,
    transparency: u8,
    custom: u8,
) -> Result<[u8; 3], ModelError> {
    if noise_canceling > 3 || transparency > 1 {
        return Err(ModelError::UnknownSoundMode);
    }
    Ok([
        noise_canceling,
        transparency,
        clamp_custom_noise_canceling(custom),
    ])
}

pub fn clamp_custom_noise_canceling(value: u8) -> u8 {
    if value == u8::MAX {
        value
    } else {
        value.min(10)
    }
}

/// Builds the four-byte ambient sound-mode write shared by the A3028, A3029,
/// A3931, A3933, A3935 and A3939 families.
pub fn ambient_sound_mode_write_body(
    mode: SoundMode,
    controls: [u8; 3],
) -> Result<[u8; 4], ModelError> {
    let [noise_canceling @ 0..=3, transparency @ 0..=1, custom] = controls else {
        return Err(ModelError::InvalidSoundModeWrite);
    };
    if mode == SoundMode::AirplaneMode {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    // The legacy structure clamps this unexposed field; echo its effective value.
    Ok([
        mode.wire(),
        noise_canceling,
        transparency,
        clamp_custom_noise_canceling(custom),
    ])
}

/// A validated firmware version in the device's two-part decimal format.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FirmwareVersion {
    major: u8,
    minor: u8,
}

impl FirmwareVersion {
    /// Creates a version for comparison with the reported firmware.
    pub const fn new(major: u8, minor: u8) -> Self {
        Self { major, minor }
    }

    /// Whether this version is at or above the given two-part decimal version.
    pub(crate) const fn at_least(self, major: u8, minor: u8) -> bool {
        self.major > major || (self.major == major && self.minor >= minor)
    }

    pub(crate) fn parse(bytes: &[u8]) -> Result<Option<Self>, ModelError> {
        if matches!(bytes, [0, 0, 0, 0, 0] | [255, 255, 255, 255, 255]) {
            return Ok(None);
        }
        match bytes {
            [
                a @ b'0'..=b'9',
                b @ b'0'..=b'9',
                b'.',
                c @ b'0'..=b'9',
                d @ b'0'..=b'9',
            ] => Ok(Some(Self {
                major: (a - b'0') * 10 + (b - b'0'),
                minor: (c - b'0') * 10 + (d - b'0'),
            })),
            _ => Err(ModelError::InvalidFirmware),
        }
    }
}

impl fmt::Display for FirmwareVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}.{:02}", self.major, self.minor)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// The shared rounding vector in tenths of a decibel.
    const ROUNDING_VECTOR: [i16; EQUALIZER_BANDS] = [56, -50, -33, 37, -112, -4, 126, -14, 0, -120];
    /// Wire bytes of the independently rounded divide-then-scale result.
    const ROUNDED_VECTOR_BYTES: [u8; EQUALIZER_BANDS] =
        [129, 112, 115, 134, 102, 119, 141, 111, 120, 0];

    #[test]
    fn rounding_vector_uses_the_divide_then_scale_step() {
        // Band 6 accumulates to 20.499999999999996. Dividing by ten and
        // multiplying by ten turns it into 20.5, which rounds to 21 (byte 141).
        // A direct round would give 20 (byte 140); this records arithmetic,
        // not a device fault.
        let bytes = drc_band_bytes(ROUNDING_VECTOR);
        assert_eq!(bytes, ROUNDED_VECTOR_BYTES);
        assert_eq!(bytes[6], 141);
    }

    #[test]
    fn zero_curve_keeps_the_two_invisible_band_defaults() {
        assert_eq!(
            drc_band_bytes([0; EQUALIZER_BANDS]),
            [120, 120, 120, 120, 120, 120, 120, 120, 120, 0]
        );
    }

    #[test]
    fn shared_range_bounds_are_preserved() {
        assert_eq!(
            drc_band_bytes([EQUALIZER_MIN_GAIN; EQUALIZER_BANDS]),
            [110, 114, 113, 113, 113, 113, 113, 107, 120, 0]
        );
        assert_eq!(
            drc_band_bytes([EQUALIZER_MAX_GAIN; EQUALIZER_BANDS]),
            [131, 127, 128, 128, 128, 128, 128, 134, 120, 0]
        );
    }

    #[test]
    fn hidden_band_inputs_are_replaced_with_the_defaults() {
        let mut curve = ROUNDING_VECTOR;
        curve[8] = 100;
        curve[9] = 100;
        assert_eq!(drc_band_bytes(curve), ROUNDED_VECTOR_BYTES);
    }

    #[test]
    fn results_are_clamped_to_the_shared_range() {
        assert_eq!(
            drc_band_bytes([i16::MAX; EQUALIZER_BANDS]),
            [254, 254, 254, 254, 254, 254, 254, 254, 120, 0]
        );
        assert_eq!(
            drc_band_bytes([i16::MIN; EQUALIZER_BANDS]),
            [0, 0, 0, 0, 0, 0, 0, 0, 120, 0]
        );
    }
}
