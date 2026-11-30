//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3062;
mod a3949;
mod dual_with_peers;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3062::{A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_SOUND_MODE_FIELDS};
pub use a3949::A3949_GAMING_MODE;
pub use dual_with_peers::{
    ButtonEntry, ButtonLayout, ColorfulLightsOffsets, PairedLayout, button_entries,
    button_table_action_supported, layout as paired_layout,
};

/// Probe for the firmware versions and the device identifier.
pub const IDENTITY_COMMAND: [u8; 2] = [0x01, 0x05];

/// Read the state of a device using the common state command.
pub const STATE_COMMAND: [u8; 2] = [0x01, 0x01];

/// Write the selected driver's sound-mode controls.
pub const SOUND_MODE_COMMAND: [u8; 2] = [0x06, 0x81];

/// Write the equalizer curve together with the hear-id controls that gate it.
pub const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];

/// Write the A3949 gaming-mode flag.
pub const GAMING_MODE_COMMAND: [u8; 2] = [0x01, 0x87];

/// Write the auto power off value of a model that reports its extra fields.
pub const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];

/// Write the LDAC flag of a model that reports it in its state.
pub const LDAC_COMMAND: [u8; 2] = [0x01, 0xFF];

/// Write the inverted "disable all buttons" flag of a model that reports it.
pub const BUTTONS_ENABLED_COMMAND: [u8; 2] = [0x10, 0x94];

/// Write one button gesture's action on a model with a legacy action table.
pub const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];

/// Reset every button action to the device defaults.
pub const BUTTON_RESET_COMMAND: [u8; 2] = [0x04, 0x82];

/// Write the colorful-lights enabled flag of the A3876.
pub const COLORFUL_LIGHTS_ENABLED_COMMAND: [u8; 2] = [0x0E, 0x87];

/// Write the colorful-lights brightness of the A3876.
pub const COLORFUL_LIGHTS_BRIGHTNESS_COMMAND: [u8; 2] = [0x0E, 0x82];

/// Write the colorful-lights auto-off duration of the A3876.
pub const COLORFUL_LIGHTS_AUTO_OFF_COMMAND: [u8; 2] = [0x0E, 0x84];

/// Write the colorful-lights color of the A3876.
pub const COLORFUL_LIGHTS_COLOR_COMMAND: [u8; 2] = [0x0E, 0x85];

/// Write the colorful-lights mode of the A3876.
pub const COLORFUL_LIGHTS_MODE_COMMAND: [u8; 2] = [0x0E, 0x86];

/// Write the volume balance of the A3876.
pub const VOLUME_BALANCE_COMMAND: [u8; 2] = [0x10, 0x8C];

const A3954_STATE_LENGTH: usize = 165;
const A3954_CASE_BATTERY: usize = 37;
const A3954_SOUND_MODE: usize = 125;

/// A driver selected from a checked identity response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelDriver {
    /// Soundcore Q30 / Life Q30 (A3028).
    A3028,
    /// Soundcore Life Tune (A3029).
    A3029,
    /// Soundcore Space One Pro.
    A3062,
    /// Soundcore C30i (A3330).
    A3330,
    /// Soundcore AeroClip (A3388).
    A3388,
    /// Soundcore V20i (A3876).
    A3876,
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty 4 Pro.
    A3954,
    /// Soundcore C50i (D1101).
    D1101,
}

impl ModelDriver {
    /// Selects a driver from a validated identity response.
    pub fn identify(body: &[u8]) -> Result<Self, ModelError> {
        registry::identify_identity(body)
    }

