//! State layout of the Soundcore Sport X20 (A3968).

use std::ops::Range;

use crate::{
    DeviceState, ModelDriver, ModelError,
    dual::{self, DualLayout},
};

/// Body length the legacy A3968 state writer produces.
pub const STATE_LENGTH: usize = 130;
/// Body length of the recorded A3968 state, which carries thirteen reserved
/// trailing bytes the legacy parser does not read.
pub const STATE_LENGTH_WITH_RESERVED: usize = 143;

/// Body offsets of the six-byte sound-mode block.
pub const A3968_SOUND_MODE_FIELDS: Range<usize> = 117..123;
/// Body offset of the TWS-aware ambient sound mode cycle.
pub const A3968_AMBIENT_SOUND_MODE_CYCLE: usize = 116;
/// Body offsets of the auto power off pair.
pub const A3968_AUTO_POWER_OFF: Range<usize> = 128..130;
/// Body offset of the charging-case level.
pub const A3968_CASE_BATTERY: usize = 37;
/// Body offset of the six-button status block.
pub const A3968_BUTTONS: usize = 110;
/// Body offset of the surround-sound flag.
pub const A3968_SURROUND_SOUND: usize = 124;
/// Body offset of the multipoint enabled flag.
pub const A3968_DUAL_CONNECTIONS: usize = 126;
/// Body offset of the touch-tone flag.
pub const A3968_TOUCH_TONE: usize = 127;

pub const LAYOUT: DualLayout = DualLayout {
    state_length: STATE_LENGTH,
    confirmed_lengths: &[STATE_LENGTH, STATE_LENGTH_WITH_RESERVED],
    battery: 2,
    battery_scale: 5,
    tws_status: 0,
    firmware: 6,
    equalizer_preset: 38,
    equalizer_bands: 40,
    // The state parser does not read an age range; the legacy state keeps its
    // default, which supports hear id.
    age_range: None,
    hear_id: 61,
    case_battery: A3968_CASE_BATTERY,
    case_battery_scale: 5,
    case_battery_offset: 0,
    sound_modes: A3968_SOUND_MODE_FIELDS.start,
    ambient_cycle: A3968_AMBIENT_SOUND_MODE_CYCLE,
    tws_cycle: true,
    auto_power_off: A3968_AUTO_POWER_OFF.start,
    buttons: A3968_BUTTONS,
    button_enabled_flags: false,
    gaming_mode: None,
    // The legacy writer replaces the unexposed last byte with 0xFF.
    sound_mode_tail: Some(0xff),
    // The legacy registration writes the whole measured block in one frame.
    submode: dual::SubmodeLayout::Single,
    // The legacy registration has no LDAC or wearing module.
    ldac: None,
    touch_tone: Some(A3968_TOUCH_TONE),
    wearing_detection: None,
    wearing_tone: None,
    dual_connections: Some(A3968_DUAL_CONNECTIONS),
    surround_sound: Some(A3968_SURROUND_SOUND),
};

pub fn state_serial(body: &[u8]) -> Result<crate::RedactedSerial<'_>, ModelError> {
    dual::state_serial(body)
}

pub fn has_confirmed_layout(body: &[u8]) -> bool {
    dual::has_confirmed_layout(body, &LAYOUT)
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    dual::decode_state(ModelDriver::A3968, body, &LAYOUT)
}

pub fn sound_mode_write(
    mode: crate::SoundMode,
    block: [u8; dual::SOUND_MODE_BLOCK],
) -> Result<[u8; dual::SOUND_MODE_BLOCK], ModelError> {
    dual::sound_mode_write(mode, block, &LAYOUT)
}
