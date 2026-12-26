//! A3954 measured-state layout constants and the write commands of its
//! settings.

use crate::{COMMON_BUTTON_ACTIONS, FamilyButton};

pub const A3954_STATE_LENGTH: usize = 165;
pub const A3954_STATE_SERIAL: std::ops::Range<usize> = 16..32;
/// Full-scale value of one earbud battery step in the A3954 state.
pub const A3954_BATTERY_SCALE: u8 = 100;
/// Full-scale value of one charging-case battery step in the A3954 state.
pub const A3954_CASE_BATTERY_SCALE: u8 = 10;
pub const A3954_TWS_CONNECTED: usize = 1;
pub const A3954_CASE_FIRMWARE: std::ops::Range<usize> = 32..37;
pub const A3954_CASE_BATTERY: usize = 37;
/// Body offsets of the equalizer preset id and the two measured channels.
pub const A3954_EQUALIZER_PRESET: std::ops::Range<usize> = 44..46;
pub const A3954_EQUALIZER_BANDS: std::ops::Range<usize> = 46..56;
pub const A3954_EQUALIZER_BANDS_SECOND: std::ops::Range<usize> = 56..66;
/// Body offset of the hear-id enable flag in the measured state layout.
pub const A3954_HEAR_ID_ENABLED: usize = 67;
/// Body offsets of the custom hear-id block echoed by an equalizer write.
pub const A3954_HEAR_ID_VOLUME: std::ops::Range<usize> = 68..88;
pub const A3954_HEAR_ID_TIME: std::ops::Range<usize> = 88..92;
pub const A3954_HEAR_ID_TYPE: usize = 92;
/// The measured hear-id type value of a custom curve.
pub const A3954_HEAR_ID_TYPE_CUSTOM: u8 = 1;
pub const A3954_HEAR_ID_CUSTOM: std::ops::Range<usize> = 93..113;
pub const A3954_HEAR_ID_GENRE: std::ops::Range<usize> = 113..115;
pub const A3954_SOUND_MODE: usize = 125;
/// Body offsets of the eight non-slide button action bytes in state order.
pub const A3954_BUTTONS_MAIN: std::ops::Range<usize> = 116..124;
/// Body offsets of the four slide button action bytes in state order.
pub const A3954_BUTTONS_SLIDE: std::ops::Range<usize> = 161..165;
/// Number of button actions reported by the A3954 state.
pub const A3954_BUTTON_COUNT: usize = 12;
/// The action ids the legacy A3954 driver offers for every non-slide button.
pub const A3954_BUTTON_ACTIONS: &[u8] = &COMMON_BUTTON_ACTIONS;
/// The only action the legacy A3954 driver offers for a slide-up gesture.
pub const A3954_SLIDE_UP_ACTIONS: &[u8] = &[0];
/// The only action the legacy A3954 driver offers for a slide-down gesture.
pub const A3954_SLIDE_DOWN_ACTIONS: &[u8] = &[1];
/// Every A3954 button in the measured state order.
pub const A3954_BUTTONS: [FamilyButton; A3954_BUTTON_COUNT] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
    FamilyButton::LeftSlideUp,
    FamilyButton::RightSlideUp,
    FamilyButton::LeftSlideDown,
    FamilyButton::RightSlideDown,
];
/// Body offset of the ambient sound mode cycle bit flags.
pub const A3954_AMBIENT_SOUND_MODE_CYCLE: usize = 124;
/// Body offsets of the case-feature toggles.
pub const A3954_CASE_FEATURES: std::ops::Range<usize> = 132..136;
/// Body offset of the atmospheric-pressure reading.
pub const A3954_AIR_PRESSURE: usize = 136;
/// Body offset of the low-battery prompt enable flag.
pub const A3954_LOW_BATTERY_PROMPT: usize = 140;
/// Body offset of the LDAC enable flag.
pub const A3954_LDAC: usize = 141;
/// Body offset of the dual-connections enable flag.
pub const A3954_DUAL_CONNECTIONS: usize = 142;
/// Body offsets of the auto power off value.
pub const A3954_AUTO_POWER_OFF: std::ops::Range<usize> = 143..145;
/// Body offsets of the high-volume limiter enable, level and refresh rate.
pub const A3954_LIMIT_HIGH_VOLUME: std::ops::Range<usize> = 145..148;
/// Body offsets of the earbud spatial-audio controls.
pub const A3954_SPATIAL_AUDIO: std::ops::Range<usize> = 148..151;
/// Body offset of the Easy Chat enable flag.
pub const A3954_EASY_CHAT_ENABLED: usize = 151;
/// Body offset of the sound leak compensation flag.
pub const A3954_SOUND_LEAK_COMPENSATION: usize = 153;
/// Body offset of the case language.
pub const A3954_CASE_LANGUAGE: usize = 157;
/// Body offset of the Easy Chat wait-time code.
pub const A3954_EASY_CHAT_WAIT_TIME: usize = 158;
/// Body offset of the wearing-detection enable flag.
pub const A3954_WEARING_DETECTION: usize = 159;
/// Length of the measured A3954 equalizer write body.
pub const A3954_EQUALIZER_WRITE_LENGTH: usize = 114;
/// Offsets of the preset and the two channel curves inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_PRESET: std::ops::Range<usize> = 0..2;
/// Offsets of the two channel curves inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_BANDS: std::ops::Range<usize> = 4..24;
/// Offset of the disabled hear-id flag inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_HEAR_ID_ENABLED: usize = 26;

/// Write the A3954 case toggles.
pub const CASE_FEATURES_COMMAND: [u8; 2] = [0x07, 0x87];

/// Write the A3954 case language.
pub const CASE_LANGUAGE_COMMAND: [u8; 2] = [0x07, 0x8A];

/// Write the A3954-specific sound leak compensation flag.
pub const SOUND_LEAK_COMPENSATION_COMMAND: [u8; 2] = [0x10, 0x9A];

/// Write the A3954 Easy Chat enable flag and wait time.
///
/// The body is `[enabled, wait_time]`; the legacy driver builds it from the
/// whole `EasyChat` value, so a one-field change keeps the other reported field.
pub const EASY_CHAT_COMMAND: [u8; 2] = [0x10, 0x9D];