    /// Operations implemented in the new session for this model.
    pub const fn capabilities(self) -> Capabilities {
        Capabilities {
            positioned_sound_mode_write: matches!(self, Self::A3954),
            ambient_sound_mode_write: matches!(self, Self::A3028 | Self::A3029 | Self::A3062),
            equalizer_write: matches!(
                self,
                Self::A3028
                    | Self::A3029
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::D1101
            ),
            gaming_mode_write: matches!(self, Self::A3876 | Self::A3949),
            auto_power_off_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3876 | Self::D1101
            ),
            buttons_enabled_write: matches!(self, Self::A3330 | Self::A3388 | Self::D1101),
            button_configuration_write: matches!(
                self,
                Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101
            ),
            button_reset: matches!(self, Self::A3330 | Self::A3388 | Self::A3876),
            ldac_write: matches!(self, Self::D1101),
            case_battery: matches!(self, Self::A3330 | Self::A3388 | Self::A3954),
            colorful_lights: matches!(self, Self::A3876),
            colorful_lights_write: matches!(self, Self::A3876),
            volume_balance: matches!(self, Self::A3876),
            volume_balance_write: matches!(self, Self::A3876),
        }
    }

    /// Whether the legacy action table of a button gesture offers an action id.
    ///
    /// Each model registers its own table per gesture: the A3330 and A3388 share
    /// `COMMON_ACTIONS_WITHOUT_SOUND_MODES` for every gesture, the A3876 offers
    /// `BUTTON_ACTIONS` for double, triple and long presses and
    /// `COMMON_ACTIONS_MINIMAL` for single presses, and the D1101 offers
    /// `MULTI_PRESS_ACTIONS` for double and triple presses and
    /// `LONG_PRESS_ACTIONS` for long presses.
    pub fn button_action_supported(self, button: Button, gesture: Gesture, action: u8) -> bool {
        self.capabilities().button_configuration_write
            && dual_with_peers::button_table_action_supported(self, button, gesture, action)
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3062 => "A3062",
            Self::A3330 => "A3330",
            Self::A3388 => "A3388",
            Self::A3876 => "A3876",
            Self::A3949 => "A3949",
            Self::A3954 => "A3954",
            Self::D1101 => "D1101",
        }
    }

    /// Returns the request and reply command for the initial state.
    pub const fn state_command(self) -> [u8; 2] {
        STATE_COMMAND
    }

    /// Number of equalizer bands carried in the model's curve.
    pub const fn equalizer_bands(self) -> usize {
        match self {
            Self::A3028 | Self::A3029 => a3028::EQUALIZER_BAND_COUNT,
            _ => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3330 | Self::A3388 | Self::A3876 => [0x02, 0x83],
            Self::D1101 => [0x02, 0x81],
            _ => EQUALIZER_COMMAND,
        }
    }

    /// Whether the shared curve fits this model's wire and write format.
    pub fn equalizer_is_writable(self, setting: EqualizerSetting) -> bool {
        self.capabilities().equalizer_write
            && setting.is_writable()
            && setting.volume_adjustments[self.equalizer_bands()..]
                .iter()
                .all(|gain| *gain == 0)
    }

    /// The equalizer channels a fresh read-back must report after writing `setting`.
    ///
    /// Only channels the state measures separately are read-back evidence. The
    /// A3876 state reports both channels separately, so both are confirmed. The
    /// A3330 state reports one channel; the A3388 and D1101 states report one
    /// measured curve that their legacy state models repeat for both channels, so
    /// the repeated channel is a documented legacy rule rather than a second
    /// measurement and is not confirmed. Other drivers confirm through the single
    /// decoded curve.
    pub fn equalizer_expected_state(self, setting: EqualizerSetting) -> StereoEqualizer {
        let Some(layout) = dual_with_peers::layout(self) else {
            return StereoEqualizer {
                left: None,
                right: None,
            };
        };
        StereoEqualizer {
            left: Some(setting),
            // A second curve is confirmed only when the layout measures it
            // separately; the single-curve layouts repeat the first channel.
            right: layout.equalizer_right_bands.is_some().then_some(setting),
        }
    }

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        if dual_with_peers::layout(self).is_some() {
            return dual_with_peers::decode_state(self, body);
        }
        match self {
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
            _ => Err(ModelError::UnknownModel),
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3028 family needs the serial that selects its public code.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        if let Some(layout) = dual_with_peers::layout(self) {
            return (body.len() == layout.state_length
                && dual_with_peers::state_serial(body)
                    .is_ok_and(|serial| serial.identifies(self)))
            .then(|| self.decode_state(body).ok())
            .flatten();
        }
        let layout_matches = match self {
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
            _ => false,
        };
        let serial_matches = match self {
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3954 => a3954_state_serial_is_recognized(body),
            Self::A3062 | Self::A3949 => true,
            _ => false,
        };
        (layout_matches && serial_matches)
            .then(|| self.decode_state(body).ok())
            .flatten()
    }

    fn decode_a3954_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        if body.len() < A3954_STATE_LENGTH {
            return Err(ModelError::IncompleteState);
        }
        let battery = BatteryLevels {
            device: None,
            left: battery_percent(body[2], 100, 0)?,
            right: battery_percent(body[3], 100, 0)?,
            case: battery_percent(body[A3954_CASE_BATTERY], 10, 1)?,
        };
        let sound_mode = SoundMode::decode(body[A3954_SOUND_MODE])?;
        Ok(DeviceState {
            model: self,
            battery,
            sound_mode: Some(sound_mode),
            sound_mode_controls: Some(SoundModeControls::A3954(A3954SoundModeControls {
                position: body[A3954_SOUND_MODE + 1],
                airplane_mode: body[A3954_SOUND_MODE + 2],
                wind_noise_suppression: body[A3954_SOUND_MODE + 3] & 1 != 0,
            })),
            firmware_device: None,
            equalizer: None,
            equalizer_left: None,
            equalizer_right: None,
            tws_connected: None,
            gaming_mode: None,
            auto_power_off: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
            paired: None,
        })
    }

    /// Builds the driver's measured equalizer write body from a fresh state response.
    ///
    /// The write echoes the state's hear-id fields with hear-id disabled, so the
    /// requested curve is the one in effect. The A3028 family writes only its
    /// eight bands and has no hear-id block.
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<Vec<u8>, ModelError> {
        if dual_with_peers::layout(self).is_some() {
            return dual_with_peers::equalizer_write_body(self, setting);
        }
        match self {
            Self::A3028 | Self::A3029 => a3028::equalizer_write_body(setting, state),
            Self::A3062 => a3062::equalizer_write_body(setting, state),
            Self::A3949 | Self::A3954 => Err(ModelError::InvalidEqualizerWrite),
            _ => Err(ModelError::InvalidEqualizerWrite),
        }
    }
}

/// Implemented operations exposed by a model driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// The session can confirm writes of the sound mode and its scale position.
    pub positioned_sound_mode_write: bool,
    /// The session can confirm writes of the ambient mode without a scale position.
    pub ambient_sound_mode_write: bool,
    /// The session can confirm writes of the equalizer curve.
    pub equalizer_write: bool,
    /// The session can confirm writes of the gaming-mode flag.
    pub gaming_mode_write: bool,
    /// The session can confirm writes of the auto power off value.
    pub auto_power_off_write: bool,
    /// The session can confirm writes of the buttons-enabled flag.
    pub buttons_enabled_write: bool,
    /// The session can write one button gesture's action from the model's table.
    pub button_configuration_write: bool,
    /// The session can confirm the button reset action through the device ACK.
    pub button_reset: bool,
    /// The session can confirm writes of the LDAC flag.
    pub ldac_write: bool,
    /// The state reports a charging-case battery level.
    pub case_battery: bool,
    /// The state reports the colorful-light settings.
    pub colorful_lights: bool,
    /// The session can confirm writes of the colorful-light settings.
    pub colorful_lights_write: bool,
    /// The state reports a volume balance value.
    pub volume_balance: bool,
    /// The session can confirm writes of the volume balance.
    pub volume_balance_write: bool,
}

/// The side of the pair that hosts the current connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostDevice {
    /// The left earbud.
    Left,
    /// The right earbud.
    Right,
}

impl HostDevice {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Right => "Right",
        }
    }
}

/// The measured TWS status of a dualWithPeers state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwsStatus {
    /// Whether the earbuds are connected to each other.
    ///
    /// `None` when the state reports a byte outside the measured values: an
    /// unknown byte is not a confirmed disconnection. This mirrors
    /// [`DeviceState::tws_connected`].
    pub connected: Option<bool>,
    /// The side that hosts the connection.
    pub host: HostDevice,
}

