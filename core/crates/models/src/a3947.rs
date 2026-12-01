use crate::{
    AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff, BatteryLevels, DeviceState, EqualizerSetting,
    FamilyButton, FamilyButtonConfiguration, FamilyButtonStatus, FirmwareVersion, ModelDriver,
    ModelError, RedactedSerial, SettingsSnapshot, battery_percent,
};

/// Body length of the measured Liberty 4 NC state.
///
/// The measured response is kept whole: the legacy parser tolerates its final
/// byte without mapping it to a field, so the confirmed layout keeps it too. A
/// response that only carries the parsed prefix is not a variant the device was
/// measured to send.
pub const STATE_LENGTH: usize = 159;
const BATTERY_SCALE: u8 = 5;
const SERIAL: std::ops::Range<usize> = 16..32;
const FIRMWARE_LEFT: std::ops::Range<usize> = 6..11;
const FIRMWARE_RIGHT: std::ops::Range<usize> = 11..16;
const CASE_BATTERY: usize = 139;
/// Body offsets of the seven extended sound-mode fields.
pub const A3947_SOUND_MODE_FIELDS: std::ops::Range<usize> = 126..133;
/// Body offsets of the eight button statuses (enabled byte, action byte).
pub const A3947_BUTTONS: std::ops::Range<usize> = 109..125;
/// The measured Liberty 4 NC gaming-mode write command.
pub const A3947_GAMING_MODE_COMMAND: [u8; 2] = [0x10, 0x85];
/// Body offset of the measured gaming-mode flag.
pub const A3947_GAMING_MODE: usize = 143;
/// Body offset of the auto power off flag and duration index.
pub const A3947_AUTO_POWER_OFF: std::ops::Range<usize> = 154..156;
/// Body offsets of the equalizer preset id.
pub const A3947_EQUALIZER_PRESET: std::ops::Range<usize> = 37..39;
/// Body offsets of both equalizer channels.
pub const A3947_EQUALIZER_BANDS: std::ops::Range<usize> = 39..59;
/// Length of the measured equalizer write body.
const EQUALIZER_WRITE_LENGTH: usize = 93;

/// Parse order of the eight measured button entries.
///
/// The legacy registration lists the long presses before the triple presses,
/// unlike the canonical [`FamilyButton`] order the shared container uses.
const BUTTON_ORDER: [FamilyButton; 8] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
];
const BUTTON_ENTRY_LENGTH: usize = 2;

const HEAR_ID_MUSIC_GENRE: usize = 106;
const HEAR_ID_VOLUME: std::ops::Range<usize> = 61..81;
const HEAR_ID_TIME: std::ops::Range<usize> = 81..85;
const HEAR_ID_TYPE: usize = 85;
const HEAR_ID_CUSTOM: std::ops::Range<usize> = 86..106;

/// Reads the model-specific serial from the measured state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Decodes the measured Liberty 4 NC state.
pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::A3947) {
        return Err(ModelError::UnknownModel);
    }
    let (equalizer_left, equalizer_right) = equalizer_settings(body);
    let (sound_mode, extended_sound_modes) =
        super::decode_extended_sound_modes(ModelDriver::A3947, body)?;
    Ok(DeviceState {
        model: ModelDriver::A3947,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[2], BATTERY_SCALE, 0)?,
            right: battery_percent(body[3], BATTERY_SCALE, 0)?,
            case: battery_percent(body[CASE_BATTERY], BATTERY_SCALE, 0)?,
        },
        battery_charging: None,
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: None,
        equalizer: equalizer_left.or(equalizer_right),
        equalizer_left,
        equalizer_right,
        // An unrecognized status byte is not a confirmed disconnected link.
        tws_connected: match body[1] {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        host_device: None,
        buttons: None,
        family_buttons: buttons(body),
        touch_tone: None,
        side_tone: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        gaming_mode: match body[A3947_GAMING_MODE] {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        auto_power_off: auto_power_off(body),
        case_features: None,
        spatial_audio: None,
        sound_leak_compensation: None,
        case_language: None,
        press_sensitivity: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: None,
        dual_connections: None,
        extended_sound_modes: Some(extended_sound_modes),
        anc_personalized_to_ear_canal: None,
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[FIRMWARE_LEFT])?,
        firmware_right: FirmwareVersion::parse(&body[FIRMWARE_RIGHT])?,
        firmware_case: None,
        settings: SettingsSnapshot::default(),
        paired: None,
    })
}

/// Reads the eight measured button entries in the legacy parse order.
///
/// The legacy registration packs the connected and disconnected enabled flags
/// into the first byte of each entry, so the write state the setting handler
/// compares is kept.
fn buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let entries: [u8; 8 * BUTTON_ENTRY_LENGTH] = body.get(A3947_BUTTONS)?.try_into().ok()?;
    let mut configuration = FamilyButtonConfiguration::new();
    for (index, button) in BUTTON_ORDER.iter().enumerate() {
        configuration.set(
            *button,
            FamilyButtonStatus::tws_low_bits_with_flags(
                entries[index * BUTTON_ENTRY_LENGTH],
                entries[index * BUTTON_ENTRY_LENGTH + 1],
            ),
        );
    }
    Some(configuration)
}

/// Reads both equalizer channels. A band block that starts with the absent
/// marker reports no curve for that channel.
fn equalizer_settings(body: &[u8]) -> (Option<EqualizerSetting>, Option<EqualizerSetting>) {
    let Some(preset) = body
        .get(A3947_EQUALIZER_PRESET)
        .and_then(|preset| <[u8; 2]>::try_from(preset).ok())
    else {
        return (None, None);
    };
    let Some(blocks) = body.get(A3947_EQUALIZER_BANDS) else {
        return (None, None);
    };
    (
        equalizer_channel(preset, blocks.get(..crate::EQUALIZER_BANDS)),
        equalizer_channel(preset, blocks.get(crate::EQUALIZER_BANDS..)),
    )
}

/// Reads one channel's band block. A block that starts with the absent marker
/// reports no curve.
fn equalizer_channel(preset: [u8; 2], block: Option<&[u8]>) -> Option<EqualizerSetting> {
    let bands: [u8; crate::EQUALIZER_BANDS] = block?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads auto power off only when both the flag and the duration index are
/// recognized.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let enabled = match body[A3947_AUTO_POWER_OFF.start] {
        0 => false,
        1 => true,
        _ => return None,
    };
    let duration = body[A3947_AUTO_POWER_OFF.start + 1];
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// Builds the measured equalizer write body.
///
/// The write carries both channels with the requested curve, keeps the hear-id
/// block of the fresh state with hear-id disabled so the curve is in effect, and
/// repeats the requested curve after the DRC transform as the active curve.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if state.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if state[1] != 1 {
        // The legacy TWS equalizer module is unavailable while the earbuds are
        // not both connected.
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let bands = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let active_curve =
        crate::apply_drc(setting.volume_adjustments).map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    // The legacy structure keeps the one-byte music genre followed by a zero.
    body.extend_from_slice(&[state[HEAR_ID_MUSIC_GENRE], 0]);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&[0, 0]);
    // The measured write disables hear id so the requested curve takes effect.
    body.push(0);
    body.extend_from_slice(&state[HEAR_ID_VOLUME]);
    body.extend_from_slice(&state[HEAR_ID_TIME]);
    body.push(state[HEAR_ID_TYPE]);
    body.extend_from_slice(&state[HEAR_ID_CUSTOM]);
    body.extend_from_slice(&active_curve);
    body.extend_from_slice(&active_curve);
    body.push(0);
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}
