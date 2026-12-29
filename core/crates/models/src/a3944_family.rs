//! Shared pieces of the A3944, A3945 and A3948 state layouts.
//!
//! The three legacy dual-state layouts read the serial, firmware, battery and
//! TWS fields at the same offsets. A3944 and A3948 also share the button entry
//! format, single-channel equalizer offsets and the `02 83` DRC write body.
//! Their state lengths, button methods, A3945's two equalizer channels and
//! write guards stay in each model module where they differ.

use std::ops::Range;

use crate::{
    BatteryLevels, DeviceState, EQUALIZER_BANDS, EqualizerSetting, FamilyButton,
    FamilyButtonConfiguration, FamilyButtonStatus, FirmwareVersion, ModelDriver, ModelError,
    RedactedSerial, battery_charging, battery_percent, drc,
};

/// Body offset of the TWS-connected flag shared by the family's state layout.
const TWS_CONNECTED: usize = 1;
/// Body offsets of the serial shared by the family's state layout.
pub const SERIAL: Range<usize> = 16..32;
/// Body offsets of the left firmware version shared by the family's state layout.
const FIRMWARE_LEFT: Range<usize> = 6..11;
/// Body offsets of the right firmware version shared by the family's state layout.
const FIRMWARE_RIGHT: Range<usize> = 11..16;
/// Body offset of the left battery level shared by the family's state layout.
const BATTERY_LEFT: usize = 2;
/// Body offset of the right battery level shared by the family's state layout.
const BATTERY_RIGHT: usize = 3;
/// Full-scale value of one battery step shared by the family's state layout.
pub const BATTERY_SCALE: u8 = 5;
/// Body offset of the left charging flag shared by the family's state layout.
const BATTERY_CHARGING_LEFT: usize = 4;
/// Body offset of the right charging flag shared by the family's state layout.
const BATTERY_CHARGING_RIGHT: usize = 5;

/// Number of button entries shared by the A3944 and A3948 layouts.
const BUTTON_COUNT: usize = 6;
/// Length of one A3944/A3948 `[enabled, action]` button entry.
const BUTTON_ENTRY_LENGTH: usize = 2;
/// Parse order of the six button entries shared by the A3944 and A3948 layouts.
const BUTTON_ORDER: [FamilyButton; BUTTON_COUNT] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
];

/// Length of the single-channel equalizer write body with the DRC copy.
const EQUALIZER_WRITE_LENGTH: usize = 2 + EQUALIZER_BANDS * 2;

/// Reads the model-specific serial after the model's documented parser prefix.
pub fn state_serial(body: &[u8], parsed_length: usize) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < parsed_length {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Decodes the state fields the three family layouts share.
///
/// `parsed_length` is the documented parser prefix: A3944 consumes 73 bytes,
/// A3945 documents 72 and A3948 documents the complete 88-byte body including
/// its trailing padding. `case_battery` is the A3945-only case level offset on
/// the same five-step scale; the other layouts pass `None`.
pub fn common_state(
    model: ModelDriver,
    body: &[u8],
    parsed_length: usize,
    case_battery: Option<usize>,
) -> Result<DeviceState, ModelError> {
    if !state_serial(body, parsed_length)?.identifies(model) {
        return Err(ModelError::UnknownModel);
    }
    Ok(DeviceState {
        model,
        battery_charging_left: Some(battery_charging(body[BATTERY_CHARGING_LEFT])),
        battery_charging_right: Some(battery_charging(body[BATTERY_CHARGING_RIGHT])),
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[BATTERY_LEFT], BATTERY_SCALE, 0)?,
            right: battery_percent(body[BATTERY_RIGHT], BATTERY_SCALE, 0)?,
            case: match case_battery {
                Some(offset) => battery_percent(body[offset], BATTERY_SCALE, 0)?,
                None => None,
            },
        },
        tws_connected: Some(body[TWS_CONNECTED] == 1),
        firmware_left: FirmwareVersion::parse(&body[FIRMWARE_LEFT])?,
        firmware_right: FirmwareVersion::parse(&body[FIRMWARE_RIGHT])?,
        ..DeviceState::empty(model)
    })
}

/// Reads one optional flag byte only when it is one of the documented values.
///
/// An unrecognized byte is reported as unknown instead of being defaulted, so
/// it cannot confirm a write.
pub fn optional_flag(body: &[u8], offset: usize) -> Option<bool> {
    let byte = body.get(offset)?;
    crate::decode_flag(*byte)
}

/// Reads the little-endian preset id shared by the family's equalizer layouts.
pub fn equalizer_preset(body: &[u8], range: Range<usize>) -> Option<u16> {
    let preset: [u8; 2] = body.get(range)?.try_into().ok()?;
    Some(u16::from_le_bytes(preset))
}

/// Reads one ten-band curve. A band block that starts with the absent marker
/// reports no curve.
pub fn equalizer_channel(preset_id: u16, bands: &[u8]) -> Option<EqualizerSetting> {
    let bands: [u8; EQUALIZER_BANDS] = bands.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id,
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads the single-channel curve shared by the A3944 and A3948 layouts.
///
/// A band block that starts with the absent marker reports no curve.
pub fn equalizer_setting(
    body: &[u8],
    preset: Range<usize>,
    bands: Range<usize>,
) -> Option<EqualizerSetting> {
    let preset_id = equalizer_preset(body, preset)?;
    equalizer_channel(preset_id, body.get(bands)?)
}

/// Reads the six button entries shared by the A3944 and A3948 layouts.
///
/// Both legacy registrations set `ignore_enabled_flag`, so the per-button
/// enabled byte is not decoded: the button is disabled only when its action
/// nibble is the measured disabled action id, as the legacy setting handler
/// reads it. A3945 has its own order and enabled-flag rule in its module.
pub fn buttons(body: &[u8], range: Range<usize>) -> Option<FamilyButtonConfiguration> {
    let entries: [u8; BUTTON_COUNT * BUTTON_ENTRY_LENGTH] = body.get(range)?.try_into().ok()?;
    let mut configuration = FamilyButtonConfiguration::new();
    for (index, button) in BUTTON_ORDER.iter().enumerate() {
        configuration.set(
            *button,
            FamilyButtonStatus::tws_low_bits(None, entries[index * BUTTON_ENTRY_LENGTH + 1]),
        );
    }
    Some(configuration)
}

/// Refuses an equalizer write from a state the model's TWS-aware write rejects.
///
/// A3945 and A3948 require their full documented state length before checking
/// the legacy TWS condition; the check runs before the requested curve is
/// validated. A3944 has no state guard and does not call this helper.
pub fn tws_equalizer_state(state: &[u8], state_length: usize) -> Result<(), ModelError> {
    if state.len() < state_length {
        return Err(ModelError::IncompleteState);
    }
    // The legacy TWS module ignores equalizer changes while the earbuds are not
    // connected to each other, so the session refuses the write instead.
    if state[TWS_CONNECTED] != 1 {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    Ok(())
}

/// Builds the legacy `02 83` equalizer body used by A3944 and A3948.
///
/// The body carries the preset, the requested curve and its DRC copy. The
/// caller decides whether the model's state admits the write: A3948 guards its
/// state before calling this helper, while A3944 ignores the state argument.
pub fn drc_equalizer_write_body(setting: EqualizerSetting) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let curve: [u8; EQUALIZER_BANDS] = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    body.extend_from_slice(&curve);
    body.extend(
        drc::apply_drc(setting.volume_adjustments)
            .iter()
            .map(|gain| EqualizerSetting::band_byte(*gain)),
    );
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}