/// Colorful-light mode of a model that reports the light settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorfulLightsMode {
    /// A steady light.
    LightOn,
    /// A breathing effect.
    Breathing,
    /// A flashing effect.
    Flash,
    /// The light follows the music.
    MusicFollows,
}

impl ColorfulLightsMode {
    /// Decodes a measured mode byte. An unrecognized byte stays unknown instead
    /// of being reported as a confirmed mode.
    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::LightOn),
            1 => Some(Self::Breathing),
            2 => Some(Self::Flash),
            3 => Some(Self::MusicFollows),
            _ => None,
        }
    }

    /// Encodes the mode byte of the legacy builder.
    pub const fn wire(self) -> u8 {
        match self {
            Self::LightOn => 0,
            Self::Breathing => 1,
            Self::Flash => 2,
            Self::MusicFollows => 3,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::LightOn => "LightOn",
            Self::Breathing => "Breathing",
            Self::Flash => "Flash",
            Self::MusicFollows => "MusicFollows",
        }
    }
}

/// Color reported by the colorful-light settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RgbColor {
    /// Red channel.
    pub red: u8,
    /// Green channel.
    pub green: u8,
    /// Blue channel.
    pub blue: u8,
}

/// Colorful-light settings reported by the A3876 state.
///
/// Every field is `None` when the measured byte is outside the values the
/// legacy structures recognize; an unknown byte is not a confirmed value and
/// does not confirm a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorfulLights {
    /// Whether the lights are enabled.
    pub enabled: Option<bool>,
    /// Brightness on the model's one-to-ten scale.
    pub brightness: Option<u8>,
    /// Inactivity period before the lights turn off, in minutes.
    pub auto_lights_off_minutes: Option<u8>,
    /// Selected light mode.
    pub mode: Option<ColorfulLightsMode>,
    /// Selected color.
    pub color: RgbColor,
}

/// One earbud side whose button is configured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The left earbud's button.
    Left,
    /// The right earbud's button.
    Right,
}

impl Button {
    /// The side byte of the legacy per-button write: zero for the left earbud.
    pub const fn side(self) -> u8 {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }
}

/// One press gesture of a button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    /// A single press.
    Single,
    /// A double press.
    Double,
    /// A triple press.
    Triple,
    /// A long press.
    Long,
}

impl Gesture {
    /// The button id byte of the legacy per-button write for this gesture.
    pub const fn button_id(self) -> u8 {
        match self {
            Self::Double => 0,
            Self::Long => 1,
            Self::Single => 2,
            Self::Triple => 5,
        }
    }
}

/// Number of (side, gesture) pairs a button configuration can carry.
pub const BUTTON_GESTURES: usize = 8;

pub(crate) const fn button_index(button: Button, gesture: Gesture) -> usize {
    (gesture as usize) * 2 + (button as usize)
}

/// Reported action state of one button gesture.
///
/// The legacy layouts pack the connected and disconnected TWS action ids into
/// one byte, and the `0xF` half marks the gesture as disabled. Both halves must
/// carry a known id or the disabled marker for the entry to be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonStatus {
    raw: u8,
    connected: Option<u8>,
    disconnected: Option<u8>,
}

impl ButtonStatus {
    pub(crate) const fn new(raw: u8, connected: Option<u8>, disconnected: Option<u8>) -> Self {
        Self {
            raw,
            connected,
            disconnected,
        }
    }

    /// The raw action byte with both TWS halves, used to keep the untouched half.
    pub const fn raw(self) -> u8 {
        self.raw
    }

    /// The action id for the reported TWS connection, or none for the disabled
    /// `0xF` marker.
    pub const fn action(self, tws_connected: bool) -> Option<u8> {
        if tws_connected {
            self.connected
        } else {
            self.disconnected
        }
    }
}

/// Decoded per-gesture button actions of one state response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonConfiguration {
    statuses: [Option<ButtonStatus>; BUTTON_GESTURES],
}

impl ButtonConfiguration {
    pub(crate) fn new(statuses: [Option<ButtonStatus>; BUTTON_GESTURES]) -> Self {
        Self { statuses }
    }

    /// The reported status of one side and gesture.
    ///
    /// `None` means the model does not report that gesture or that the measured
    /// byte carries an action id outside the model's table; neither confirms a
    /// write.
    pub fn status(self, button: Button, gesture: Gesture) -> Option<ButtonStatus> {
        self.statuses[button_index(button, gesture)]
    }
}

/// A button action write and the half a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonWrite {
    body: [u8; 3],
    expected: ButtonExpectation,
}

impl ButtonWrite {
    /// The `04 81` body: the side, the button id and the packed action byte.
    pub const fn body(self) -> [u8; 3] {
        self.body
    }

    /// The half of the action byte a read-back must report.
    pub const fn expected(self) -> ButtonExpectation {
        self.expected
    }
}

/// The action half of a button write a fresh read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonExpectation {
    button: Button,
    gesture: Gesture,
    tws_connected: bool,
    action: u8,
}

impl ButtonExpectation {
    /// Whether the write selected the connected half of the TWS action byte.
    pub const fn tws_connected(self) -> bool {
        self.tws_connected
    }

    /// Whether the state reports the requested action in the changed half.
    ///
    /// Only the half selected when the write was built is compared, so a TWS
    /// change between the write and its read-back cannot confirm another half.
    pub fn matches(self, state: DeviceState) -> bool {
        state
            .paired
            .and_then(|paired| paired.buttons)
            .and_then(|buttons| buttons.status(self.button, self.gesture))
            .is_some_and(|status| status.action(self.tws_connected) == Some(self.action))
    }
}

/// One colorful-light field write of the A3876.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorfulLightsSetting {
    /// Enable or disable the lights.
    Enabled(bool),
    /// Set the brightness on the model's one-to-ten scale.
    Brightness(u8),
    /// Set the inactivity period before the lights turn off, in minutes.
    AutoLightsOffMinutes(u8),
    /// Select the light mode.
    Mode(ColorfulLightsMode),
    /// Select the light color.
    Color(RgbColor),
}

