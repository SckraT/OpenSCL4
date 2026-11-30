use crate::{
    BatteryLevels, DeviceState, FirmwareVersion, ModelDriver, ModelError, RedactedSerial,
    SettingsSnapshot, battery_percent,
};

/// Body length of the measured A3949 pilot state.
pub const STATE_LENGTH: usize = 88;
const BATTERY_SCALE: u8 = 5;

/// Body offset of the measured A3949 gaming-mode flag.
pub const A3949_GAMING_MODE: usize = 71;

pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[16..32])
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if !state_serial(body)?.identifies(ModelDriver::A3949) {
        return Err(ModelError::UnknownModel);
    }
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3949,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[2], BATTERY_SCALE, 0)?,
            right: battery_percent(body[3], BATTERY_SCALE, 0)?,
            case: None,
        },
        battery_charging: None,
        volume: None,
        sound_mode: None,
        sound_mode_controls: None,
        equalizer: None,
        equalizer_left: None,
        equalizer_right: None,
        tws_connected: None,
        host_device: None,
        buttons: None,
        family_buttons: None,
        touch_tone: None,
        side_tone: None,
        gaming_mode: match (body.len(), body[A3949_GAMING_MODE]) {
            (STATE_LENGTH, 0) => Some(false),
            (STATE_LENGTH, 1) => Some(true),
            _ => None,
        },
        auto_power_off: None,
        case_features: None,
        voice_prompt: None,
        ldac: None,
        wearing_detection: None,
        dual_connections: None,
        spatial_audio: None,
        sound_leak_compensation: None,
        case_language: None,
        press_sensitivity: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[6..11])?,
        firmware_right: FirmwareVersion::parse(&body[11..16])?,
        firmware_case: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        settings: SettingsSnapshot::default(),
        paired: None,
    })
}
