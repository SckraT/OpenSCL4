//! Soundcore Liberty 2 Pro (A3909).
//!
//! The state carries the shared family battery prefix, the equalizer preset id
//! and the button configuration. It has no equalizer band gains and no sound
//! modes: the legacy driver derives the curve from a fixed preset table, so the
//! new core reads the preset curve through that table. A preset write is
//! confirmed by a fresh state response. The legacy custom write uses the same
//! command and can only be acknowledged.

use crate::{
    DeviceState, EqualizerSetting, EqualizerWrite, ModelDriver, ModelError, separate_identity,
};

/// Body length of the captured A3909 state.
///
/// The legacy capture carries one trailing byte that its parser leaves unread.
pub const STATE_LENGTH: usize = 36;
/// Body length of the fields the legacy parser consumes.
pub const PARSED_STATE_LENGTH: usize = 35;
/// The A3909 equalizer write command of the legacy `set_equalizer` builder.
pub const A3909_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];
/// Legacy preset id for user-defined gains.
pub const CUSTOM_PRESET_ID: u16 = crate::LEGACY_CUSTOM_PRESET_ID;

/// First and last band adjustment of the legacy A3909 preset table, in dB.
const PRESET_MIN_DECIBELS: i16 = -12;
const PRESET_MAX_DECIBELS: i16 = 12;
/// The legacy preset table, in tenths of a decibel as the shared curve stores it.
///
/// The values are the `VolumeAdjustments<8, -12, 12, 0>` table of
/// `lib/src/devices/soundcore/a3909/modules/equalizer.rs`; the fixed two
/// invisible bands of the shared curve stay zero.
const PRESETS: [[i16; separate_identity::EQUALIZER_BAND_COUNT]; 22] = [
    [0, 0, 0, 0, 0, 0, 0, 0],
    [40, 10, 20, 20, 40, 40, 40, 20],
    [40, 30, 10, 0, 0, 0, 0, 0],
    [-40, -30, -10, 0, 0, 0, 0, 0],
    [30, 30, -20, -20, 0, 20, 30, 40],
    [-30, 20, 40, 40, 30, 20, 0, -20],
    [20, -30, -10, 10, 20, 20, 10, -30],
    [20, 10, 30, 30, 20, -20, -40, -50],
    [30, 20, -20, 20, 10, 20, 30, 30],
    [-20, -20, -10, 0, 0, 0, -20, -20],
    [20, 30, -10, -10, 20, -10, 20, 30],
    [20, 20, -20, -20, 0, 20, 30, 40],
    [0, 0, -20, -20, -20, 0, 30, 50],
    [-10, 20, 40, 30, 0, -20, 20, 10],
    [0, 30, 30, 20, 40, 50, 30, 40],
    [-10, 10, 30, 30, 10, -10, -20, -30],
    [60, 20, -20, -20, 20, 30, 30, 40],
    [30, 20, -10, -10, 10, 30, 30, 30],
    [40, 30, 10, 0, -20, -30, -40, -40],
    [-30, -20, 10, 20, 20, 10, 0, -30],
    [-20, -20, -20, -10, 10, 20, 20, 40],
    [0, 0, 0, -20, -30, -40, -40, -60],
];

pub fn has_confirmed_layout(body: &[u8]) -> bool {
    matches!(body.len(), PARSED_STATE_LENGTH | STATE_LENGTH)
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < PARSED_STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    let (left, right) = decode_equalizer(body)?;
    let mut state = separate_identity::shared_state(
        ModelDriver::A3909,
        body,
        None,
        None,
        left,
        right,
        separate_identity::decode_single_action_buttons(body, separate_identity::A3909_BUTTONS),
    )?;
    // The legacy A3909 registration has no `tws_status` module, so the release
    // window never exposed the TWS host device for this model even though the
    // shared state layout starts with the status bytes.
    state.host_device = None;
    Ok(state)
}

/// Reads the preset equalizer from the state's preset id.
///
/// The legacy state update packet fills both channels with the preset table
/// curve and falls back to the zero curve for an id outside the table, so the
/// snapshot reports the same derived curve on both channels.
fn decode_equalizer(
    body: &[u8],
) -> Result<(Option<EqualizerSetting>, Option<EqualizerSetting>), ModelError> {
    let preset_id = body
        .get(separate_identity::EQUALIZER_PRESET)
        .and_then(|preset| <[u8; 2]>::try_from(preset).ok())
        .ok_or(ModelError::IncompleteState)?;
    let preset_id = u16::from_le_bytes(preset_id);
    let setting = preset_setting(preset_id).unwrap_or(EqualizerSetting {
        preset_id,
        volume_adjustments: [0; crate::EQUALIZER_BANDS],
    });
    Ok((Some(setting), Some(setting)))
}

/// Returns the preset table curve of an id, in the shared tenths-of-a-decibel scale.
pub fn preset_setting(preset_id: u16) -> Option<EqualizerSetting> {
    let gains = PRESETS.get(usize::from(preset_id))?;
    let mut volume_adjustments = [0; crate::EQUALIZER_BANDS];
    volume_adjustments[..separate_identity::EQUALIZER_BAND_COUNT].copy_from_slice(gains);
    Some(EqualizerSetting {
        preset_id,
        volume_adjustments,
    })
}

/// Whether the setting is a factory preset or a custom eight-band curve.
pub fn equalizer_is_writable(setting: EqualizerSetting) -> bool {
    if setting.preset_id != CUSTOM_PRESET_ID {
        return preset_setting(setting.preset_id).is_some_and(|expected| expected == setting);
    }

    let (visible, hidden) = setting
        .volume_adjustments
        .split_at(separate_identity::EQUALIZER_BAND_COUNT);
    visible.iter().all(|gain| band_byte(*gain).is_ok()) && hidden.iter().all(|gain| *gain == 0)
}

/// Builds the factory preset or custom equalizer write.
///
/// The legacy `set_equalizer` builder writes the preset id and both eight-band
/// channels with the A3909 whole-decibel scale (`value + 12`), which is why the
/// shared tenths are converted here instead of through the common band byte.
pub fn equalizer_write(setting: EqualizerSetting) -> Result<EqualizerWrite, ModelError> {
    if !equalizer_is_writable(setting) {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let mut body = Vec::with_capacity(2 + 2 * separate_identity::EQUALIZER_BAND_COUNT);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    for _channel in 0..2 {
        for gain in &setting.volume_adjustments[..separate_identity::EQUALIZER_BAND_COUNT] {
            body.push(band_byte(*gain)?);
        }
    }
    Ok(EqualizerWrite::new(A3909_EQUALIZER_COMMAND, body))
}

/// Encodes one gain as the A3909 whole-decibel band byte.
fn band_byte(gain: i16) -> Result<u8, ModelError> {
    let decibels = gain / 10;
    if gain % 10 != 0 || !(PRESET_MIN_DECIBELS..=PRESET_MAX_DECIBELS).contains(&decibels) {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    Ok((decibels - PRESET_MIN_DECIBELS) as u8)
}
