//! Drivers for the dual-battery models with a conditional peer list.
//!
//! The layouts and write formats come from the legacy drivers in
//! `lib/src/devices/soundcore/{a3330,a3388,a3876,d1101}` and their shared
//! modules. The measured bodies are documented in `core/data/README.md`.

use std::ops::Range;

use crate::{
    AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff, BUTTON_GESTURES, BatteryLevels, Button,
    ColorfulLights, ColorfulLightsMode, DeviceState, EqualizerSetting, FirmwareVersion, Gesture,
    HostDevice, ModelDriver, ModelError, PairedButtonConfiguration, PairedButtonStatus,
    PairedState, RedactedSerial, RgbColor, SettingsSnapshot, TwsStatus, battery_percent,
    button_index,
};

/// Serial offset shared by the four measured state layouts.
const SERIAL: Range<usize> = 14..30;
/// Ten-step battery scale with a one-step offset.
const BATTERY_SCALE_TEN: (u8, u8) = (10, 1);
/// The five-step scale of the A3330.
const BATTERY_SCALE_FIVE: (u8, u8) = (5, 0);

/// Action ids of the legacy `COMMON_ACTIONS_WITHOUT_SOUND_MODES` table.
const COMMON_ACTIONS_WITHOUT_SOUND_MODES: &[u8] = &[0, 1, 2, 3, 5, 6];
/// Action ids of the legacy `COMMON_ACTIONS_MINIMAL` table.
const COMMON_ACTIONS_MINIMAL: &[u8] = &[0, 1, 2, 3, 6];
/// Action ids of the legacy A3876 `BUTTON_ACTIONS` table.
const A3876_ACTIONS: &[u8] = &[0, 1, 2, 3, 5, 6, 14];
/// Action ids of the legacy D1101 `MULTI_PRESS_ACTIONS` table.
const D1101_MULTI_PRESS_ACTIONS: &[u8] = &[2, 3, 5, 6];
/// Action ids of the legacy D1101 `LONG_PRESS_ACTIONS` table.
const D1101_LONG_PRESS_ACTIONS: &[u8] = &[0, 1, 5];
/// Action ids of the legacy A3330 `DURING_CALL_BUTTON_ACTIONS` table.
pub const A3330_CALL_BUTTON_ACTIONS: &[u8] = &[0, 1];
/// Write command of the legacy A3330 call-button action table.
pub const CALL_BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x87];

/// One button entry of a model's legacy action table and its state offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonEntry {
    /// The earbud side whose button the entry configures.
    pub button: Button,
    /// The press gesture of the entry.
    pub gesture: Gesture,
    /// Body offset of the entry's packed TWS action byte.
    pub state_offset: usize,
    /// The button id byte of the legacy per-button write.
    pub button_id: u8,
    /// Action ids the legacy table offers for this gesture.
    pub actions: &'static [u8],
}

impl ButtonEntry {
    /// The first action of the legacy table, which is the reset default.
    pub fn default_action(self) -> u8 {
        self.actions[0]
    }
}

/// The button action block of a paired state layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonLayout {
    /// The entries in the order the legacy registration parses them.
    pub entries: &'static [ButtonEntry],
}

impl ButtonLayout {
    fn entry(self, button: Button, gesture: Gesture) -> Option<ButtonEntry> {
        self.entries
            .iter()
            .find(|entry| entry.button == button && entry.gesture == gesture)
            .copied()
    }

    /// Decodes the action bytes. An entry whose half carries an id outside the
    /// legacy table stays `None` and refuses writes; the `0xF` half is the known
    /// disabled marker.
    fn decode(self, body: &[u8]) -> Option<PairedButtonConfiguration> {
        let mut statuses: [Option<PairedButtonStatus>; BUTTON_GESTURES] = [None; BUTTON_GESTURES];
        for entry in self.entries {
            let raw = *body.get(entry.state_offset)?;
            let connected = decode_action_half(raw & 0x0F, entry.actions)?;
            let disconnected = decode_action_half(raw >> 4, entry.actions)?;
            statuses[button_index(entry.button, entry.gesture)] =
                Some(PairedButtonStatus::new(raw, connected, disconnected));
        }
        Some(PairedButtonConfiguration::new(statuses))
    }
}

