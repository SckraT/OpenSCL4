use crate::{
    AUTO_POWER_OFF_DURATION_COUNT, AmbientNoiseCancelingMode, AutoPowerOff, BatteryLevels, Button,
    ButtonConfiguration, ButtonStatus, DeviceState, EqualizerSetting, Gesture, HostDevice,
    ModelDriver, ModelError, SettingsSnapshot, SoundMode, SoundModeControls, battery_charging,
    battery_percent, optional_bool,
};

/// Body length of the measured A3031 state.
pub const STATE_LENGTH: usize = 44;
/// Body offsets of the TWS status in the measured layout.
pub const A3031_TWS_STATUS: std::ops::Range<usize> = 0..2;
/// Body offset of the host device in the measured TWS status.
pub const A3031_HOST_DEVICE: usize = 0;
/// Body offset of the TWS-connected flag in the measured layout.
pub const A3031_TWS_CONNECTED: usize = 1;
/// Body offsets of the sound mode and its controls in the measured layout.
pub const A3031_SOUND_MODE_FIELDS: std::ops::Range<usize> = 36..40;
/// Body offsets of the equalizer preset id in the measured layout.
pub const A3031_EQUALIZER_PRESET: std::ops::Range<usize> = 6..8;
/// Body offsets of the two equalizer channels in the measured layout.
pub const A3031_EQUALIZER_CHANNEL_1: std::ops::Range<usize> = 8..16;
/// Body offsets of the second equalizer channel in the measured layout.
pub const A3031_EQUALIZER_CHANNEL_2: std::ops::Range<usize> = 16..24;
/// Body offsets of the six reported button statuses.
pub const A3031_BUTTONS: std::ops::Range<usize> = 24..36;
/// Body offset of the side-tone flag in the measured layout.
pub const A3031_SIDE_TONE: usize = 40;
/// Body offset of the touch-tone flag in the measured layout.
pub const A3031_TOUCH_TONE: usize = 41;
/// Body offsets of the auto power off value in the measured layout.
pub const A3031_AUTO_POWER_OFF: std::ops::Range<usize> = 42..44;

/// The noise-canceling sub-modes the legacy A3031 driver registers
/// (`a3031.rs`, `AvailableSoundModes::noise_canceling_modes`).
///
/// The table order is the legacy build order, not the wire order.
pub const AMBIENT_NOISE_CANCELING_MODES: &[AmbientNoiseCancelingMode] = &[
    AmbientNoiseCancelingMode::Transport,
    AmbientNoiseCancelingMode::Indoor,
    AmbientNoiseCancelingMode::Outdoor,
];

/// The action ids the legacy `COMMON_SETTINGS` table offers for every gesture.
///
/// The official application also offers the gaming-mode id 9 only for gestures
/// whose table includes it; the A3031 driver uses the shared table without it.
const BUTTON_ACTIONS: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];

/// Whether the legacy A3031 action table offers an action id.
pub fn button_action_supported(action: u8) -> bool {
    BUTTON_ACTIONS.contains(&action)
}

/// The six (button, gesture) entries of the measured button block, in order.
const BUTTON_ORDER: [(Button, Gesture); crate::BUTTON_COUNT] = [
    (Button::Left, Gesture::Double),
    (Button::Left, Gesture::Long),
    (Button::Right, Gesture::Double),
    (Button::Right, Gesture::Long),
    (Button::Left, Gesture::Single),
    (Button::Right, Gesture::Single),
];

const BATTERY_LEVELS: std::ops::Range<usize> = 2..4;
const SOUND_MODE: usize = A3031_SOUND_MODE_FIELDS.start;
const SOUND_MODE_CONTROLS: std::ops::Range<usize> = 37..40;
const BATTERY_SCALE: u8 = 5;
/// Number of bands carried by each of the two channel blocks.
const EQUALIZER_BANDS_PER_CHANNEL: usize = 8;
/// Length of the `02 81` body: the preset and both channel blocks.
const EQUALIZER_WRITE_LENGTH: usize = 2 + 2 * EQUALIZER_BANDS_PER_CHANNEL;

