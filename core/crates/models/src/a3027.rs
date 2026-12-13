use crate::{
    AmbientNoiseCancelingMode, BatteryLevels, DeviceState, FirmwareVersion, ModelDriver,
    ModelError, RedactedSerial, SettingsSnapshot, SoundMode, SoundModeControls, a3028,
    battery_charging, battery_percent, optional_bool,
};

/// Body length of the measured A3027/A3030 state without the optional touch flag.
pub const STATE_LENGTH: usize = 61;
/// Body length of the same state with the documented optional touch flag.
pub const STATE_LENGTH_WITH_TOUCH: usize = 62;
/// Body offset of the wearing-detection flag in the measured layout.
pub const A3027_WEARING_DETECTION: usize = 60;

/// The noise-canceling sub-modes the legacy A3027/A3030 driver registers
/// (`a3027.rs`, `AvailableSoundModes::noise_canceling_modes`).
///
/// The table order is the legacy build order, not the wire order.
pub const AMBIENT_NOISE_CANCELING_MODES: &[AmbientNoiseCancelingMode] = &[
    AmbientNoiseCancelingMode::Transport,
    AmbientNoiseCancelingMode::Indoor,
    AmbientNoiseCancelingMode::Outdoor,
];

const SOUND_MODE: usize = a3028::A3028_SOUND_MODE_FIELDS.start;
const SOUND_MODE_CONTROLS: std::ops::Range<usize> = 36..39;
const FIRMWARE: std::ops::Range<usize> = 39..44;
const SERIAL: std::ops::Range<usize> = 44..60;
const BATTERY_SCALE: u8 = 5;

/// Reads the model-specific serial from the measured state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the state response has one of the two documented lengths.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    matches!(body.len(), STATE_LENGTH | STATE_LENGTH_WITH_TOUCH)
}

pub fn decode_state(model: ModelDriver, body: &[u8]) -> Result<DeviceState, ModelError> {
    if !has_confirmed_layout(body) {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(model) {
        return Err(ModelError::UnknownModel);
    }
    let sound_mode = SoundMode::decode(body[SOUND_MODE])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    let [noise_canceling, transparency, custom] = body
        .get(SOUND_MODE_CONTROLS)
        .and_then(|controls| controls.try_into().ok())
        .ok_or(ModelError::IncompleteState)?;
    // Legacy `SoundModes::take` accepts the documented ANC and transparency
    // values and clamps the unexposed custom value.
    if noise_canceling > 3 || transparency > 1 {
        return Err(ModelError::UnknownSoundMode);
    }
    let custom = if custom == u8::MAX {
        custom
    } else {
        custom.min(10)
    };
    // The legacy pair writes one eight-band block, so the shared snapshot is
    // the only confirmed channel.
    let equalizer = a3028::equalizer_setting(body);
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model,
        battery: BatteryLevels {
            device: battery_percent(body[0], BATTERY_SCALE, 0)?,
            left: None,
            right: None,
            case: None,
        },
        battery_charging: Some(battery_charging(body[1])),
        battery_charging_left: None,
        battery_charging_right: None,
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::Ambient([
            noise_canceling,
            transparency,
            custom,
        ])),
        equalizer,
        equalizer_left: equalizer,
        equalizer_right: None,
        tws_connected: None,
        host_device: None,
        buttons: None,
        family_buttons: None,
        touch_tone: None,
        side_tone: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        gaming_mode: None,
        auto_power_off: None,
        case_features: None,
        ldac: None,
        voice_prompt: None,
        // The legacy parser treats every non-one byte as `false`; an
        // unrecognized value is not a confirmed setting and must not be written
        // back, so it stays unknown.
        wearing_detection: optional_bool(body[A3027_WEARING_DETECTION]),
        dual_connections: None,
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
        firmware_device: FirmwareVersion::parse(&body[FIRMWARE])?,
        firmware_left: None,
        firmware_right: None,
        firmware_case: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot::default(),
        paired: None,
    })
}

/// Builds the single-channel eight-band equalizer write; the shared fixed bands
/// must stay zero.
pub fn equalizer_write_body(
    setting: crate::EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    a3028::equalizer_write(setting, state).map(|write| write.into_parts().1)
}
