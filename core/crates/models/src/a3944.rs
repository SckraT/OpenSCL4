use crate::{
    DeviceState, EqualizerSetting, ModelDriver, ModelError, RedactedSerial, a3944_family as family,
};

/// Body bytes the A3944 state parser documents; it consumes this prefix.
pub const PARSED_LENGTH: usize = 73;
/// Body length of the complete measured A3944 state.
///
/// The legacy example body is 88 bytes; its last 15 bytes are not read by the
/// A3944 parser but are part of the measured response. The confirmed layout
/// keeps the whole response so an unverified tail cannot be admitted for a
/// write.
pub const STATE_LENGTH: usize = 88;
/// Body offsets of the equalizer preset id in the measured layout.
pub const A3944_EQUALIZER_PRESET: std::ops::Range<usize> = 32..34;
/// Body offsets of the ten equalizer band gains in the measured layout.
pub const A3944_EQUALIZER_BANDS: std::ops::Range<usize> = 34..44;
/// Body offsets of the six button entries in the measured layout.
pub const A3944_BUTTONS: std::ops::Range<usize> = 55..67;
/// Number of button entries in the measured layout.
pub const A3944_BUTTON_COUNT: usize = 6;
/// Body offset of the touch-tone flag in the measured layout.
pub const A3944_TOUCH_TONE: usize = 72;

/// Reads the model-specific serial from the state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    family::state_serial(body, PARSED_LENGTH)
}

/// Whether the body is the complete measured A3944 state.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    let state = family::common_state(ModelDriver::A3944, body, PARSED_LENGTH, None)?;
    let equalizer = family::equalizer_setting(body, A3944_EQUALIZER_PRESET, A3944_EQUALIZER_BANDS);
    Ok(DeviceState {
        equalizer,
        equalizer_left: equalizer,
        family_buttons: family::buttons(body, A3944_BUTTONS),
        touch_tone: family::optional_flag(body, A3944_TOUCH_TONE),
        ..state
    })
}

/// Builds the legacy `02 83` equalizer write: the preset, the requested curve,
/// and the DRC copy of the same curve.
///
/// The A3944 module has no TWS guard and ignores the state argument, matching
/// the legacy driver.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    _state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    family::drc_equalizer_write_body(setting)
}