impl ColorfulLightsSetting {
    /// The wire command of the legacy builder for this field.
    pub const fn command(self) -> [u8; 2] {
        match self {
            Self::Enabled(_) => COLORFUL_LIGHTS_ENABLED_COMMAND,
            Self::Brightness(_) => COLORFUL_LIGHTS_BRIGHTNESS_COMMAND,
            Self::AutoLightsOffMinutes(_) => COLORFUL_LIGHTS_AUTO_OFF_COMMAND,
            Self::Mode(_) => COLORFUL_LIGHTS_MODE_COMMAND,
            Self::Color(_) => COLORFUL_LIGHTS_COLOR_COMMAND,
        }
    }
}

/// The wire body and the value that confirms a colorful-light write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorfulLightsWrite {
    body: [u8; 3],
    len: u8,
    expected: ColorfulLightsSetting,
}

impl ColorfulLightsWrite {
    pub(crate) const fn new(body: [u8; 3], len: u8, expected: ColorfulLightsSetting) -> Self {
        Self {
            body,
            len,
            expected,
        }
    }

    /// The body of the legacy builder for the written field.
    pub fn body(&self) -> &[u8] {
        &self.body[..usize::from(self.len)]
    }

    /// The field value a fresh state response must report.
    pub const fn expected(&self) -> ColorfulLightsSetting {
        self.expected
    }

    /// Whether the state reports the written field with the requested value.
    pub fn matches(&self, state: DeviceState) -> bool {
        self.observed(state) == Some(self.expected)
    }

    /// The field value the read-back reported, when it is a recognized value.
    pub fn observed(&self, state: DeviceState) -> Option<ColorfulLightsSetting> {
        let lights = state.paired?.colorful_lights?;
        match self.expected {
            ColorfulLightsSetting::Enabled(_) => lights.enabled.map(ColorfulLightsSetting::Enabled),
            ColorfulLightsSetting::Brightness(_) => {
                lights.brightness.map(ColorfulLightsSetting::Brightness)
            }
            ColorfulLightsSetting::AutoLightsOffMinutes(_) => lights
                .auto_lights_off_minutes
                .map(ColorfulLightsSetting::AutoLightsOffMinutes),
            ColorfulLightsSetting::Mode(_) => lights.mode.map(ColorfulLightsSetting::Mode),
            ColorfulLightsSetting::Color(_) => Some(ColorfulLightsSetting::Color(lights.color)),
        }
    }
}

/// The wire body and the value that confirms a volume-balance write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeBalanceWrite {
    body: [u8; 1],
    expected: i8,
}

impl VolumeBalanceWrite {
    /// The `10 8C` body.
    pub const fn body(self) -> [u8; 1] {
        self.body
    }

    /// The balance a fresh state response must report.
    pub const fn expected(self) -> i8 {
        self.expected
    }

    /// Whether the state reports the requested balance.
    pub fn matches(self, state: DeviceState) -> bool {
        self.observed(state) == Some(self.expected)
    }

    /// The balance the read-back reported, when it is a recognized value.
    pub fn observed(self, state: DeviceState) -> Option<i8> {
        state.paired?.volume_balance
    }
}

/// Read-only settings reported by the dualWithPeers state layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedState {
    /// TWS connection status.
    pub tws: TwsStatus,
    /// Whether the button controls are enabled, when the model reports them.
    pub buttons_enabled: Option<bool>,
    /// Per-gesture button actions, when the model reports its action block.
    pub buttons: Option<ButtonConfiguration>,
    /// Whether LDAC is enabled, when the model reports the flag.
    pub ldac: Option<bool>,
    /// Colorful-light settings, when the model reports them.
    pub colorful_lights: Option<ColorfulLights>,
    /// Volume balance, when the model reports it.
    pub volume_balance: Option<i8>,
    /// Low battery prompt, when the model reports it.
    pub low_battery_prompt: Option<bool>,
    /// Touch tone, when the model reports it.
    pub touch_tone: Option<bool>,
    /// Voice prompt, when the model reports it.
    pub voice_prompt: Option<bool>,
    /// Whether multipoint connections are enabled, when the model reports it.
    pub dual_connections_enabled: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoundModeControls {
    A3028([u8; 3]),
    A3062([u8; 5]),
    A3954(A3954SoundModeControls),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct A3954SoundModeControls {
    position: u8,
    airplane_mode: u8,
    wind_noise_suppression: bool,
}

/// State reported by the device through its state response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceState {
    /// Driver that decoded the response.
    pub model: ModelDriver,
    /// Reported battery percentages.
    pub battery: BatteryLevels,
    /// Current sound mode, if the device reports one for the pilot.
    pub sound_mode: Option<SoundMode>,
    sound_mode_controls: Option<SoundModeControls>,
    /// The reported equalizer curve, if the model's state response carries one.
    ///
    /// This is the first confirmed channel, kept as the single public curve for
    /// clients. A write is confirmed against the channels the state measures
    /// separately through [`DeviceState::equalizer_left`] and
    /// [`DeviceState::equalizer_right`].
    pub equalizer: Option<EqualizerSetting>,
    /// The first equalizer channel, when the driver reports it separately.
    pub equalizer_left: Option<EqualizerSetting>,
    /// The second equalizer channel, when the legacy state model carries one.
    ///
    /// The layouts that carry one measured curve repeat it here, as the legacy
    /// state models do. That repeated value is not a second measurement and is
    /// not separate read-back evidence for a write.
    pub equalizer_right: Option<EqualizerSetting>,
    /// Whether the earbuds report that they are connected to each other.
    ///
    /// `None` when the model does not report a TWS status or reports a byte
    /// outside the measured values. Settings that need both earbuds are
    /// unavailable while this is `Some(false)`.
    pub tws_connected: Option<bool>,
    /// Whether gaming mode is on, when the device reports a recognized flag.
    pub gaming_mode: Option<bool>,
    /// The reported auto power off value, when the state carries extra fields.
    pub auto_power_off: Option<AutoPowerOff>,
    /// The firmware of a device with a single battery, if reported.
    pub firmware_device: Option<FirmwareVersion>,
    /// Left earbud firmware, if reported.
    pub firmware_left: Option<FirmwareVersion>,
    /// Right earbud firmware, if reported.
    pub firmware_right: Option<FirmwareVersion>,
    /// Read-only paired-model settings, when the model reports them.
    pub paired: Option<PairedState>,
}