/// Decodes one half of a packed action byte: the `0xF` marker is the known
/// disabled value and an id outside the legacy table is unknown.
fn decode_action_half(nibble: u8, actions: &[u8]) -> Option<Option<u8>> {
    if nibble == 0xF {
        Some(None)
    } else {
        actions.contains(&nibble).then_some(Some(nibble))
    }
}

/// Body offsets of the A3876 colorful-light block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorfulLightsOffsets {
    /// Offset of the enabled flag.
    pub enabled: usize,
    /// Offset of the brightness value.
    pub brightness: usize,
    /// Offset of the auto-off duration in minutes.
    pub auto_lights_off_minutes: usize,
    /// Offset of the light mode.
    pub mode: usize,
    /// Offsets of the red, green and blue color bytes.
    pub color: Range<usize>,
}

/// A measured state layout and the body offsets the virtual transport applies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairedLayout {
    /// Body length of the measured state capture.
    pub state_length: usize,
    /// Shortest body the legacy parser accepts.
    pub parsed_length: usize,
    /// Preset id of the equalizer curve.
    pub equalizer_preset: Range<usize>,
    /// First-channel band gains of the equalizer curve.
    pub equalizer_bands: Range<usize>,
    /// Second-channel band gains, when the state measures both channels
    /// separately. A layout with one measured curve leaves this `None`.
    pub equalizer_right_bands: Option<Range<usize>>,
    /// Number of equalizer channels the legacy state model carries. A single
    /// measured curve is repeated for both channels when this is two; the
    /// repeated channel is not a second measurement.
    pub equalizer_channels: u8,
    /// Inverted "disable all buttons" flag, when the model reports it.
    pub buttons_disabled: Option<usize>,
    /// Button action block, when the model reports configurable gestures.
    pub buttons: Option<ButtonLayout>,
    /// Second action block the model writes with its own command, when the
    /// legacy registration carries one (the A3330 call buttons).
    pub call_buttons: Option<ButtonLayout>,
    /// Colorful-light block, when the model reports the light settings.
    pub colorful_lights: Option<ColorfulLightsOffsets>,
    /// Volume-balance byte, when the model reports the value.
    pub volume_balance: Option<usize>,
    /// Gaming-mode flag, when the model reports it.
    pub gaming_mode: Option<usize>,
    /// Auto power off value, when the model reports it.
    pub auto_power_off: Option<Range<usize>>,
    /// LDAC flag, when the model reports it.
    pub ldac: Option<usize>,
    /// Touch-tone flag, when the model reports it.
    pub touch_tone: Option<usize>,
    /// Low-battery-prompt flag, when the model reports it.
    pub low_battery_prompt: Option<usize>,
    /// Voice-prompt flag, when the model reports it.
    pub voice_prompt: Option<usize>,
    /// Dual-connections enabled flag. Every layout of this family carries it.
    pub dual_connections_enabled: usize,
}

