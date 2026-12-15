use crate::{
    DeviceState, EqualizerSetting, ModelDriver, ModelError, RedactedSerial, a3944_family as family,
    host_device,
};

/// Body bytes documented by the A3948 state parser, including its trailing
/// padding.
pub const STATE_LENGTH: usize = 88;
/// Body offsets of the equalizer preset id in the measured layout.
pub const A3948_EQUALIZER_PRESET: std::ops::Range<usize> = 32..34;
/// Body offsets of the ten equalizer band gains in the measured layout.
pub const A3948_EQUALIZER_BANDS: std::ops::Range<usize> = 34..44;
/// Body offsets of the six button entries in the measured layout.
pub const A3948_BUTTONS: std::ops::Range<usize> = 55..67;
/// Body offset of the touch-tone flag in the measured layout.
pub const A3948_TOUCH_TONE: usize = 72;

/// Reads the model-specific serial from the state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    family::state_serial(body, STATE_LENGTH)
}

/// Whether the body carries the bytes the A3948 parser documents.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    let state = family::common_state(ModelDriver::A3948, body, STATE_LENGTH, None)?;
    let equalizer = family::equalizer_setting(body, A3948_EQUALIZER_PRESET, A3948_EQUALIZER_BANDS);
    Ok(DeviceState {
        equalizer,
        equalizer_left: equalizer,
        host_device: host_device(body),
        family_buttons: family::buttons(body, A3948_BUTTONS),
        touch_tone: family::optional_flag(body, A3948_TOUCH_TONE),
        ..state
    })
}

/// Builds the legacy `02 83` equalizer write: the preset, the requested curve,
/// and the DRC copy of the same curve.
///
/// The A3948 write requires the complete measured state and the TWS-connected
/// flag before it validates the requested curve, matching the legacy TWS module.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    family::tws_equalizer_state(state, STATE_LENGTH)?;
    family::drc_equalizer_write_body(setting)
}