impl DeviceState {
    /// Returns the reported setting for a model with a measured position scale.
    pub fn sound_mode_setting(self) -> Option<SoundModeSetting> {
        let Some(SoundModeControls::A3954(controls)) = self.sound_mode_controls else {
            return None;
        };
        Some(SoundModeSetting {
            mode: self.sound_mode?,
            position: controls.position,
        })
    }

    /// Builds a measured write while retaining airplane and wind controls.
    pub fn sound_mode_write(self, setting: SoundModeSetting) -> Result<SoundModeWrite, ModelError> {
        let Some(SoundModeControls::A3954(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        SoundModeWrite::new(
            setting,
            controls.airplane_mode,
            controls.wind_noise_suppression,
        )
    }

    /// Builds an ambient-mode write from the latest measured A3062 controls.
    pub fn ambient_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 6], ModelError> {
        let Some(SoundModeControls::A3062(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        a3062::ambient_sound_mode_write(mode, controls)
    }

    /// Builds an ambient-mode write from the latest A3028/A3029 controls.
    pub fn family_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 4], ModelError> {
        let Some(SoundModeControls::A3028(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        a3028::sound_mode_write(mode, controls)
    }

    /// Builds a gaming-mode write for a device that reports the measured flag.
    pub fn gaming_mode_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().gaming_mode_write || self.gaming_mode.is_none() {
            return Err(ModelError::InvalidGamingModeWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds an auto power off write, available only when the state carries
    /// the documented extra fields of a supporting model.
    ///
    /// Disabling keeps the device's previous duration index, matching the
    /// legacy setting handler. The returned expected value is what a fresh
    /// read-back must report.
    pub fn auto_power_off_write(
        self,
        setting: AutoPowerOffSetting,
    ) -> Result<AutoPowerOffWrite, ModelError> {
        if !self.model.capabilities().auto_power_off_write {
            return Err(ModelError::InvalidAutoPowerOffWrite);
        }
        let current = self
            .auto_power_off
            .ok_or(ModelError::InvalidAutoPowerOffWrite)?;
        if current.duration >= a3028::AUTO_POWER_OFF_DURATION_COUNT {
            // A duration outside the model's table is not a confirmed value and
            // must not be sent back when the timer is disabled.
            return Err(ModelError::InvalidAutoPowerOffWrite);
        }
        let (body, expected) = match setting {
            AutoPowerOffSetting::Enabled(index) if index < a3028::AUTO_POWER_OFF_DURATION_COUNT => {
                (
                    [1, index],
                    AutoPowerOff {
                        enabled: true,
                        duration: index,
                    },
                )
            }
            AutoPowerOffSetting::Enabled(_) => return Err(ModelError::InvalidAutoPowerOffWrite),
            AutoPowerOffSetting::Disabled => (
                [0, current.duration],
                AutoPowerOff {
                    enabled: false,
                    duration: current.duration,
                },
            ),
        };
        Ok(AutoPowerOffWrite { body, expected })
    }

    /// Builds the inverted buttons-enabled write of a paired model.
    ///
    /// The legacy setting is inverted: the wire flag disables all buttons.
    pub fn buttons_enabled_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().buttons_enabled_write
            || self
                .paired
                .and_then(|paired| paired.buttons_enabled)
                .is_none()
        {
            return Err(ModelError::InvalidButtonsEnabledWrite);
        }
        Ok([u8::from(!enabled)])
    }

    /// Builds the LDAC flag write of a model that reports the flag in its state.
    pub fn ldac_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().ldac_write
            || self.paired.and_then(|paired| paired.ldac).is_none()
        {
            return Err(ModelError::InvalidLdacWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds one button gesture's action write and the half a read-back must
    /// report.
    ///
    /// The action id is packed into the half byte the reported TWS status
    /// selects at build time, keeping the other half as the device reported it.
    /// The state must report the gesture with a known action byte: an unknown
    /// byte refuses the write before any frame is sent. The `0xF` disabled
    /// marker is a known value and is replaced by the requested action, which is
    /// how the legacy action write enables a disabled gesture.
    pub fn button_write(
        self,
        button: Button,
        gesture: Gesture,
        action: u8,
    ) -> Result<ButtonWrite, ModelError> {
        if !self.model.button_action_supported(button, gesture, action) {
            return Err(ModelError::InvalidButtonWrite);
        }
        let status = self
            .paired
            .and_then(|paired| paired.buttons)
            .and_then(|buttons| buttons.status(button, gesture))
            .ok_or(ModelError::InvalidButtonWrite)?;
        let tws_connected = self.tws_connected.ok_or(ModelError::InvalidButtonWrite)?;
        let packed = if tws_connected {
            (status.raw() & 0xF0) | action
        } else {
            (action << 4) | (status.raw() & 0x0F)
        };
        Ok(ButtonWrite {
            body: [button.side(), gesture.button_id(), packed],
            expected: ButtonExpectation {
                button,
                gesture,
                tws_connected,
                action,
            },
        })
    }

    /// Validates the reset-buttons action for the connected model.
    pub fn button_reset(self) -> Result<(), ModelError> {
        if !self.model.capabilities().button_reset {
            return Err(ModelError::InvalidButtonReset);
        }
        Ok(())
    }

    /// Builds one colorful-light field write from the legacy builder.
    ///
    /// The current state must report the field with a recognized value, and a
    /// brightness or auto-off duration outside the model's scale is refused
    /// instead of being clamped silently.
    pub fn colorful_lights_write(
        self,
        setting: ColorfulLightsSetting,
    ) -> Result<ColorfulLightsWrite, ModelError> {
        if !self.model.capabilities().colorful_lights_write {
            return Err(ModelError::InvalidColorfulLightsWrite);
        }
        let lights = self
            .paired
            .and_then(|paired| paired.colorful_lights)
            .ok_or(ModelError::InvalidColorfulLightsWrite)?;
        let (body, len) = match setting {
            ColorfulLightsSetting::Enabled(enabled) => {
                lights
                    .enabled
                    .ok_or(ModelError::InvalidColorfulLightsWrite)?;
                ([u8::from(enabled), 0, 0], 1)
            }
            ColorfulLightsSetting::Brightness(brightness) => {
                if !(1..=10).contains(&brightness) {
                    return Err(ModelError::InvalidColorfulLightsWrite);
                }
                lights
                    .brightness
                    .ok_or(ModelError::InvalidColorfulLightsWrite)?;
                ([brightness, 0, 0], 1)
            }
            ColorfulLightsSetting::AutoLightsOffMinutes(minutes) => {
                if !(1..=120).contains(&minutes) {
                    return Err(ModelError::InvalidColorfulLightsWrite);
                }
                lights
                    .auto_lights_off_minutes
                    .ok_or(ModelError::InvalidColorfulLightsWrite)?;
                ([minutes, 0, 0], 1)
            }
            ColorfulLightsSetting::Mode(mode) => {
                lights.mode.ok_or(ModelError::InvalidColorfulLightsWrite)?;
                ([mode.wire(), 0, 0], 1)
            }
            ColorfulLightsSetting::Color(color) => ([color.red, color.green, color.blue], 3),
        };
        Ok(ColorfulLightsWrite::new(body, len, setting))
    }

    /// Builds the volume-balance write of the A3876.
    ///
    /// The balance must be inside the legacy six-step range and the current
    /// state must report a recognized byte.
    pub fn volume_balance_write(self, balance: i8) -> Result<VolumeBalanceWrite, ModelError> {
        if !self.model.capabilities().volume_balance_write || !(-6..=6).contains(&balance) {
            return Err(ModelError::InvalidVolumeBalanceWrite);
        }
        self.paired
            .and_then(|paired| paired.volume_balance)
            .ok_or(ModelError::InvalidVolumeBalanceWrite)?;
        Ok(VolumeBalanceWrite {
            body: [u8::try_from(balance + 100).expect("range 94-106 fits in u8")],
            expected: balance,
        })
    }

    /// Whether a fresh read-back can confirm an equalizer write.
    ///
    /// The device only exposes the curve while both earbuds are connected. A
    /// model that does not report its TWS status is always available.
    pub fn equalizer_write_available(self) -> bool {
        self.model.capabilities().equalizer_write && self.tws_connected != Some(false)
    }

    /// Whether a fresh read-back can confirm an LDAC write.
    ///
    /// The shared client availability rules report LDAC as read-only with one
    /// earbud, so the flag cannot be changed while the pair reports that they are
    /// not connected to each other. A model that does not report its TWS status is
    /// always available.
    pub fn ldac_write_available(self) -> bool {
        self.model.capabilities().ldac_write && self.tws_connected != Some(false)
    }

    /// Whether the state reports every equalizer channel a write confirms.
    ///
    /// A write cannot be confirmed by a state that omits a channel the write
    /// expects. A channel the driver does not measure separately is not expected,
    /// so a repeated second channel is not required.
    pub fn reports_equalizer_channels(self, expected: StereoEqualizer) -> bool {
        expected.left.is_none_or(|_| self.equalizer_left.is_some())
            && expected
                .right
                .is_none_or(|_| self.equalizer_right.is_some())
    }
}

/// Battery percentages, with absent components represented by `None`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatteryLevels {
    /// Battery percentage for a device with a single battery.
    pub device: Option<u8>,
    /// Left earbud percentage.
    pub left: Option<u8>,
    /// Right earbud percentage.
    pub right: Option<u8>,
    /// Charging case percentage.
    pub case: Option<u8>,
}

/// Sound mode values reported by the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundMode {
    /// Active noise canceling.
    NoiseCanceling,
    /// Transparency.
    Transparency,
    /// Normal sound.
    Normal,
    /// Airplane mode.
    AirplaneMode,
}

impl SoundMode {
    fn decode(byte: u8) -> Result<Self, ModelError> {
        match byte {
            0 => Ok(Self::NoiseCanceling),
            1 => Ok(Self::Transparency),
            2 => Ok(Self::Normal),
            3 => Ok(Self::AirplaneMode),
            _ => Err(ModelError::UnknownSoundMode),
        }
    }

    const fn wire(self) -> u8 {
        match self {
            Self::NoiseCanceling => 0,
            Self::Transparency => 1,
            Self::Normal => 2,
            Self::AirplaneMode => 3,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoiseCanceling => "NoiseCanceling",
            Self::Transparency => "Transparency",
            Self::Normal => "Normal",
            Self::AirplaneMode => "AirplaneMode",
        }
    }
}

/// Sound mode and position of an A3954 snapshot or write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundModeSetting {
    /// Ambient sound mode.
    pub mode: SoundMode,
    /// Position on the device's sound-mode scale.
    pub position: u8,
}

impl SoundModeSetting {
    /// The measured normal-mode position.
    pub const NORMAL: Self = Self {
        mode: SoundMode::Normal,
        position: 6,
    };
    /// Noise canceling at the highest measured position.
    pub const NOISE_CANCELING: Self = Self {
        mode: SoundMode::NoiseCanceling,
        position: 11,
    };

    fn is_writable(self) -> bool {
        matches!(
            (self.mode, self.position),
            (SoundMode::Normal, 6)
                | (SoundMode::NoiseCanceling, 7..=11)
                | (SoundMode::Transparency, 1..=5)
        )
    }
}

/// Four-byte A3954 sound-mode write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundModeWrite {
    setting: SoundModeSetting,
    airplane_mode: u8,
    wind_noise_suppression: bool,
}

impl SoundModeWrite {
    fn new(
        setting: SoundModeSetting,
        airplane_mode: u8,
        wind_noise_suppression: bool,
    ) -> Result<Self, ModelError> {
        if airplane_mode > 1 || !setting.is_writable() {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        Ok(Self {
            setting,
            airplane_mode,
            wind_noise_suppression,
        })
    }

    /// Parses the command body as received by the virtual A3954.
    pub fn decode(body: &[u8]) -> Result<Self, ModelError> {
        let [mode, position, airplane_mode, wind @ 0..=1] = body else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        Self::new(
            SoundModeSetting {
                mode: SoundMode::decode(*mode)?,
                position: *position,
            },
            *airplane_mode,
            *wind != 0,
        )
    }

    /// Encodes the four controls accepted by the device.
    pub const fn bytes(self) -> [u8; 4] {
        [
            self.setting.mode.wire(),
            self.setting.position,
            self.airplane_mode,
            self.wind_noise_suppression as u8,
        ]
    }

    /// Applies the command to a virtual A3954's state payload.
    pub fn apply_to_state(self, body: &mut [u8]) -> Result<(), ModelError> {
        if body.len() < A3954_STATE_LENGTH {
            return Err(ModelError::IncompleteState);
        }
        body[A3954_SOUND_MODE] = self.setting.mode.wire();
        body[A3954_SOUND_MODE + 1] = self.setting.position;
        body[A3954_SOUND_MODE + 2] = self.airplane_mode;
        let wind = &mut body[A3954_SOUND_MODE + 3];
        *wind = (*wind & !1) | u8::from(self.wind_noise_suppression);
        Ok(())
    }
}

/// Number of equalizer band gains in the measured models' curves.
pub const EQUALIZER_BANDS: usize = 10;

/// Lowest measured band gain, in tenths of a decibel.
pub const EQUALIZER_MIN_GAIN: i16 = -120;

/// Highest measured band gain, in tenths of a decibel.
pub const EQUALIZER_MAX_GAIN: i16 = 134;

/// An equalizer curve: the preset it belongs to and the gain of every band.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EqualizerSetting {
    /// The preset the curve belongs to, such as the custom profile marker.
    pub preset_id: u16,
    /// Band gains from the lowest band, in tenths of a decibel.
    pub volume_adjustments: [i16; EQUALIZER_BANDS],
}

impl EqualizerSetting {
    /// Whether every band gain can be sent without changing its value.
    pub fn is_writable(self) -> bool {
        self.volume_adjustments
            .iter()
            .all(|gain| (EQUALIZER_MIN_GAIN..=EQUALIZER_MAX_GAIN).contains(gain))
    }

    /// Encodes one band gain in the measured wire scale.
    pub(crate) fn band_byte(gain: i16) -> u8 {
        (gain - EQUALIZER_MIN_GAIN) as u8
    }

    /// Decodes one band gain from the measured wire scale.
    pub(crate) fn band_gain(byte: u8) -> i16 {
        i16::from(byte) + EQUALIZER_MIN_GAIN
    }
}

/// The equalizer channels a write is confirmed against.
///
/// A driver that measures its channels separately requires every measured channel
/// to match the requested curve. A driver with one measured curve repeats it for
/// both channels in the legacy state model but confirms through the measured
/// channel only, so the repeated channel is not independent evidence. A driver
/// with one decoded curve leaves both channels `None` and confirms through
/// [`DeviceState::equalizer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StereoEqualizer {
    /// The curve the first equalizer channel must report, when it is confirmed.
    pub left: Option<EqualizerSetting>,
    /// The curve the second equalizer channel must report, when the state
    /// measures it separately.
    pub right: Option<EqualizerSetting>,
}

/// Auto power off value reported by the optional extra fields of the A3028 family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoPowerOff {
    /// Whether the device powers off after the selected idle duration.
    pub enabled: bool,
    /// Index into the family's half-hour duration table.
    pub duration: u8,
}

/// A requested auto power off change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoPowerOffSetting {
    /// Enable auto power off with an index into the half-hour duration table.
    Enabled(u8),
    /// Disable auto power off and keep the device's previous duration index.
    Disabled,
}

