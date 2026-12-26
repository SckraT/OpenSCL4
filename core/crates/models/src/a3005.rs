//! Soundcore Q11i (A3005) driver layout.
//!
//! The captured state body is 55 bytes. The legacy parser reads a 48-byte
//! prefix: the single battery, the firmware, the synthetic serial, the ten-band
//! equalizer, six unknown bytes, the dual-connections enabled flag, four unknown
//! bytes and the auto power off value. The remaining seven bytes come from the
//! same capture and are preserved but not interpreted; the legacy driver ignores
//! them as well.
//!
//! The model has no sound modes. Its writes are the DRC equalizer, the
//! dual-connections flag and the auto power off value in half-hour steps. It is
//! the only model of this family that reads the dual-connections peer list; the
//! shared [`crate::dual_connections`] module holds the page, list and opaque
//! command-body types so the A3035/A3040 family reads the same container. That
//! module keeps each peer address inside the opaque values: the published
//! entries and `Debug` forms carry only connection flags, and only the internal
//! `peer-frame-internals` hook unwraps the six bytes for the outbound frame.
//!
//! The per-peer connect (`0B 82`) and disconnect (`0B 81`) actions send the
//! addressed record's six bytes without waiting for a response, as the legacy
//! shared state modifier does, so the session decides and confirms them from
//! fresh complete `0B 01` lists instead of a frame acknowledgement.

use std::ops::Range;

use crate::{
    AutoPowerOff, BatteryLevels, DeviceState, EqualizerSetting, FirmwareVersion, ModelDriver,
    ModelError, RedactedSerial, auto_power_off_fields, battery_charging, battery_percent,
    decode_flag,
};

/// Body length of the captured Q11i state.
pub const STATE_LENGTH: usize = 55;
/// Prefix consumed by the legacy state parser.
pub const PARSED_LENGTH: usize = 48;
pub const BATTERY_SCALE: u8 = 10;
const BATTERY_OFFSET: u8 = 1;
const FIRMWARE: Range<usize> = 2..7;
pub const SERIAL: Range<usize> = 7..23;

/// Body offsets of the preset id in the captured layout.
pub const A3005_EQUALIZER_PRESET: Range<usize> = 23..25;
/// Body offsets of the ten band gains in the captured layout.
pub const A3005_EQUALIZER_BANDS: Range<usize> = 25..35;
/// Body offset of the dual-connections enabled flag.
pub const A3005_DUAL_CONNECTIONS: usize = 41;
/// Body offsets of the auto power off enabled flag and duration index.
pub const A3005_AUTO_POWER_OFF: Range<usize> = 46..48;
/// Number of equalizer bands carried by the model's curve.
pub const EQUALIZER_BAND_COUNT: usize = crate::EQUALIZER_BANDS;

/// Reads the model-specific serial from the measured state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the body has the full captured layout a write may be admitted from.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(model: ModelDriver, body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(model) {
        return Err(ModelError::UnknownModel);
    }
    let equalizer = equalizer_setting(body);
    Ok(DeviceState {
        model,
        battery: BatteryLevels {
            device: battery_percent(body[0], BATTERY_SCALE, BATTERY_OFFSET)?,
            left: None,
            right: None,
            case: None,
        },
        battery_charging: Some(battery_charging(body[1])),
        equalizer,
        equalizer_left: equalizer,
        auto_power_off: auto_power_off(body),
        dual_connections: decode_flag(body[A3005_DUAL_CONNECTIONS]),
        firmware_device: FirmwareVersion::parse(&body[FIRMWARE])?,
        ..DeviceState::empty(model)
    })
}

/// Reads a ten-band curve. A band block that starts with the absent marker
/// reports no curve.
fn equalizer_setting(body: &[u8]) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3005_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; EQUALIZER_BAND_COUNT] = body.get(A3005_EQUALIZER_BANDS)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads auto power off only with a recognized flag and duration index. An
/// unparsed field is not reported as a confirmed value, matching the A3028
/// family decoder.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    auto_power_off_fields(&body[A3005_AUTO_POWER_OFF])
}
