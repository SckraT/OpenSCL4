//! Measured A3949 (P20i / P25i / R50i) state and write formats.
//!
//! The layouts come from the legacy driver at
//! `lib/src/devices/soundcore/a3949/**` and the saved P20i captures in
//! `core/data/`. The body offsets are shared by the legacy state parser and the
//! measured 88-byte state response; the captured body carries 15 trailing
//! bytes that the legacy parser does not describe and this decoder keeps as
//! unassigned state.

use crate::{
    BatteryLevels, Button, ButtonConfiguration, ButtonStatus, DeviceState, EQUALIZER_BANDS,
    EqualizerSetting, FirmwareVersion, Gesture, HostDevice, ModelDriver, ModelError,
    RedactedSerial, SettingsSnapshot, battery_charging, battery_percent,
};

/// Body length of the measured A3949 pilot state.
pub const STATE_LENGTH: usize = 88;

/// Two-byte TWS status: host device and connection flag.
pub const TWS_STATUS: std::ops::Range<usize> = 0..2;
/// Left earbud battery level on the five-step scale.
pub const BATTERY_LEFT: usize = 2;
/// Right earbud battery level on the five-step scale.
pub const BATTERY_RIGHT: usize = 3;
/// Left and right firmware strings, five bytes each.
pub const FIRMWARE: usize = 6;
/// Serial number, also read by the measured identity layout.
pub const SERIAL_NUMBER: usize = 16;
/// Equalizer preset identifier, little-endian.
pub const A3949_EQUALIZER_PRESET: std::ops::Range<usize> = 32..34;
/// Ten equalizer band values, one byte per band.
pub const A3949_EQUALIZER_BANDS: std::ops::Range<usize> = 34..44;
/// Six button status entries, two bytes each: enabled flag and action byte.
pub const BUTTONS: std::ops::Range<usize> = 55..67;
/// Number of button entries in the state and the button configuration.
pub const BUTTON_COUNT: usize = 6;
/// Body offset of the measured A3949 gaming-mode flag.
pub const A3949_GAMING_MODE: usize = 71;
/// Body offset of the measured A3949 touch-tone flag.
pub const A3949_TOUCH_TONE: usize = 72;

/// Preset bytes of the measured equalizer write body.
pub const A3949_EQUALIZER_WRITE_PRESET: std::ops::Range<usize> = 0..2;
/// Ten raw band bytes of the measured equalizer write body.
pub const A3949_EQUALIZER_WRITE_BANDS: std::ops::Range<usize> = 2..12;
/// Ten DRC bytes of the measured equalizer write body.
pub const A3949_EQUALIZER_WRITE_DRC: std::ops::Range<usize> = 12..22;

/// Equalizer write command of the DRC devices.
pub const EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x83];
/// Touch-tone write command.
pub const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];
/// Single-button action write command.
pub const BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];
/// Reset-all-buttons action command.
pub const RESET_BUTTONS_COMMAND: [u8; 2] = [0x04, 0x82];

const BATTERY_SCALE: u8 = 5;
const BUTTON_ENTRY_LENGTH: usize = 2;
/// Action byte value of a disabled button in the TWS low-bits encoding.
pub const DISABLED_ACTION: u8 = 0x0F;
/// The action ids the legacy A3949 driver offers for every button.
///
/// This is `COMMON_ACTIONS_WITHOUT_SOUND_MODES` from the legacy module
/// (`lib/src/devices/soundcore/common/modules/button_configuration.rs`), which
/// the A3949 registration uses for all six entries. Disabling is not an action
/// id: it is requested separately and encoded as [`DISABLED_ACTION`].
pub const ACTION_IDS: [u8; 6] = [0, 1, 2, 3, 5, 6];
const PRESET_BYTES: usize = 2;
const DRC_BAND_COUNT: usize = 8;
const DRC_DEFAULT_BANDS: [i16; 10] = [0, 0, 0, 0, 0, 0, 0, 0, 0, -120];

/// The measured state order of the six button entries.
///
/// The order is left and right single presses, double presses, then long
/// presses; the shared [`ButtonConfiguration`] stores the entries by earbud and
/// gesture, so the decode maps each measured entry to its pair.
const BUTTON_ORDER: [(Button, Gesture); BUTTON_COUNT] = [
    (Button::Left, Gesture::Single),
    (Button::Right, Gesture::Single),
    (Button::Left, Gesture::Double),
    (Button::Right, Gesture::Double),
    (Button::Left, Gesture::Long),
    (Button::Right, Gesture::Long),
];