/// The wire body and the value that confirms an auto power off write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoPowerOffWrite {
    body: [u8; 2],
    expected: AutoPowerOff,
}

impl AutoPowerOffWrite {
    /// The `01 86` body.
    pub const fn body(self) -> [u8; 2] {
        self.body
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(self) -> AutoPowerOff {
        self.expected
    }
}

/// A validated firmware version in the device's two-part decimal format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirmwareVersion {
    major: u8,
    minor: u8,
}

impl FirmwareVersion {
    fn parse(bytes: &[u8]) -> Result<Option<Self>, ModelError> {
        if matches!(bytes, [0, 0, 0, 0, 0] | [255, 255, 255, 255, 255]) {
            return Ok(None);
        }
        match bytes {
            [
                a @ b'0'..=b'9',
                b @ b'0'..=b'9',
                b'.',
                c @ b'0'..=b'9',
                d @ b'0'..=b'9',
            ] => Ok(Some(Self {
                major: (a - b'0') * 10 + (b - b'0'),
                minor: (c - b'0') * 10 + (d - b'0'),
            })),
            _ => Err(ModelError::InvalidFirmware),
        }
    }
}

impl fmt::Display for FirmwareVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}.{:02}", self.major, self.minor)
    }
}

/// A model probe or state response that cannot be used by the pilot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ModelError {
    /// The identity payload does not have the supported wire layout.
    #[error("invalid device identity response")]
    InvalidIdentity,
    /// The serial prefix is outside the supported registry.
    #[error("unknown device model")]
    UnknownModel,
    /// The state payload does not contain the model's measured fields.
    #[error("incomplete device state response")]
    IncompleteState,
    /// A battery level is outside its model scale.
    #[error("invalid device battery level")]
    InvalidBattery,
    /// The device returned an unrecognized mode.
    #[error("unknown device sound mode")]
    UnknownSoundMode,
    /// The selected mode or its controls do not match the measured write format.
    #[error("unsupported device sound mode write")]
    InvalidSoundModeWrite,
    /// The selected curve does not match the measured equalizer write format.
    #[error("unsupported device equalizer write")]
    InvalidEqualizerWrite,
    /// The device does not report a writable gaming-mode flag.
    #[error("unsupported device gaming mode write")]
    InvalidGamingModeWrite,
    /// The device does not report a writable auto power off value.
    #[error("unsupported device auto power off write")]
    InvalidAutoPowerOffWrite,
    /// The device does not report a writable buttons-enabled flag.
    #[error("unsupported device buttons write")]
    InvalidButtonsEnabledWrite,
    /// The selected button action or its state is not writable.
    #[error("unsupported device button action write")]
    InvalidButtonWrite,
    /// The device does not register the reset-buttons action.
    #[error("unsupported device button reset")]
    InvalidButtonReset,
    /// The selected colorful-light field or its state is not writable.
    #[error("unsupported device colorful lights write")]
    InvalidColorfulLightsWrite,
    /// The selected volume balance or its state is not writable.
    #[error("unsupported device volume balance write")]
    InvalidVolumeBalanceWrite,
    /// The device does not report a writable LDAC flag.
    #[error("unsupported device LDAC write")]
    InvalidLdacWrite,
    /// The confirmed state cannot support an LDAC write because only one earbud
    /// is connected.
    #[error("device LDAC state is unavailable for a write")]
    LdacUnavailable,
    /// The confirmed state cannot support an equalizer write: one of the
    /// earbuds is missing, or the state does not report every channel the write
    /// changes.
    #[error("device equalizer state is unavailable for a write")]
    EqualizerUnavailable,
    /// A state field carries an unrecognized value.
    #[error("invalid device state value")]
    InvalidStateValue,
    /// A firmware string does not follow the reported version format.
    #[error("invalid device firmware version")]
    InvalidFirmware,
}