const A3330_BUTTONS: ButtonLayout = ButtonLayout {
    entries: &[
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Double,
            state_offset: 37,
            button_id: 0,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Double,
            state_offset: 38,
            button_id: 0,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Triple,
            state_offset: 39,
            button_id: 5,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Triple,
            state_offset: 40,
            button_id: 5,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Long,
            state_offset: 41,
            button_id: 1,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Long,
            state_offset: 42,
            button_id: 1,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
    ],
};
/// The A3330 call-button action block: the second legacy registration, parsed
/// from state body 63-66 and written with `04 87`.
const A3330_CALL_BUTTONS: ButtonLayout = ButtonLayout {
    entries: &[
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Double,
            state_offset: 63,
            button_id: 0,
            actions: A3330_CALL_BUTTON_ACTIONS,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Double,
            state_offset: 64,
            button_id: 0,
            actions: A3330_CALL_BUTTON_ACTIONS,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Long,
            state_offset: 65,
            button_id: 1,
            actions: A3330_CALL_BUTTON_ACTIONS,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Long,
            state_offset: 66,
            button_id: 1,
            actions: A3330_CALL_BUTTON_ACTIONS,
        },
    ],
};
const A3388_BUTTONS: ButtonLayout = ButtonLayout {
    entries: &[
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Double,
            state_offset: 37,
            button_id: 0,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Double,
            state_offset: 38,
            button_id: 0,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Triple,
            state_offset: 39,
            button_id: 5,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Triple,
            state_offset: 40,
            button_id: 5,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
    ],
};
const A3876_BUTTONS: ButtonLayout = ButtonLayout {
    entries: &[
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Single,
            state_offset: 59,
            button_id: 2,
            actions: COMMON_ACTIONS_MINIMAL,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Single,
            state_offset: 60,
            button_id: 2,
            actions: COMMON_ACTIONS_MINIMAL,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Double,
            state_offset: 61,
            button_id: 0,
            actions: A3876_ACTIONS,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Double,
            state_offset: 62,
            button_id: 0,
            actions: A3876_ACTIONS,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Triple,
            state_offset: 63,
            button_id: 5,
            actions: A3876_ACTIONS,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Triple,
            state_offset: 64,
            button_id: 5,
            actions: A3876_ACTIONS,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Long,
            state_offset: 65,
            button_id: 1,
            actions: A3876_ACTIONS,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Long,
            state_offset: 66,
            button_id: 1,
            actions: A3876_ACTIONS,
        },
    ],
};
const D1101_BUTTONS: ButtonLayout = ButtonLayout {
    entries: &[
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Single,
            state_offset: 43,
            button_id: 2,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Single,
            state_offset: 44,
            button_id: 2,
            actions: COMMON_ACTIONS_WITHOUT_SOUND_MODES,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Double,
            state_offset: 45,
            button_id: 0,
            actions: D1101_MULTI_PRESS_ACTIONS,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Double,
            state_offset: 46,
            button_id: 0,
            actions: D1101_MULTI_PRESS_ACTIONS,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Triple,
            state_offset: 47,
            button_id: 5,
            actions: D1101_MULTI_PRESS_ACTIONS,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Triple,
            state_offset: 48,
            button_id: 5,
            actions: D1101_MULTI_PRESS_ACTIONS,
        },
        ButtonEntry {
            button: Button::Left,
            gesture: Gesture::Long,
            state_offset: 49,
            button_id: 1,
            actions: D1101_LONG_PRESS_ACTIONS,
        },
        ButtonEntry {
            button: Button::Right,
            gesture: Gesture::Long,
            state_offset: 50,
            button_id: 1,
            actions: D1101_LONG_PRESS_ACTIONS,
        },
    ],
};

const A3330_LAYOUT: PairedLayout = PairedLayout {
    state_length: 70,
    parsed_length: 67,
    equalizer_preset: 50..52,
    equalizer_bands: 52..62,
    equalizer_right_bands: None,
    equalizer_channels: 1,
    buttons_disabled: Some(48),
    buttons: Some(A3330_BUTTONS),
    call_buttons: Some(A3330_CALL_BUTTONS),
    colorful_lights: None,
    volume_balance: None,
    gaming_mode: None,
    auto_power_off: None,
    ldac: None,
    touch_tone: Some(45),
    low_battery_prompt: Some(46),
    voice_prompt: None,
    dual_connections_enabled: 47,
};
const A3388_LAYOUT: PairedLayout = PairedLayout {
    state_length: 66,
    parsed_length: 62,
    equalizer_preset: 50..52,
    equalizer_bands: 52..62,
    equalizer_right_bands: None,
    equalizer_channels: 2,
    buttons_disabled: Some(48),
    buttons: Some(A3388_BUTTONS),
    call_buttons: None,
    colorful_lights: None,
    volume_balance: None,
    gaming_mode: None,
    auto_power_off: None,
    ldac: None,
    touch_tone: Some(45),
    low_battery_prompt: Some(46),
    voice_prompt: None,
    dual_connections_enabled: 47,
};
const A3876_LAYOUT: PairedLayout = PairedLayout {
    state_length: 94,
    parsed_length: 82,
    equalizer_preset: 36..38,
    equalizer_bands: 38..48,
    equalizer_right_bands: Some(48..58),
    equalizer_channels: 2,
    buttons_disabled: None,
    buttons: Some(A3876_BUTTONS),
    call_buttons: None,
    colorful_lights: Some(ColorfulLightsOffsets {
        enabled: 67,
        brightness: 68,
        auto_lights_off_minutes: 69,
        mode: 70,
        color: 71..74,
    }),
    volume_balance: Some(80),
    gaming_mode: Some(79),
    auto_power_off: Some(76..78),
    ldac: None,
    touch_tone: None,
    low_battery_prompt: None,
    voice_prompt: Some(75),
    dual_connections_enabled: 81,
};
const D1101_LAYOUT: PairedLayout = PairedLayout {
    state_length: 69,
    parsed_length: 58,
    equalizer_preset: 30..32,
    equalizer_bands: 32..42,
    equalizer_right_bands: None,
    equalizer_channels: 2,
    buttons_disabled: Some(54),
    buttons: Some(D1101_BUTTONS),
    call_buttons: None,
    colorful_lights: None,
    volume_balance: None,
    gaming_mode: None,
    auto_power_off: Some(55..57),
    ldac: Some(57),
    touch_tone: None,
    low_battery_prompt: Some(52),
    voice_prompt: None,
    dual_connections_enabled: 53,
};