/// The layout of the measured A3949 serial at body offsets 16-31.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL_NUMBER..SERIAL_NUMBER + 16])
}

/// Reads the host-device byte of an A3949 state body.
///
/// The legacy parser accepts only the two measured sides; any other byte is
/// reported as no host device instead of guessing one.
fn host_device(body: &[u8]) -> Option<HostDevice> {
    match body.get(TWS_STATUS.start)? {
        0 => Some(HostDevice::Left),
        1 => Some(HostDevice::Right),
        _ => None,
    }
}

/// Reads the connection byte of an A3949 state body.
///
/// An unrecognized byte is not a confirmed disconnection, matching the shared
/// [`crate::TwsStatus`] rule.
fn tws_connected(body: &[u8]) -> Option<bool> {
    match body.get(TWS_STATUS.start + 1)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the six button status entries of an A3949 state body.
///
/// The measured entry is the enabled flag byte followed by the action byte that
/// packs both TWS halves. The A3949 legacy registration ignores the enabled
/// flag when reading actions, so the flag is decoded strictly and only the
/// action byte's halves drive the reported actions.
fn buttons(body: &[u8]) -> Option<ButtonConfiguration> {
    let entries: [u8; BUTTON_COUNT * BUTTON_ENTRY_LENGTH] = body.get(BUTTONS)?.try_into().ok()?;
    let mut configuration = ButtonConfiguration::empty();
    for (index, (button, gesture)) in BUTTON_ORDER.into_iter().enumerate() {
        let entry = index * BUTTON_ENTRY_LENGTH;
        let enabled = match entries[entry] {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        };
        configuration.set(
            button,
            gesture,
            ButtonStatus::new(enabled, entries[entry + 1], true),
        );
    }
    Some(configuration)
}

/// Whether the measured state reports both earbuds, which gates equalizer writes.
pub fn both_earbuds_connected(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH && body[TWS_STATUS.start + 1] == 1
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::A3949) {
        return Err(ModelError::UnknownModel);
    }
    let equalizer = equalizer_setting(body);
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3949,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[BATTERY_LEFT], BATTERY_SCALE, 0)?,
            right: battery_percent(body[BATTERY_RIGHT], BATTERY_SCALE, 0)?,
            case: None,
        },
        battery_charging: None,
        battery_charging_left: Some(battery_charging(body[4])),
        battery_charging_right: Some(battery_charging(body[5])),
        volume: None,
        sound_mode: None,
        sound_mode_controls: None,
        equalizer,
        equalizer_left: equalizer,
        equalizer_right: None,
        tws_connected: tws_connected(body),
        host_device: host_device(body),
        buttons: buttons(body),
        family_buttons: None,
        touch_tone: touch_tone(body),
        side_tone: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        gaming_mode: match (body.len(), body[A3949_GAMING_MODE]) {
            (STATE_LENGTH, 0) => Some(false),
            (STATE_LENGTH, 1) => Some(true),
            _ => None,
        },
        auto_power_off: None,
        case_features: None,
        spatial_audio: None,
        sound_leak_compensation: None,
        surround_sound: None,
        touch_lock: None,
        case_language: None,
        press_sensitivity: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: None,
        dual_connections: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[FIRMWARE..FIRMWARE + 5])?,
        firmware_right: FirmwareVersion::parse(&body[FIRMWARE + 5..FIRMWARE + 10])?,
        firmware_case: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot::default(),
        paired: None,
    })
}

/// Reads the touch-tone flag; an unrecognized byte is not a confirmed value.
fn touch_tone(body: &[u8]) -> Option<bool> {
    match body.get(A3949_TOUCH_TONE)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// The reported equalizer curve, when the state carries the ten-band block.
///
/// The state stores the raw band values; the device applies its DRC layer
/// internally and does not report it. The legacy parser reads the block through
/// `VolumeAdjustments::take_optional`, so a first band byte of `FF` means the
/// block is not present: the state then reports no curve.
fn equalizer_setting(body: &[u8]) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3949_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; EQUALIZER_BANDS] = body.get(A3949_EQUALIZER_BANDS)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        // Only the first byte is the absent marker; the legacy structure clamps
        // any later `FF` byte to the highest gain.
        volume_adjustments: bands.map(|byte| {
            EqualizerSetting::band_gain(byte)
                .clamp(crate::EQUALIZER_MIN_GAIN, crate::EQUALIZER_MAX_GAIN)
        }),
    })
}

