use crate::{
    BatteryLevels, DeviceState, EQUALIZER_BANDS, EqualizerSetting, FamilyButton,
    FamilyButtonConfiguration, FamilyButtonStatus, FirmwareVersion, ModelDriver, ModelError,
    RedactedSerial, SettingsSnapshot, battery_charging, battery_percent, drc,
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

/// Parse order of the button entries in the measured state.
const BUTTON_ORDER: [FamilyButton; A3944_BUTTON_COUNT] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
];
const BUTTON_ENTRY_LENGTH: usize = 2;
/// Body offset of the TWS-connected flag shared by the family's state layout.
const TWS_CONNECTED: usize = 1;

const SERIAL: std::ops::Range<usize> = 16..32;
const FIRMWARE_LEFT: std::ops::Range<usize> = 6..11;
const FIRMWARE_RIGHT: std::ops::Range<usize> = 11..16;
const BATTERY_LEFT: usize = 2;
const BATTERY_RIGHT: usize = 3;
const BATTERY_SCALE: u8 = 5;
/// Length of the two-channel-free equalizer write body.
const EQUALIZER_WRITE_LENGTH: usize = 2 + EQUALIZER_BANDS * 2;

/// Reads the model-specific serial from the state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the body is the complete measured A3944 state.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::A3944) {
        return Err(ModelError::UnknownModel);
    }
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3944,
        battery_charging: None,
        battery_charging_left: Some(battery_charging(body[4])),
        battery_charging_right: Some(battery_charging(body[5])),
        volume: None,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[BATTERY_LEFT], BATTERY_SCALE, 0)?,
            right: battery_percent(body[BATTERY_RIGHT], BATTERY_SCALE, 0)?,
            case: None,
        },
        sound_mode: None,
        sound_mode_controls: None,
        equalizer: equalizer_setting(body),
        equalizer_left: equalizer_setting(body),
        equalizer_right: None,
        tws_connected: Some(body[TWS_CONNECTED] == 1),
        host_device: None,
        family_buttons: buttons(body),
        buttons: None,
        touch_tone: touch_tone(body),
        side_tone: None,
        wearing_detection: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        ldac: None,
        voice_prompt: None,
        dual_connections: None,
        gaming_mode: None,
        auto_power_off: None,
        case_features: None,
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
        firmware_left: FirmwareVersion::parse(&body[FIRMWARE_LEFT])?,
        firmware_right: FirmwareVersion::parse(&body[FIRMWARE_RIGHT])?,
        firmware_case: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot::default(),
        paired: None,
    })
}

/// Reads the six button entries in their measured parse order.
///
/// The legacy registration sets `ignore_enabled_flag`, so the per-button enabled
/// byte is not decoded: the button is disabled only when its action nibble is
/// the measured disabled action id, as the legacy setting handler reads it.
fn buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let entries: [u8; A3944_BUTTON_COUNT * BUTTON_ENTRY_LENGTH] =
        body.get(A3944_BUTTONS)?.try_into().ok()?;
    let mut configuration = FamilyButtonConfiguration::new();
    for (index, button) in BUTTON_ORDER.iter().enumerate() {
        configuration.set(
            *button,
            FamilyButtonStatus::tws_low_bits(None, entries[index * BUTTON_ENTRY_LENGTH + 1]),
        );
    }
    Some(configuration)
}

/// Reads the touch-tone flag; an unrecognized byte is not a confirmed value.
fn touch_tone(body: &[u8]) -> Option<bool> {
    match body.get(A3944_TOUCH_TONE)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the single-channel curve. A band block that starts with the absent
/// marker reports no curve.
fn equalizer_setting(body: &[u8]) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3944_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; EQUALIZER_BANDS] = body.get(A3944_EQUALIZER_BANDS)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Builds the legacy `02 83` equalizer write: the preset, the requested curve,
/// and the DRC copy of the same curve.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    _state: &[u8],
) -> Result<Vec<u8>, ModelError> {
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