/// Returns the measured layout of a dualWithPeers model.
pub const fn layout(model: ModelDriver) -> Option<PairedLayout> {
    match model {
        ModelDriver::A3330 => Some(A3330_LAYOUT),
        ModelDriver::A3388 => Some(A3388_LAYOUT),
        ModelDriver::A3876 => Some(A3876_LAYOUT),
        ModelDriver::D1101 => Some(D1101_LAYOUT),
        _ => None,
    }
}

/// Returns the button action table of a dualWithPeers model.
pub fn button_entries(model: ModelDriver) -> Option<&'static [ButtonEntry]> {
    layout(model)
        .and_then(|layout| layout.buttons)
        .map(|buttons| buttons.entries)
}

/// Returns the second (call-button) action table of a dualWithPeers model.
///
/// The A3330 is the only model of the family whose legacy driver registers a
/// second table; every other model returns `None`.
pub fn call_button_entries(model: ModelDriver) -> Option<&'static [ButtonEntry]> {
    layout(model)
        .and_then(|layout| layout.call_buttons)
        .map(|buttons| buttons.entries)
}

/// Whether the model's call-button table offers the action for one entry.
pub fn call_button_table_action_supported(
    model: ModelDriver,
    button: Button,
    gesture: Gesture,
    action: u8,
) -> bool {
    layout(model)
        .and_then(|layout| layout.call_buttons)
        .and_then(|buttons| buttons.entry(button, gesture))
        .is_some_and(|entry| entry.actions.contains(&action))
}

/// Whether the model's call-button table registers one side and gesture.
pub fn call_button_table_entry_supported(
    model: ModelDriver,
    button: Button,
    gesture: Gesture,
) -> bool {
    layout(model)
        .and_then(|layout| layout.call_buttons)
        .and_then(|buttons| buttons.entry(button, gesture))
        .is_some()
}

/// Whether the model's legacy table offers the action for one button gesture.
pub fn button_table_action_supported(
    model: ModelDriver,
    button: Button,
    gesture: Gesture,
    action: u8,
) -> bool {
    layout(model)
        .and_then(|layout| layout.buttons)
        .and_then(|buttons| buttons.entry(button, gesture))
        .is_some_and(|entry| entry.actions.contains(&action))
}

/// Reads the model-specific serial from the shared state offset.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < SERIAL.end {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the body is the full measured capture of the model.
pub fn has_confirmed_layout(model: ModelDriver, body: &[u8]) -> bool {
    layout(model).is_some_and(|layout| body.len() == layout.state_length)
}

/// Whether the body carries the parsed fields of the model.
fn has_parsed_layout(model: ModelDriver, body: &[u8]) -> bool {
    layout(model).is_some_and(|layout| body.len() >= layout.parsed_length)
}

/// Selects a model from a measured state body.
pub fn identify_state(body: &[u8]) -> Option<ModelDriver> {
    let serial = state_serial(body).ok()?;
    [
        ModelDriver::A3330,
        ModelDriver::A3388,
        ModelDriver::A3876,
        ModelDriver::D1101,
    ]
    .into_iter()
    .find(|model| has_confirmed_layout(*model, body) && serial.identifies(*model))
}