fn a3954_state_serial_is_recognized(body: &[u8]) -> bool {
    let Some(serial) = body.get(16..32) else {
        return false;
    };
    // The published capture keeps the serial as ASCII zeroes.
    serial.iter().all(|byte| *byte == b'0')
        || RedactedSerial::parse(serial).is_ok_and(|serial| serial.identifies(ModelDriver::A3954))
}

struct RedactedSerial<'a>(&'a [u8; 16]);

impl<'a> RedactedSerial<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self, ModelError> {
        let bytes: &[u8; 16] = bytes.try_into().map_err(|_| ModelError::InvalidIdentity)?;
        if !bytes.iter().all(u8::is_ascii_alphanumeric) {
            return Err(ModelError::InvalidIdentity);
        }
        Ok(Self(bytes))
    }

    fn identifies(&self, model: ModelDriver) -> bool {
        let code = model.code().as_bytes();
        self.0.starts_with(code) || self.0.starts_with(&code[1..])
    }
}

impl fmt::Display for RedactedSerial<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted-serial>")
    }
}

impl fmt::Debug for RedactedSerial<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

fn battery_percent(raw: u8, scale: u8, offset: u8) -> Result<Option<u8>, ModelError> {
    if raw == u8::MAX {
        return Ok(None);
    }
    let step = raw.checked_add(offset).ok_or(ModelError::InvalidBattery)?;
    if step > scale {
        return Err(ModelError::InvalidBattery);
    }
    Ok(Some((u16::from(step) * 100 / u16::from(scale)) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifies_a3954_with_either_known_identity_layout() {
        for body in [
            b"04.2904.29A3954DEMO0000000".as_slice(),
            b"04.3004.303954TEST0000000002.58".as_slice(),
        ] {
            assert_eq!(ModelDriver::identify(body), Ok(ModelDriver::A3954));
        }
    }

    #[test]
    fn rejects_unknown_models_and_partial_identities() {
        assert_eq!(
            ModelDriver::identify(b"04.3004.303988TEST0000000002.58"),
            Err(ModelError::UnknownModel),
        );
        assert_eq!(
            ModelDriver::identify(b"04.3004.303954TEST0000000002.5"),
            Err(ModelError::InvalidIdentity),
        );
    }

    #[test]
    fn registry_selects_the_a3062_driver_from_a_numeric_prefix() {
        let driver =
            ModelDriver::identify(b"04.3904.393062TEST00000000").expect("registered A3062 prefix");
        assert_eq!(driver, ModelDriver::A3062);
        assert!(!driver.capabilities().positioned_sound_mode_write);
        assert!(driver.capabilities().ambient_sound_mode_write);
        assert!(driver.capabilities().equalizer_write);
        assert_eq!(registry::by_code("A3062"), Some(driver));
    }

    #[test]
    fn confirmed_layout_requires_the_measured_body_length() {
        for (driver, fixture) in [
            (
                ModelDriver::A3062,
                include_bytes!("../../../data/a3062-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3949,
                include_bytes!("../../../data/a3949-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3954,
                include_bytes!("../../../data/a3954-pilot-state.bin").as_slice(),
            ),
        ] {
            let body = &fixture[9..fixture.len() - 1];
            assert!(
                driver.decode_confirmed_state(body).is_some(),
                "measured {} state",
                driver.code()
            );
            let mut extra = body.to_vec();
            extra.push(0);
            assert!(
                driver.decode_confirmed_state(&extra).is_none(),
                "trailing byte for {}",
                driver.code()
            );
        }
    }

    #[test]
    fn confirmed_a3954_state_requires_recognized_serial_evidence() {
        let fixture = include_bytes!("../../../data/a3954-pilot-state.bin");
        let body = &fixture[9..fixture.len() - 1];
        assert!(ModelDriver::A3954.decode_confirmed_state(body).is_some());

        let mut contradictory = body.to_vec();
        contradictory[16..32].copy_from_slice(b"3949TEST00000000");
        assert!(
            ModelDriver::A3954
                .decode_confirmed_state(&contradictory)
                .is_none(),
            "a contradictory serial must not admit writes"
        );
        assert!(
            ModelDriver::A3954.decode_state(&contradictory).is_ok(),
            "the tolerant decoder still reads the layout"
        );

        contradictory[16..32].copy_from_slice(b"3954TEST00000000");
        assert!(
            ModelDriver::A3954
                .decode_confirmed_state(&contradictory)
                .is_some()
        );

        contradictory[16..32].copy_from_slice(&[b'0'; 16]);
        assert!(
            ModelDriver::A3954
                .decode_confirmed_state(&contradictory)
                .is_some()
        );
    }
}