/// Whether the state response has the measured length.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if !has_confirmed_layout(body) {
        return Err(ModelError::IncompleteState);
    }
    let host_device = match body[A3031_HOST_DEVICE] {
        0 => HostDevice::Left,
        1 => HostDevice::Right,
        _ => return Err(ModelError::InvalidTwsStatus),
    };
    let sound_mode = SoundMode::decode(body[SOUND_MODE])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    let [noise_canceling, transparency, custom] = body
        .get(SOUND_MODE_CONTROLS)
        .and_then(|controls| controls.try_into().ok())
        .ok_or(ModelError::IncompleteState)?;
    if noise_canceling > 3 || transparency > 1 {
        return Err(ModelError::UnknownSoundMode);
    }
    let custom = if custom == u8::MAX {
        custom
    } else {
        custom.min(10)
    };
    // The legacy equalizer setting is unavailable while TWS is disconnected.
    // The stereo write sets the same curve on both channels, so a read-back
    // keeps both channel curves separately. A byte outside the measured values
    // is not a confirmed disconnection and stays unknown.
    let tws_connected = optional_bool(body[A3031_TWS_CONNECTED]);
    let tws_flag = tws_connected == Some(true);
    let (equalizer_left, equalizer_right) = if tws_flag {
        (
            equalizer_channel(body, A3031_EQUALIZER_CHANNEL_1),
            equalizer_channel(body, A3031_EQUALIZER_CHANNEL_2),
        )
    } else {
        (None, None)
    };
    // The public snapshot keeps the first confirmed channel.
    let equalizer = equalizer_left.or(equalizer_right);
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3031,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[BATTERY_LEVELS.start], BATTERY_SCALE, 0)?,
            right: battery_percent(body[BATTERY_LEVELS.start + 1], BATTERY_SCALE, 0)?,
            case: None,
        },
        battery_charging: None,
        battery_charging_left: Some(battery_charging(body[BATTERY_LEVELS.start + 2])),
        battery_charging_right: Some(battery_charging(body[BATTERY_LEVELS.start + 3])),
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::Ambient([
            noise_canceling,
            transparency,
            custom,
        ])),
        equalizer,
        equalizer_left,
        equalizer_right,
        tws_connected,
        host_device: Some(host_device),
        buttons: Some(decode_buttons(body, tws_flag)),
        family_buttons: None,
        touch_tone: optional_bool(body[A3031_TOUCH_TONE]),
        side_tone: optional_bool(body[A3031_SIDE_TONE]),
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        gaming_mode: None,
        auto_power_off: auto_power_off(body),
        case_features: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: None,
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
        firmware_device: None,
        firmware_left: None,
        firmware_right: None,
        firmware_case: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot::default(),
        paired: None,
    })
}

/// Reads the six reported button statuses in the legacy parse order.
///
/// A gesture whose enabled flag or selected action byte is outside the known
/// legacy values is reported as unknown, not as a disabled or default action.
fn decode_buttons(body: &[u8], tws_connected: bool) -> ButtonConfiguration {
    let mut buttons = ButtonConfiguration::empty();
    for (button, gesture) in BUTTON_ORDER {
        if let Some(status) = decode_button(body, button, gesture, tws_connected) {
            buttons.set(button, gesture, status);
        }
    }
    buttons
}

fn decode_button(
    body: &[u8],
    button: Button,
    gesture: Gesture,
    tws_connected: bool,
) -> Option<ButtonStatus> {
    let position = gesture.index(button)?;
    let start = A3031_BUTTONS.start + 2 * position;
    let enabled = match *body.get(start)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let action_byte = *body.get(start + 1)?;
    if gesture == Gesture::Double || gesture == Gesture::Long {
        // The legacy byte packs the connected action in the low nibble and the
        // disconnected action in the high one.
        let connected = action_byte & 0x0F;
        let disconnected = action_byte >> 4;
        let selected = if tws_connected {
            connected
        } else {
            disconnected
        };
        button_action_supported(selected)
            .then(|| ButtonStatus::new(Some(enabled), action_byte, true))
    } else {
        button_action_supported(action_byte)
            .then(|| ButtonStatus::new(Some(enabled), action_byte, false))
    }
}

/// Reads the curve of one channel. A band block that starts with the absent
/// marker reports no curve. The shared curve keeps the fixed invisible bands at
/// zero, as the legacy TWS preset settings do.
fn equalizer_channel(body: &[u8], bands: std::ops::Range<usize>) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3031_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; EQUALIZER_BANDS_PER_CHANNEL] = body.get(bands)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    let mut volume_adjustments = [0; crate::EQUALIZER_BANDS];
    for (gain, byte) in volume_adjustments.iter_mut().zip(bands) {
        *gain = EqualizerSetting::band_gain(byte);
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments,
    })
}

/// Reads auto power off only when the flag and the duration index are
/// recognized. A value outside the model's duration table is not a confirmed
/// setting and must not be repeated in a write.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let enabled = match body[A3031_AUTO_POWER_OFF.start] {
        0 => false,
        1 => true,
        _ => return None,
    };
    let duration = body[A3031_AUTO_POWER_OFF.start + 1];
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// Builds the two-channel eight-band equalizer write.
///
/// The legacy TWS equalizer applies the same curve to both channels, and the
/// session exposes only the first one. The write is unavailable while TWS is
/// disconnected, matching the legacy setting handler, and a stereo write is
/// refused before transmission when either channel curve is absent: a read-back
/// could not confirm both channels.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if !has_confirmed_layout(state) {
        return Err(ModelError::IncompleteState);
    }
    if state[A3031_TWS_CONNECTED] != 1
        || state[A3031_EQUALIZER_CHANNEL_1.start] == u8::MAX
        || state[A3031_EQUALIZER_CHANNEL_2.start] == u8::MAX
    {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if !setting.is_writable()
        || setting.volume_adjustments[EQUALIZER_BANDS_PER_CHANNEL..]
            .iter()
            .any(|gain| *gain != 0)
    {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let bands = setting.volume_adjustments[..EQUALIZER_BANDS_PER_CHANNEL]
        .iter()
        .map(|gain| EqualizerSetting::band_byte(*gain))
        .collect::<Vec<_>>();
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    body.extend_from_slice(&bands);
    body.extend_from_slice(&bands);
    Ok(body)
}