pub fn decode_state(model: ModelDriver, body: &[u8]) -> Result<DeviceState, ModelError> {
    let layout = layout(model).ok_or(ModelError::UnknownModel)?;
    if !has_parsed_layout(model, body) {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(model) {
        return Err(ModelError::UnknownModel);
    }
    let (scale, offset) = match model {
        ModelDriver::A3330 => BATTERY_SCALE_FIVE,
        _ => BATTERY_SCALE_TEN,
    };
    let (firmware_left, firmware_right) = dual_firmware(&body[4..14])?;
    let case = match model {
        ModelDriver::A3330 | ModelDriver::A3388 => battery_percent(body[35], scale, offset)?,
        _ => None,
    };
    let buttons_enabled = layout
        .buttons_disabled
        .and_then(|offset| inverted_flag(body[offset]));
    let gaming_mode = layout
        .gaming_mode
        .and_then(|offset| measured_flag(body[offset]));
    let auto_power_off = layout
        .auto_power_off
        .clone()
        .and_then(|range| auto_power_off(body, range));
    let ldac = layout.ldac.and_then(|offset| measured_flag(body[offset]));
    // The model-specific flags come from the measured layout offsets. A byte
    // outside the accepted values stays unknown instead of being reported as a
    // confirmed off value.
    let touch_tone = layout
        .touch_tone
        .and_then(|offset| measured_flag(body[offset]));
    let low_battery_prompt = layout
        .low_battery_prompt
        .and_then(|offset| measured_flag(body[offset]));
    let voice_prompt = layout
        .voice_prompt
        .and_then(|offset| measured_flag(body[offset]));
    let dual_connections_enabled = measured_flag(body[layout.dual_connections_enabled]);
    // The legacy `TwsStatus` parser accepts only 0 and 1 for the connection
    // flag, so any other byte leaves the connection status unknown instead of
    // reporting a confirmed disconnection.
    let tws_connected = measured_flag(body[1]);
    let tws = TwsStatus {
        connected: tws_connected,
        host: match body[0] {
            0 => HostDevice::Left,
            1 => HostDevice::Right,
            _ => return Err(ModelError::InvalidStateValue),
        },
    };
    let equalizer_left = equalizer_setting(body, &layout.equalizer_preset, &layout.equalizer_bands);
    let equalizer_right = match &layout.equalizer_right_bands {
        Some(range) => equalizer_setting(body, &layout.equalizer_preset, range),
        // The legacy state models of these single-curve layouts repeat the one
        // measured curve for both equalizer channels. The repeated channel is a
        // legacy state-model rule, not a second measurement, so a read-back
        // confirms an equalizer write through the measured curve only.
        None if layout.equalizer_channels > 1 => equalizer_left,
        None => None,
    };
    let buttons = layout.buttons.and_then(|buttons| buttons.decode(body));
    let call_buttons = layout.call_buttons.and_then(|buttons| buttons.decode(body));
    let colorful_lights = layout
        .colorful_lights
        .and_then(|offsets| decode_colorful_lights(body, offsets));
    let volume_balance = layout
        .volume_balance
        .and_then(|offset| body.get(offset).copied())
        .and_then(volume_balance);

    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[2], scale, offset)?,
            right: battery_percent(body[3], scale, offset)?,
            case,
        },
        battery_charging: None,
        battery_charging_left: None,
        battery_charging_right: None,
        volume: None,
        sound_mode: None,
        sound_mode_controls: None,
        equalizer: equalizer_left,
        equalizer_left,
        equalizer_right,
        tws_connected,
        host_device: Some(tws.host),
        buttons: None,
        family_buttons: None,
        touch_tone: None,
        side_tone: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        gaming_mode,
        auto_power_off,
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
        firmware_left,
        firmware_right,
        firmware_case: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot::default(),
        paired: Some(PairedState {
            tws,
            buttons_enabled,
            buttons,
            call_buttons,
            ldac,
            colorful_lights,
            volume_balance,
            low_battery_prompt,
            touch_tone,
            voice_prompt,
            dual_connections_enabled,
        }),
    })
}

/// Decodes a measured one-byte flag. A byte outside the measured values stays
/// unknown instead of being reported as a confirmed off value.
fn measured_flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Decodes the inverted "disable all buttons" flag of the paired layouts.
fn inverted_flag(byte: u8) -> Option<bool> {
    measured_flag(byte).map(|disabled| !disabled)
}

/// Reads auto power off only when both bytes are measured values and the
/// duration index is inside the model's four-entry table.
fn auto_power_off(body: &[u8], range: Range<usize>) -> Option<AutoPowerOff> {
    let enabled = measured_flag(body[range.start])?;
    let duration = body[range.start + 1];
    (duration < AUTO_POWER_OFF_DURATION_COUNT).then_some(AutoPowerOff { enabled, duration })
}