/// Builds the measured `02 83` equalizer-with-DRC write body.
///
/// The body is the preset id (little-endian), the ten raw band bytes, and the
/// ten DRC values the device expects next to them. The DRC curve is the
/// legacy driver's documented transform of the raw curve.
///
/// The legacy A3949 registration has no custom preset (`custom_preset_id:
/// None`) and exposes `VolumeAdjustments` as read-only, so the only writable
/// curve is one of the [`PRESETS`] entries with that preset's own curve. A
/// custom marker or an unknown preset id is rejected before a frame. The write
/// also needs the fresh state to report the ten-band block: a first band byte
/// of `FF` means the block is absent and the write is refused.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if !both_earbuds_connected(state)
        || state[A3949_EQUALIZER_BANDS.start] == u8::MAX
        || !is_legacy_preset(setting)
    {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let mut body = Vec::with_capacity(PRESET_BYTES + 2 * 10);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    body.extend(
        setting
            .volume_adjustments
            .iter()
            .map(|gain| EqualizerSetting::band_byte(*gain)),
    );
    body.extend(
        drc_curve(setting.volume_adjustments)
            .iter()
            .map(|gain| EqualizerSetting::band_byte(*gain)),
    );
    Ok(body)
}

/// The documented DRC transform of a raw curve for the DRC write command.
///
/// Only the first eight bands are transformed; the last two keep the driver's
/// fixed defaults. See `lib/src/devices/soundcore/common/structures/volume_adjustments.rs`.
fn drc_curve(volume_adjustments: [i16; 10]) -> [i16; 10] {
    const SMALLER_COEFFICIENT: f64 = 0.85;
    const LARGER_COEFFICIENT: f64 = 0.95;
    const BAND_COEFFICIENTS: [[f64; DRC_BAND_COUNT]; DRC_BAND_COUNT] = [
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

    let adjustments: [f64; 10] = volume_adjustments.map(|adjustment| f64::from(adjustment) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;

    let mut transformed = [0i16; 10];
    for (band, coefficients) in BAND_COEFFICIENTS.iter().enumerate() {
        let mut accumulated = 0.0;
        for (index, adjustment) in adjustments.iter().take(DRC_BAND_COUNT).enumerate() {
            if (band == 1 || band == 3) && index == 2 {
                accumulated -= lows_subtraction;
            } else if (band == 4 || band == 6) && index == 5 {
                accumulated -= highs_subtraction;
            } else {
                accumulated += adjustment * coefficients[index];
            }
        }
        transformed[band] = accumulated.round().clamp(-120.0, 134.0) as i16;
    }
    for (band, default) in DRC_DEFAULT_BANDS.iter().enumerate().skip(DRC_BAND_COUNT) {
        transformed[band] = *default;
    }
    transformed
}

/// One preset in the legacy A3949 equalizer table: the shared
/// [`crate::FactoryPreset`] shape with the ten-band curve in state order.
pub type Preset = crate::FactoryPreset;

/// The 22 legacy A3949 equalizer presets, ids `0`-`21`.
///
/// The legacy A3949 registration uses `common_settings_type_2()`, whose
/// `custom_preset_id` is `None`: the device has no custom curve, and the legacy
/// `VolumeAdjustments` setting is read-only. Every equalizer write the legacy
/// setting handler can produce is one of these presets with the preset's own
/// curve. Source:
/// `lib/src/devices/soundcore/common/modules/equalizer.rs`.
pub const PRESETS: [Preset; 22] = [
    Preset {
        id: 0,
        name: "SoundcoreSignature",
        volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
    },
    Preset {
        id: 1,
        name: "Acoustic",
        volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
    },
    Preset {
        id: 2,
        name: "BassBooster",
        volume_adjustments: [40, 30, 10, 0, 0, 0, 0, 0, 0, -120],
    },
    Preset {
        id: 3,
        name: "BassReducer",
        volume_adjustments: [-40, -30, -10, 0, 0, 0, 0, 0, 0, -120],
    },
    Preset {
        id: 4,
        name: "Classical",
        volume_adjustments: [30, 30, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    Preset {
        id: 5,
        name: "Podcast",
        volume_adjustments: [-30, 20, 40, 40, 30, 20, 0, -20, 0, -120],
    },
    Preset {
        id: 6,
        name: "Dance",
        volume_adjustments: [20, -30, -10, 10, 20, 20, 10, -30, 0, -120],
    },
    Preset {
        id: 7,
        name: "Deep",
        volume_adjustments: [20, 10, 30, 30, 20, -20, -40, -50, 0, -120],
    },
    Preset {
        id: 8,
        name: "Electronic",
        volume_adjustments: [30, 20, -20, 20, 10, 20, 30, 30, 0, -120],
    },
    Preset {
        id: 9,
        name: "Flat",
        volume_adjustments: [-20, -20, -10, 0, 0, 0, -20, -20, 0, -120],
    },
    Preset {
        id: 10,
        name: "HipHop",
        volume_adjustments: [20, 30, -10, -10, 20, -10, 20, 30, 0, -120],
    },
    Preset {
        id: 11,
        name: "Jazz",
        volume_adjustments: [20, 20, -20, -20, 0, 20, 30, 40, 0, -120],
    },
    Preset {
        id: 12,
        name: "Latin",
        volume_adjustments: [0, 0, -20, -20, -20, 0, 30, 50, 0, -120],
    },
    Preset {
        id: 13,
        name: "Lounge",
        volume_adjustments: [-10, 20, 40, 30, 0, -20, 20, 10, 0, -120],
    },
    Preset {
        id: 14,
        name: "Piano",
        volume_adjustments: [0, 30, 30, 20, 40, 50, 30, 40, 0, -120],
    },
    Preset {
        id: 15,
        name: "Pop",
        volume_adjustments: [-10, 10, 30, 30, 10, -10, -20, -30, 0, -120],
    },
    Preset {
        id: 16,
        name: "RnB",
        volume_adjustments: [60, 20, -20, -20, 20, 30, 30, 40, 0, -120],
    },
    Preset {
        id: 17,
        name: "Rock",
        volume_adjustments: [30, 20, -10, -10, 10, 30, 40, 50, 0, -120],
    },
    Preset {
        id: 18,
        name: "SmallSpeakers",
        volume_adjustments: [40, 30, 10, 0, -20, -30, -40, -40, 0, -120],
    },
    Preset {
        id: 19,
        name: "SpokenWord",
        volume_adjustments: [-30, -20, 10, 20, 20, 10, 0, -30, 0, -120],
    },
    Preset {
        id: 20,
        name: "TrebleBooster",
        volume_adjustments: [-20, -20, -20, -10, 10, 20, 20, 40, 0, -120],
    },
    Preset {
        id: 21,
        name: "TrebleReducer",
        volume_adjustments: [0, 0, 0, -20, -30, -40, -40, -60, 0, -120],
    },
];

/// Whether the curve is exactly one of the legacy A3949 preset-table entries.
///
/// The legacy setting handler builds every preset write from [`PRESETS`] and
/// has no custom preset id, so an id/curve pair outside the table never reaches
/// the wire.
pub fn is_legacy_preset(setting: EqualizerSetting) -> bool {
    PRESETS.iter().any(|preset| {
        preset.id == setting.preset_id && preset.volume_adjustments == setting.volume_adjustments
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN};

    /// The legacy R50i request body for the Piano preset:
    /// `lib/src/devices/soundcore/a3949.rs::r50i_set_eq_matches_soundcore_app`.
    const PIANO_WRITE_BODY: &[u8] = &[
        14, 0, 120, 150, 150, 140, 160, 170, 150, 160, 120, 0, 119, 123, 122, 120, 123, 124, 120,
        125, 120, 0,
    ];
    const PIANO_CURVE: [i16; 10] = [0, 30, 30, 20, 40, 50, 30, 40, 0, -120];
    /// The measured button order paired with the wire side and button id bytes.
    const BUTTON_CASES: [(Button, Gesture, [u8; 2]); BUTTON_COUNT] = [
        (Button::Left, Gesture::Single, [0, 2]),
        (Button::Right, Gesture::Single, [1, 2]),
        (Button::Left, Gesture::Double, [0, 0]),
        (Button::Right, Gesture::Double, [1, 0]),
        (Button::Left, Gesture::Long, [0, 1]),
        (Button::Right, Gesture::Long, [1, 1]),
    ];

    #[test]
    fn drc_curve_matches_the_legacy_r50i_write_body() {
        let setting = EqualizerSetting {
            preset_id: 0x000e,
            volume_adjustments: PIANO_CURVE,
        };
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = &state[9..state.len() - 1];
        assert_eq!(
            equalizer_write_body(setting, body).expect("measured layout"),
            PIANO_WRITE_BODY
        );
    }

    /// The shared arithmetic vector in tenths of a decibel.
    const ROUNDING_VECTOR: [i16; 10] = [56, -50, -33, 37, -112, -4, 126, -14, 0, -120];
    /// A3949 rounds the accumulated value directly: band 6 is 20, not 21.
    const DIRECTLY_ROUNDED_VECTOR: [i16; 10] = [9, -8, -5, 14, -18, -1, 20, -9, 0, -120];

    #[test]
    fn drc_curve_uses_direct_rounding() {
        // Band 6 accumulates to 20.499999999999996; `.round()` gives 20. The
        // divide-then-scale step used by the other seven implementations would
        // yield 20.5 and therefore 21. This is an arithmetic characterization,
        // not a claim of a device fault.
        let curve = drc_curve(ROUNDING_VECTOR);
        assert_eq!(curve, DIRECTLY_ROUNDED_VECTOR);
        assert_eq!(curve[6], 20);
    }

    #[test]
    fn drc_curve_zero_keeps_the_two_inactive_band_defaults() {
        assert_eq!(drc_curve([0; 10]), [0, 0, 0, 0, 0, 0, 0, 0, 0, -120]);
    }

    #[test]
    fn drc_curve_preserves_the_shared_range_bounds() {
        assert_eq!(
            drc_curve([EQUALIZER_MIN_GAIN; 10]),
            [-10, -6, -7, -7, -7, -7, -7, -13, 0, -120]
        );
        assert_eq!(
            drc_curve([EQUALIZER_MAX_GAIN; 10]),
            [11, 7, 8, 8, 8, 8, 8, 14, 0, -120]
        );
    }

    #[test]
    fn drc_curve_ignores_inactive_band_inputs() {
        let mut curve = ROUNDING_VECTOR;
        curve[8] = 100;
        curve[9] = 100;
        assert_eq!(drc_curve(curve), DIRECTLY_ROUNDED_VECTOR);
    }

    #[test]
    fn drc_curve_clamps_results_to_the_shared_range() {
        assert_eq!(
            drc_curve([i16::MAX; 10]),
            [134, 134, 134, 134, 134, 134, 134, 134, 0, -120]
        );
        assert_eq!(
            drc_curve([i16::MIN; 10]),
            [-120, -120, -120, -120, -120, -120, -120, -120, 0, -120]
        );
    }

    /// Full expected 22-byte write bodies for the 22 legacy presets: the
    /// little-endian preset id, ten requested band bytes (gain + 120), and ten
    /// DRC bytes (gain + 120). The expected DRC gains come from the legacy
    /// `VolumeAdjustments::apply_drc` table, computed independently of this
    /// module.
    const PRESET_WRITE_BODIES: [[u8; 22]; 22] = [
        [
            0, 0, 120, 120, 120, 120, 120, 120, 120, 120, 120, 0, 120, 120, 120, 120, 120, 120,
            120, 120, 120, 0,
        ], // 0 SoundcoreSignature
        [
            1, 0, 160, 130, 140, 140, 160, 160, 160, 140, 120, 0, 125, 118, 123, 120, 124, 122,
            124, 121, 120, 0,
        ], // 1 Acoustic
        [
            2, 0, 160, 150, 130, 120, 120, 120, 120, 120, 120, 0, 123, 122, 120, 120, 120, 120,
            120, 120, 120, 0,
        ], // 2 BassBooster
        [
            3, 0, 80, 90, 110, 120, 120, 120, 120, 120, 120, 0, 117, 118, 120, 120, 120, 120, 120,
            120, 120, 0,
        ], // 3 BassReducer
        [
            4, 0, 150, 150, 100, 100, 120, 140, 150, 160, 120, 0, 122, 124, 116, 119, 120, 122,
            121, 125, 120, 0,
        ], // 4 Classical
        [
            5, 0, 90, 140, 160, 160, 150, 140, 120, 100, 120, 0, 116, 123, 122, 123, 121, 122, 120,
            117, 120, 0,
        ], // 5 Podcast
        [
            6, 0, 140, 90, 110, 130, 140, 140, 130, 90, 120, 0, 124, 115, 120, 120, 122, 121, 123,
            115, 120, 0,
        ], // 6 Dance
        [
            7, 0, 140, 130, 150, 150, 140, 100, 80, 70, 120, 0, 122, 119, 123, 121, 123, 118, 118,
            115, 120, 0,
        ], // 7 Deep
        [
            8, 0, 150, 140, 100, 140, 130, 140, 150, 150, 120, 0, 122, 123, 115, 125, 119, 122,
            122, 123, 120, 0,
        ], // 8 Electronic
        [
            9, 0, 100, 100, 110, 120, 120, 120, 100, 100, 120, 0, 118, 119, 119, 120, 120, 121,
            118, 118, 120, 0,
        ], // 9 Flat
        [
            10, 0, 140, 150, 110, 110, 140, 110, 140, 150, 120, 0, 121, 124, 118, 118, 125, 116,
            123, 123, 120, 0,
        ], // 10 HipHop
        [
            11, 0, 140, 140, 100, 100, 120, 140, 150, 160, 120, 0, 121, 123, 117, 119, 120, 122,
            121, 125, 120, 0,
        ], // 11 Jazz
        [
            12, 0, 120, 120, 100, 100, 100, 120, 150, 170, 120, 0, 120, 121, 118, 119, 118, 120,
            122, 126, 120, 0,
        ], // 12 Latin
        [
            13, 0, 110, 140, 160, 150, 120, 100, 140, 130, 120, 0, 118, 122, 123, 122, 120, 116,
            124, 120, 120, 0,
        ], // 13 Lounge
        [
            14, 0, 120, 150, 150, 140, 160, 170, 150, 160, 120, 0, 119, 123, 122, 120, 123, 124,
            120, 125, 120, 0,
        ], // 14 Piano
        [
            15, 0, 110, 130, 150, 150, 130, 110, 100, 90, 120, 0, 119, 121, 122, 122, 121, 119,
            119, 117, 120, 0,
        ], // 15 Pop
        [
            16, 0, 180, 140, 100, 100, 140, 150, 150, 160, 120, 0, 126, 121, 118, 117, 123, 122,
            121, 125, 120, 0,
        ], // 16 RnB
        [
            17, 0, 150, 140, 110, 110, 130, 150, 160, 170, 120, 0, 122, 122, 118, 119, 121, 122,
            122, 126, 120, 0,
        ], // 17 Rock
        [
            18, 0, 160, 150, 130, 120, 100, 90, 80, 80, 120, 0, 123, 122, 120, 121, 118, 118, 117,
            116, 120, 0,
        ], // 18 SmallSpeakers
        [
            19, 0, 90, 100, 130, 140, 140, 130, 120, 90, 120, 0, 118, 118, 122, 121, 122, 120, 121,
            116, 120, 0,
        ], // 19 SpokenWord
        [
            20, 0, 100, 100, 100, 110, 130, 140, 140, 160, 120, 0, 118, 119, 119, 119, 121, 122,
            120, 125, 120, 0,
        ], // 20 TrebleBooster
        [
            21, 0, 120, 120, 120, 100, 90, 80, 80, 60, 120, 0, 120, 120, 121, 118, 119, 117, 119,
            113, 120, 0,
        ], // 21 TrebleReducer
    ];

    #[test]
    fn every_legacy_preset_matches_its_full_reference_write_body() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = &state[9..state.len() - 1];
        for (preset, expected) in PRESETS.iter().zip(PRESET_WRITE_BODIES.iter()) {
            let setting = EqualizerSetting {
                preset_id: preset.id,
                volume_adjustments: preset.volume_adjustments,
            };
            assert_eq!(
                equalizer_write_body(setting, body),
                Ok(expected.to_vec()),
                "{}",
                preset.name
            );
        }
    }

    #[test]
    fn equalizer_write_rejects_an_arbitrary_curve() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = &state[9..state.len() - 1];
        for setting in [
            EqualizerSetting {
                preset_id: 0,
                volume_adjustments: ROUNDING_VECTOR,
            },
            EqualizerSetting {
                preset_id: 0x000e,
                volume_adjustments: ROUNDING_VECTOR,
            },
            EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: PIANO_CURVE,
            },
        ] {
            assert_eq!(
                equalizer_write_body(setting, body),
                Err(ModelError::InvalidEqualizerWrite),
                "{setting:?}"
            );
        }
    }

    #[test]
    fn equalizer_write_rejects_a_missing_band_block() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let mut body = state[9..state.len() - 1].to_vec();
        body[A3949_EQUALIZER_BANDS.start] = u8::MAX;
        let setting = EqualizerSetting {
            preset_id: 0x000e,
            volume_adjustments: PIANO_CURVE,
        };
        assert_eq!(
            equalizer_write_body(setting, &body),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    #[test]
    fn equalizer_write_rejects_a_disconnected_pair() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let mut body = state[9..state.len() - 1].to_vec();
        let setting = EqualizerSetting {
            preset_id: 0x000e,
            volume_adjustments: PIANO_CURVE,
        };
        // Disconnected and unrecognized TWS connection bytes both leave the
        // pair unconfirmed, so the write is refused before any frame.
        for connection in [0, 2] {
            body[TWS_STATUS.start + 1] = connection;
            assert_eq!(
                equalizer_write_body(setting, &body),
                Err(ModelError::InvalidEqualizerWrite),
                "connection byte {connection}"
            );
        }
    }

    /// The legacy state parser reads the ten-band block through
    /// `VolumeAdjustments::take_optional`, where a first byte of `FF` means the
    /// block is not present.
    #[test]
    fn absent_band_block_reports_no_curve() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let mut body = state[9..state.len() - 1].to_vec();
        body[A3949_EQUALIZER_BANDS.start] = u8::MAX;
        let decoded = decode_state(&body).expect("measured layout");
        assert_eq!(decoded.equalizer, None);
        assert_eq!(decoded.equalizer_left, None);
        assert_eq!(decoded.equalizer_right, None);
    }

    /// Only the first band byte is the legacy absent marker; a later `FF` is a
    /// band value that the legacy structure clamps to the highest gain.
    #[test]
    fn only_the_first_band_byte_marks_absence() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let mut body = state[9..state.len() - 1].to_vec();
        body[A3949_EQUALIZER_BANDS.start + 1] = u8::MAX;
        let decoded = decode_state(&body).expect("measured layout");
        let equalizer = decoded.equalizer.expect("reported curve");
        assert_eq!(equalizer.volume_adjustments[0], 0);
        assert_eq!(equalizer.volume_adjustments[1], 134);
    }

    /// The A3949 has no custom preset in its legacy registration, so only the
    /// preset-table curves are writable.
    #[test]
    fn equalizer_write_accepts_only_legacy_preset_curves() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = &state[9..state.len() - 1];
        let piano = EqualizerSetting {
            preset_id: 0x000e,
            volume_adjustments: PIANO_CURVE,
        };
        equalizer_write_body(piano, body).expect("legacy preset write");

        for setting in [
            // The custom-profile marker is not in the legacy preset table.
            EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: PIANO_CURVE,
            },
            // An id outside the 22 legacy presets.
            EqualizerSetting {
                preset_id: 0x0016,
                volume_adjustments: PIANO_CURVE,
            },
            // A legacy preset id paired with another preset's curve.
            EqualizerSetting {
                preset_id: 0x000e,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
            },
        ] {
            assert_eq!(
                equalizer_write_body(setting, body),
                Err(ModelError::InvalidEqualizerWrite),
                "{setting:?}"
            );
        }
    }

    #[test]
    fn every_legacy_preset_is_a_writable_curve() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = &state[9..state.len() - 1];
        for preset in PRESETS {
            let setting = EqualizerSetting {
                preset_id: preset.id,
                volume_adjustments: preset.volume_adjustments,
            };
            assert!(is_legacy_preset(setting), "{}", preset.name);
            let write = equalizer_write_body(setting, body).expect("legacy preset write");
            assert_eq!(&write[..2], &preset.id.to_le_bytes(), "{}", preset.name);
            assert_eq!(
                write[A3949_EQUALIZER_WRITE_BANDS.start..A3949_EQUALIZER_WRITE_BANDS.end],
                preset.volume_adjustments.map(EqualizerSetting::band_byte),
                "{}",
                preset.name
            );
        }
    }

    #[test]
    fn absent_band_block_refuses_the_equalizer_write() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let mut body = state[9..state.len() - 1].to_vec();
        body[A3949_EQUALIZER_BANDS.start] = u8::MAX;
        let setting = EqualizerSetting {
            preset_id: 0x000e,
            volume_adjustments: PIANO_CURVE,
        };
        assert_eq!(
            equalizer_write_body(setting, &body),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    #[test]
    fn button_writes_use_the_legacy_side_and_button_ids() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = &state[9..state.len() - 1];
        let decoded = decode_state(body).expect("measured layout");
        for (button, gesture, [side, button_id]) in BUTTON_CASES {
            let write = decoded
                .button_write(button, gesture, Some(2))
                .expect("measured layout");
            let body = write.body();
            assert_eq!([body[0], body[1]], [side, button_id]);
            let expected = write.expected();
            assert_eq!(expected.button(), button);
            assert_eq!(expected.gesture(), gesture);
            assert_eq!(expected.tws_connected(), Some(true));
            assert_eq!(expected.action(), 2);
            assert_eq!(
                decoded
                    .button_write(button, gesture, None)
                    .expect("measured layout")
                    .expected()
                    .action(),
                DISABLED_ACTION
            );
        }
        assert_eq!(
            decoded.button_write(Button::Left, Gesture::Single, Some(DISABLED_ACTION)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    /// The legacy action byte packs both TWS halves
    /// (`lib/src/devices/soundcore/common/structures/button_configuration.rs::ActionStatus::byte`:
    /// `(disconnected << 4) | connected`). A write replaces the half selected by
    /// the fresh TWS status and keeps the neighbouring half.
    #[test]
    fn button_writes_pack_the_selected_half_and_keep_the_neighbouring_half() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = state[9..state.len() - 1].to_vec();
        let connected = decode_state(&body).expect("measured layout");
        // The measured left long press entry is `32`: connected 2, disconnected 3.
        let button = Button::Left;
        let gesture = Gesture::Long;
        assert_eq!(
            connected
                .button_write(button, gesture, Some(0))
                .expect("measured layout")
                .body(),
            [0, 1, 0x30]
        );
        assert_eq!(
            connected
                .button_write(button, gesture, None)
                .expect("measured layout")
                .body(),
            [0, 1, 0x3f]
        );

        let mut split_body = body;
        // The split half addresses the present earbud, which the state reports
        // as the host; keep the left earbud as the host for the left button.
        split_body[0] = 0;
        split_body[1] = 0;
        let split = decode_state(&split_body).expect("measured layout");
        assert_eq!(
            split
                .button_write(button, gesture, Some(0))
                .expect("measured layout")
                .body(),
            [0, 1, 0x02]
        );
        assert_eq!(
            split
                .button_write(button, gesture, None)
                .expect("measured layout")
                .body(),
            [0, 1, 0xf2]
        );
    }

    /// The expectation records the half the write changed, so a read-back whose
    /// TWS status differs still compares that half instead of the other one.
    #[test]
    fn button_write_expectations_follow_the_write_time_tws_status() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = state[9..state.len() - 1].to_vec();
        let connected = decode_state(&body).expect("measured layout");
        let expected = connected
            .button_write(Button::Left, Gesture::Single, Some(2))
            .expect("measured layout")
            .expected();
        assert_eq!(expected.tws_connected(), Some(true));
        assert_eq!(expected.action(), 2);

        // The measured left single press is entry zero of the state order.
        let entry = BUTTONS.start + 1;
        // The device ignored the write and the earbuds separated: only the
        // disconnected half carries the requested action (`2F`: connected `F`,
        // disconnected `2`).
        let mut ignored_body = body.clone();
        ignored_body[1] = 0;
        ignored_body[entry] = 0x2f;
        let ignored = decode_state(&ignored_body).expect("measured layout");
        assert_eq!(expected.observed_action(ignored), Some(DISABLED_ACTION));
        assert!(!ignored.button_write_matches(expected));

        // The changed half reports the action with the TWS status changed.
        let mut applied_body = body;
        applied_body[1] = 0;
        applied_body[entry] = 0x62;
        let applied = decode_state(&applied_body).expect("measured layout");
        assert_eq!(expected.observed_action(applied), Some(2));
    }

    #[test]
    fn button_actions_are_limited_to_the_legacy_a3949_assignments() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = &state[9..state.len() - 1];
        let decoded = decode_state(body).expect("measured layout");
        // `COMMON_ACTIONS_WITHOUT_SOUND_MODES` in the legacy A3949 registration.
        for action in [0, 1, 2, 3, 5, 6] {
            let write = decoded
                .button_write(Button::Left, Gesture::Single, Some(action))
                .expect("a legacy A3949 assignment");
            // The measured connected half is `F`, so it is replaced by the
            // action and the disconnected `F` half stays untouched.
            assert_eq!(write.body()[2], 0xf0 | action);
            assert_eq!(write.expected().action(), action);
        }
        // Everything else, including the disabled sentinel encodings, is not an
        // assignable action; disabling is requested with `None`.
        for action in [4, 7, 8, 9, 0x0e, DISABLED_ACTION, 0x10, 0xff] {
            assert_eq!(
                decoded.button_write(Button::Left, Gesture::Single, Some(action)),
                Err(ModelError::InvalidButtonWrite),
                "action {action:#04x} is not a legacy A3949 assignment"
            );
        }
        assert_eq!(
            decoded
                .button_write(Button::Left, Gesture::Single, None)
                .expect("disabling has its own encoding")
                .body()[2],
            0xff
        );
    }

    #[test]
    fn touch_tone_uses_the_measured_flag_body() {
        let state = include_bytes!("../../../data/a3949-pilot-state.bin");
        let body = &state[9..state.len() - 1];
        let decoded = decode_state(body).expect("measured layout");
        assert_eq!(
            decoded.touch_tone_write(true).expect("measured layout"),
            [1]
        );
        assert_eq!(
            decoded.touch_tone_write(false).expect("measured layout"),
            [0]
        );
    }
}
