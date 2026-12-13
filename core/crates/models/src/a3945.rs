use crate::{
    BatteryLevels, DeviceState, EQUALIZER_BANDS, EqualizerSetting, FamilyButton,
    FamilyButtonConfiguration, FamilyButtonStatus, FirmwareVersion, ModelDriver, ModelError,
    RedactedSerial, SettingsSnapshot, battery_charging, battery_percent, host_device,
};

/// Body bytes documented by the A3945 state parser.
pub const STATE_LENGTH: usize = 72;
/// Body offsets of the equalizer preset id in the measured layout.
pub const A3945_EQUALIZER_PRESET: std::ops::Range<usize> = 32..34;
/// Body offsets of the first equalizer channel in the measured layout.
pub const A3945_EQUALIZER_LEFT_BANDS: std::ops::Range<usize> = 34..44;
/// Body offsets of the second equalizer channel in the measured layout.
pub const A3945_EQUALIZER_RIGHT_BANDS: std::ops::Range<usize> = 44..54;
/// Body offsets of the six button entries in the measured layout.
pub const A3945_BUTTONS: std::ops::Range<usize> = 54..66;
/// Body offset of the touch-tone flag in the measured layout.
pub const A3945_TOUCH_TONE: usize = 66;

/// Parse order of the button entries in the measured state.
const BUTTON_ORDER: [FamilyButton; 6] = [
    FamilyButton::LeftDoublePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightDoublePress,
    FamilyButton::RightLongPress,
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
];
/// Entry positions whose press kind uses a single action id instead of the
/// TWS low-bits pair. The legacy registration lists the single presses last.
const SINGLE_PRESS_ENTRIES: std::ops::Range<usize> = 4..6;
const BUTTON_ENTRY_LENGTH: usize = 2;

/// Body offset of the TWS-connected flag shared by the family's state layout.
const TWS_CONNECTED: usize = 1;
/// Body offset of the gaming-mode flag in the measured layout.
pub const A3945_GAMING_MODE: usize = 68;
/// Body offset of the wearing-detection flag in the measured layout.
pub const A3945_WEARING_DETECTION: usize = 67;
const CASE_BATTERY: usize = 69;

const SERIAL: std::ops::Range<usize> = 16..32;
const FIRMWARE_LEFT: std::ops::Range<usize> = 6..11;
const FIRMWARE_RIGHT: std::ops::Range<usize> = 11..16;
const BATTERY_LEFT: usize = 2;
const BATTERY_RIGHT: usize = 3;
const BATTERY_SCALE: u8 = 5;
const CASE_SCALE: u8 = 5;
const EQUALIZER_CHANNELS: usize = 2;
/// Length of the two-channel equalizer write body.
const EQUALIZER_WRITE_LENGTH: usize = 2 + EQUALIZER_BANDS * EQUALIZER_CHANNELS;

/// Reads the model-specific serial from the state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the body is the complete measured A3945 state.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::A3945) {
        return Err(ModelError::UnknownModel);
    }
    let (equalizer_left, equalizer_right) = equalizer_settings(body);
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3945,
        battery_charging: None,
        battery_charging_left: Some(battery_charging(body[4])),
        battery_charging_right: Some(battery_charging(body[5])),
        volume: None,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[BATTERY_LEFT], BATTERY_SCALE, 0)?,
            right: battery_percent(body[BATTERY_RIGHT], BATTERY_SCALE, 0)?,
            case: battery_percent(body[CASE_BATTERY], CASE_SCALE, 0)?,
        },
        sound_mode: None,
        sound_mode_controls: None,
        equalizer: equalizer_left.or(equalizer_right),
        equalizer_left,
        equalizer_right,
        tws_connected: Some(body[TWS_CONNECTED] == 1),
        host_device: host_device(body),
        family_buttons: buttons(body),
        buttons: None,
        touch_tone: touch_tone(body),
        side_tone: None,
        wearing_detection: wearing_detection(body),
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        ldac: None,
        voice_prompt: None,
        dual_connections: None,
        gaming_mode: match body[A3945_GAMING_MODE] {
            0 => Some(false),
            1 => Some(true),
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

/// Reads the two channel curves the measured state carries separately.
///
/// A channel whose band block starts with the absent marker reports no curve.
/// The public [`DeviceState::equalizer`] keeps the first confirmed channel.
fn equalizer_settings(body: &[u8]) -> (Option<EqualizerSetting>, Option<EqualizerSetting>) {
    let Some(preset_id) = body
        .get(A3945_EQUALIZER_PRESET)
        .and_then(|preset| preset.try_into().ok())
    else {
        return (None, None);
    };
    let preset_id = u16::from_le_bytes(preset_id);
    let left = body
        .get(A3945_EQUALIZER_LEFT_BANDS)
        .and_then(|bands| equalizer_channel(preset_id, bands));
    let right = body
        .get(A3945_EQUALIZER_RIGHT_BANDS)
        .and_then(|bands| equalizer_channel(preset_id, bands));
    (left, right)
}

fn equalizer_channel(preset_id: u16, bands: &[u8]) -> Option<EqualizerSetting> {
    let bands: [u8; EQUALIZER_BANDS] = bands.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id,
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads the six button entries in their measured parse order.
///
/// The double and long presses use the TWS low-bits action pair; the two single
/// presses use one action id, matching the legacy registration.
fn buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let entries: [u8; 6 * BUTTON_ENTRY_LENGTH] = body.get(A3945_BUTTONS)?.try_into().ok()?;
    let mut configuration = FamilyButtonConfiguration::new();
    for (index, button) in BUTTON_ORDER.iter().enumerate() {
        let enabled = entries[index * BUTTON_ENTRY_LENGTH] == 1;
        let action = entries[index * BUTTON_ENTRY_LENGTH + 1];
        let status = if SINGLE_PRESS_ENTRIES.contains(&index) {
            FamilyButtonStatus {
                enabled: Some(enabled),
                tws_enabled: None,
                connected_action: action,
                disconnected_action: action,
            }
        } else {
            FamilyButtonStatus::tws_low_bits(Some(enabled), action)
        };
        configuration.set(*button, status);
    }
    Some(configuration)
}

/// Reads the touch-tone flag; an unrecognized byte is not a confirmed value.
fn touch_tone(body: &[u8]) -> Option<bool> {
    match body.get(A3945_TOUCH_TONE)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the wearing-detection flag; an unrecognized byte is not a confirmed
/// value, so it cannot confirm a write.
fn wearing_detection(body: &[u8]) -> Option<bool> {
    match body.get(A3945_WEARING_DETECTION)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Builds the legacy `02 81` equalizer write: the preset followed by the
/// requested curve twice, once for each channel.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if state.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    // The legacy TWS module ignores equalizer changes while the earbuds are not
    // connected to each other, so the session refuses the write instead.
    if state[TWS_CONNECTED] != 1 {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let curve: [u8; EQUALIZER_BANDS] = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    for _ in 0..EQUALIZER_CHANNELS {
        body.extend_from_slice(&curve);
    }
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}