/// Reads one equalizer channel. A block starting with the absent marker reports
/// no curve.
fn equalizer_setting(
    body: &[u8],
    preset: &Range<usize>,
    bands: &Range<usize>,
) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(preset.clone())?.try_into().ok()?;
    let bands: [u8; 10] = body.get(bands.clone())?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Parses the two five-byte firmware strings of the paired state.
fn dual_firmware(
    bytes: &[u8],
) -> Result<(Option<FirmwareVersion>, Option<FirmwareVersion>), ModelError> {
    let left = FirmwareVersion::parse(&bytes[..5])?;
    let right = FirmwareVersion::parse(&bytes[5..])?;
    if left.is_none() && right.is_none() {
        return Err(ModelError::InvalidFirmware);
    }
    Ok((left, right))
}

/// Decodes the A3876 colorful-light block. A byte outside the legacy structure's
/// values stays unknown instead of being clamped or replaced by a default.
fn decode_colorful_lights(body: &[u8], offsets: ColorfulLightsOffsets) -> Option<ColorfulLights> {
    let enabled = measured_flag(*body.get(offsets.enabled)?);
    let brightness = body
        .get(offsets.brightness)
        .copied()
        .filter(|brightness| (1..=10).contains(brightness));
    let auto_lights_off_minutes = body
        .get(offsets.auto_lights_off_minutes)
        .copied()
        .filter(|minutes| (1..=120).contains(minutes));
    let mode = body
        .get(offsets.mode)
        .copied()
        .and_then(ColorfulLightsMode::decode);
    let [red, green, blue] = body.get(offsets.color.clone())?.try_into().ok()?;
    Some(ColorfulLights {
        enabled,
        brightness,
        auto_lights_off_minutes,
        mode,
        color: RgbColor { red, green, blue },
    })
}

/// Decodes the volume balance byte as the legacy structure does, accepting only
/// the six-step range around the neutral `100`. A byte outside the range is
/// unknown rather than a clamped value.
fn volume_balance(byte: u8) -> Option<i8> {
    (94..=106)
        .contains(&byte)
        .then(|| i8::try_from(byte).expect("94-106 fits in i8") - 100)
}

/// Builds an equalizer write body from the model's legacy builder.
///
/// The A3330 and A3876 repeat the adjusted curve as the DRC block; the A3388
/// and D1101 send the same curve for the left and right channels.
pub fn equalizer_write_body(
    model: ModelDriver,
    setting: EqualizerSetting,
) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let bands = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(22);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    body.extend_from_slice(&bands);
    match model {
        ModelDriver::A3330 | ModelDriver::A3876 => body.extend_from_slice(&drc_bands(bands)),
        ModelDriver::A3388 | ModelDriver::D1101 => body.extend_from_slice(&bands),
        _ => return Err(ModelError::InvalidEqualizerWrite),
    }
    Ok(body)
}

/// Applies the legacy DRC transform, which affects the first eight bands.
fn drc_bands(bands: [u8; 10]) -> [u8; 10] {
    let adjustments: [f64; 10] =
        bands.map(|byte| f64::from(EqualizerSetting::band_gain(byte)) / 10.0);
    const SMALLER_COEFFICIENT: f64 = 0.85;
    const LARGER_COEFFICIENT: f64 = 0.95;
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;
    const BAND_COEFFICIENTS: [[f64; 8]; 8] = [
        [
            1.26,
            -0.71 * SMALLER_COEFFICIENT,
            0.177,
            -0.0494,
            0.0345,
            -0.0197,
            0.0075,
            -0.00217,
        ],
        [
            -0.71 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            0.0,
            0.204,
            -0.068,
            0.045,
            -0.0235,
            0.0075,
        ],
        [
            0.177,
            -0.81 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            -0.81 * SMALLER_COEFFICIENT,
            0.208,
            -0.07,
            0.045,
            -0.0197,
        ],
        [
            -0.0494,
            0.204,
            0.0,
            1.73 * LARGER_COEFFICIENT,
            -0.82 * SMALLER_COEFFICIENT,
            0.208,
            -0.068,
            0.0345,
        ],
        [
            0.0345,
            -0.068,
            0.208,
            -0.82 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            0.0,
            0.204,
            -0.0494,
        ],
        [
            -0.0197,
            0.045,
            -0.07,
            0.208,
            -0.81 * SMALLER_COEFFICIENT,
            1.73 * LARGER_COEFFICIENT,
            -0.81 * SMALLER_COEFFICIENT,
            0.177,
        ],
        [
            0.0075,
            -0.0235,
            0.045,
            -0.068,
            0.204,
            0.0,
            1.83 * LARGER_COEFFICIENT,
            -0.71 * SMALLER_COEFFICIENT,
        ],
        [
            -0.00217,
            0.0075,
            -0.0197,
            0.0345,
            -0.0494,
            0.177,
            -0.71 * SMALLER_COEFFICIENT,
            1.5,
        ],
    ];
    let multiplied: [f64; 8] = std::array::from_fn(|band| {
        let coefficients = BAND_COEFFICIENTS[band];
        adjustments
            .iter()
            .take(8)
            .enumerate()
            .fold(0.0, |acc, (index, adjustment)| {
                if (band == 1 || band == 3) && index == 2 {
                    acc - lows_subtraction
                } else if (band == 4 || band == 6) && index == 5 {
                    acc - highs_subtraction
                } else {
                    acc + adjustment * coefficients[index]
                }
            })
    });
    // The transform only affects the first eight bands; the remaining band
    // values are the legacy defaults.
    let mut gains = [0_i16; 10];
    for (gain, value) in gains.iter_mut().zip(multiplied) {
        *gain = ((value / 10.0) * 10.0).round() as i16;
    }
    gains[9] = -120;
    gains.map(|gain| EqualizerSetting::band_byte(gain.clamp(-120, 134)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixed example of the legacy `set_equalizer_with_drc` test.
    const LEGACY_CURVE: [i16; 10] = [-60, 60, 23, 120, 22, -120, -4, 16, 0, -120];

    #[test]
    fn drc_transform_matches_the_legacy_eight_band_example() {
        let gains = LEGACY_CURVE.map(EqualizerSetting::band_byte);
        assert_eq!(
            drc_bands(gains),
            [109, 134, 112, 136, 123, 102, 126, 121, 120, 0]
        );
    }

    #[test]
    fn drc_transform_matches_the_legacy_a3876_custom_curve() {
        let gains = [0, 0, 0, 0, 0, 0, 0, 60, 0, 0_i16].map(EqualizerSetting::band_byte);
        assert_eq!(
            drc_bands(gains),
            [120, 120, 120, 120, 120, 121, 116, 129, 120, 0]
        );
    }

    /// Wire bytes of the shared rounding vector (gains plus 120).
    const ROUNDING_VECTOR_BYTES: [u8; 10] = [176, 70, 87, 157, 8, 116, 246, 106, 120, 0];
    /// Independent wire-byte expectations of the divide-then-scale step.
    const ROUNDED_VECTOR_BYTES: [u8; 10] = [129, 112, 115, 134, 102, 119, 141, 111, 120, 0];

    #[test]
    fn rounding_vector_uses_the_divide_then_scale_step() {
        // Band 6 accumulates to 20.499999999999996. Dividing by ten and
        // multiplying by ten turns it into 20.5, which rounds to 21 (byte 141).
        // A direct round would give 20 (byte 140); this records arithmetic,
        // not a device fault.
        let bytes = drc_bands(ROUNDING_VECTOR_BYTES);
        assert_eq!(bytes, ROUNDED_VECTOR_BYTES);
        assert_eq!(bytes[6], 141);
    }

    #[test]
    fn zero_curve_keeps_the_two_hidden_band_defaults() {
        // Byte 120 decodes to the neutral 0 dB gain. The hidden byte 9 still
        // becomes the minimum-gain default, byte 0.
        assert_eq!(
            drc_bands([120; 10]),
            [120, 120, 120, 120, 120, 120, 120, 120, 120, 0]
        );
    }

    #[test]
    fn shared_range_bounds_are_preserved() {
        // Byte 0 is the -120 minimum, byte 254 is the 134 maximum.
        assert_eq!(
            drc_bands([0; 10]),
            [110, 114, 113, 113, 113, 113, 113, 107, 120, 0]
        );
        assert_eq!(
            drc_bands([254; 10]),
            [131, 127, 128, 128, 128, 128, 128, 134, 120, 0]
        );
    }

    #[test]
    fn hidden_band_bytes_are_ignored_and_replaced_with_the_defaults() {
        let mut curve = ROUNDING_VECTOR_BYTES;
        curve[8] = 220;
        curve[9] = 230;
        assert_eq!(drc_bands(curve), ROUNDED_VECTOR_BYTES);
    }
}
