//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3062;
mod a3936;
mod a3949;
mod a3952;
mod a3968;
mod dual;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3062::{A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_SOUND_MODE_FIELDS};
pub use a3936::{
    A3936_AMBIENT_SOUND_MODE_CYCLE, A3936_AUTO_POWER_OFF, A3936_BUTTONS, A3936_CASE_BATTERY,
    A3936_GAMING_MODE, A3936_SOUND_MODE_FIELDS,
};
pub use a3949::A3949_GAMING_MODE;
pub use a3952::{
    A3952_AMBIENT_SOUND_MODE_CYCLE, A3952_AUTO_POWER_OFF, A3952_BUTTONS, A3952_CASE_BATTERY,
    A3952_SOUND_MODE_FIELDS,
};
pub use a3968::{
    A3968_AMBIENT_SOUND_MODE_CYCLE, A3968_AUTO_POWER_OFF, A3968_BUTTONS, A3968_CASE_BATTERY,
    A3968_SOUND_MODE_FIELDS,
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

/// Write one button action of a dual-battery model.
pub const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];

/// Write the enabled flag of one button on a model that reports per-button flags.
pub const BUTTON_ENABLED_COMMAND: [u8; 2] = [0x04, 0x83];

/// Write the ambient sound mode cycle of a dual-battery model.
pub const SOUND_MODE_CYCLE_COMMAND: [u8; 2] = [0x06, 0x82];

/// Action id the legacy button readers treat as an explicitly disabled button.
pub const DISABLED_BUTTON_ACTION: u8 = 0x0f;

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
    /// Soundcore Space A40.
    A3936,
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty 3 Pro.
    A3952,
    /// Soundcore Liberty 4 Pro.
    A3954,
    /// Soundcore Sport X20.
    A3968,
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
            ambient_sound_mode_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3062 | Self::A3936 | Self::A3952 | Self::A3968
            ),
            equalizer_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3062 | Self::A3936 | Self::A3952 | Self::A3968
            ),
            gaming_mode_write: matches!(self, Self::A3936 | Self::A3949),
            auto_power_off_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3936 | Self::A3952 | Self::A3968
            ),
            button_configuration_write: matches!(self, Self::A3936 | Self::A3952 | Self::A3968),
            ambient_sound_mode_cycle_write: matches!(self, Self::A3936 | Self::A3952 | Self::A3968),
        }
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3062 => "A3062",
            Self::A3936 => "A3936",
            Self::A3949 => "A3949",
            Self::A3952 => "A3952",
            Self::A3954 => "A3954",
            Self::A3968 => "A3968",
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
            Self::A3062 | Self::A3936 | Self::A3949 | Self::A3952 | Self::A3954 | Self::A3968 => {
                EQUALIZER_BANDS
            }
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3062 | Self::A3936 | Self::A3949 | Self::A3952 | Self::A3954 | Self::A3968 => {
                EQUALIZER_COMMAND
            }
        }
    }

    /// The action ids the legacy registration offers for one button.
    ///
    /// A3936 and A3968 expose only the documented minimal set on the single
    /// press; A3952 offers the common set on every press kind.
    pub fn button_actions(self, button: Button) -> &'static [u8] {
        const MINIMAL: [u8; 5] = [0, 1, 2, 3, 6];
        const COMMON: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
        const WITH_GAME_MODE: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 9];
        match self {
            Self::A3936 => {
                if button.is_single_press() {
                    &MINIMAL
                } else {
                    &WITH_GAME_MODE
                }
            }
            Self::A3952 => &COMMON,
            Self::A3968 => {
                if button.is_single_press() {
                    &MINIMAL
                } else {
                    &COMMON
                }
            }
            _ => &[],
        }
    }

    /// Whether the legacy registration offers an action for one button.
    pub fn button_action_supported(self, button: Button, action: u8) -> bool {
        self.button_actions(button).contains(&action)
    }

    /// Whether a button change also needs the separate enabled-flag command.
    ///
    /// A3936 and A3952 report a per-button enabled byte, so a disabled button
    /// needs the `04 83` write in addition to the `04 81` action write.
    pub const fn button_enabled_flags(self) -> bool {
        matches!(self, Self::A3936 | Self::A3952)
    }

    /// Whether the shared curve fits this model's wire and write format.
    pub fn equalizer_is_writable(self, setting: EqualizerSetting) -> bool {
        self.capabilities().equalizer_write
            && setting.is_writable()
            && setting.volume_adjustments[self.equalizer_bands()..]
                .iter()
                .all(|gain| *gain == 0)
    }

    /// Whether a confirmed equalizer write must report both channel blocks.
    ///
    /// The dual-battery models write one curve for both channels and report each
    /// channel separately, so a confirmation that only sees the first channel
    /// cannot prove the write.
    pub const fn equalizer_write_is_stereo(self) -> bool {
        matches!(self, Self::A3936 | Self::A3952 | Self::A3968)
    }

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3936 => a3936::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3952 => a3952::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
            Self::A3968 => a3968::decode_state(body),
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3028 family and dual-battery models need the serial that
    /// selects their public code.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        let confirmed = match self {
            Self::A3028 | Self::A3029 => {
                a3028::has_confirmed_layout(body)
                    && a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3936 => {
                a3936::has_confirmed_layout(body)
                    && a3936::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3952 => {
                a3952::has_confirmed_layout(body)
                    && a3952::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3954 => {
                body.len() == A3954_STATE_LENGTH && a3954_state_serial_is_recognized(body)
            }
            Self::A3968 => {
                a3968::has_confirmed_layout(body)
                    && a3968::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
        };
        confirmed.then(|| self.decode_state(body).ok()).flatten()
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
            equalizer_right: None,
            gaming_mode: None,
            auto_power_off: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
            tws_status: None,
            ambient_sound_mode_cycle: None,
            buttons: None,
        })
    }

    /// Builds the driver's measured equalizer write body from a fresh state response.
    ///
    /// The write echoes the state's hear-id fields with hear-id disabled, so the
    /// requested curve is the one in effect. The A3028 family writes only its
    /// eight bands and has no hear-id block; the dual-battery family writes the
    /// `03 87` form with both channels and its hear-id block.
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<Vec<u8>, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::equalizer_write_body(setting, state),
            Self::A3062 => a3062::equalizer_write_body(setting, state),
            Self::A3936 => dual::equalizer_write_body(setting, state, &a3936::LAYOUT, true),
            Self::A3952 => dual::equalizer_write_body(setting, state, &a3952::LAYOUT, false),
            Self::A3968 => dual::equalizer_write_body(setting, state, &a3968::LAYOUT, true),
            Self::A3949 | Self::A3954 => Err(ModelError::InvalidEqualizerWrite),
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
    /// The session can confirm per-button action writes.
    pub button_configuration_write: bool,
    /// The session can confirm writes of the ambient sound mode cycle.
    pub ambient_sound_mode_cycle_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoundModeControls {
    A3028([u8; 3]),
    A3062([u8; 5]),
    /// The six-byte sound-mode block of a dual-battery model, as reported.
    Dual([u8; 6]),
    A3954(A3954SoundModeControls),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct A3954SoundModeControls {
    position: u8,
    airplane_mode: u8,
    wind_noise_suppression: bool,
}

/// TWS status a dual-battery model reports in its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwsStatus {
    /// Whether the left earbud is the host when both are connected.
    pub host_is_left: bool,
    /// Whether both earbuds are connected to each other.
    pub connected: bool,
}

/// One ambient sound mode cycle: which modes a button press cycles through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundModeCycle {
    /// Noise canceling participates in the cycle.
    pub noise_canceling: bool,
    /// Transparency participates in the cycle.
    pub transparency: bool,
    /// Normal sound participates in the cycle.
    pub normal: bool,
}

impl SoundModeCycle {
    /// Decodes the legacy cycle byte, whose low three bits name the modes.
    pub(crate) fn from_bits(bits: u8) -> Self {
        Self {
            noise_canceling: bits & 0b001 != 0,
            transparency: bits & 0b010 != 0,
            normal: bits & 0b100 != 0,
        }
    }

    /// Encodes the legacy cycle byte, whose low three bits name the modes.
    pub const fn encode(self) -> u8 {
        (self.noise_canceling as u8) | ((self.transparency as u8) << 1) | ((self.normal as u8) << 2)
    }
}

/// One control button of a dual-battery model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Left earbud single press.
    LeftSinglePress,
    /// Right earbud single press.
    RightSinglePress,
    /// Left earbud double press.
    LeftDoublePress,
    /// Right earbud double press.
    RightDoublePress,
    /// Left earbud long press.
    LeftLongPress,
    /// Right earbud long press.
    RightLongPress,
}

impl Button {
    /// Every button in the order the state block stores them.
    pub const ALL: [Self; 6] = [
        Self::LeftSinglePress,
        Self::RightSinglePress,
        Self::LeftDoublePress,
        Self::RightDoublePress,
        Self::LeftLongPress,
        Self::RightLongPress,
    ];

    /// The button id the legacy per-button write carries.
    pub const fn button_id(self) -> u8 {
        match self {
            Self::LeftSinglePress | Self::RightSinglePress => 2,
            Self::LeftDoublePress | Self::RightDoublePress => 0,
            Self::LeftLongPress | Self::RightLongPress => 1,
        }
    }

    /// The legacy side byte: zero for the left earbud.
    pub const fn side(self) -> u8 {
        match self {
            Self::LeftSinglePress | Self::LeftDoublePress | Self::LeftLongPress => 0,
            Self::RightSinglePress | Self::RightDoublePress | Self::RightLongPress => 1,
        }
    }

    /// Whether this button reacts to a single press.
    pub const fn is_single_press(self) -> bool {
        matches!(self, Self::LeftSinglePress | Self::RightSinglePress)
    }

    pub(crate) const fn index(self) -> usize {
        match self {
            Self::LeftSinglePress => 0,
            Self::RightSinglePress => 1,
            Self::LeftDoublePress => 2,
            Self::RightDoublePress => 3,
            Self::LeftLongPress => 4,
            Self::RightLongPress => 5,
        }
    }
}

/// The TWS-aware enabled state and action ids of one button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonStatus {
    /// Enabled flags for the connected and disconnected earbuds, when reported.
    enabled: Option<[bool; 2]>,
    /// Action ids for the connected and disconnected earbuds.
    actions: [u8; 2],
}

impl ButtonStatus {
    pub(crate) fn decode(enabled: Option<u8>, action: u8) -> Self {
        Self {
            enabled: enabled.map(|byte| [byte & 0x0f == 1, byte >> 4 == 1]),
            actions: [action & 0x0f, action >> 4],
        }
    }

    /// The per-button write byte: the disconnected action in the high nibble.
    pub(crate) fn action_byte(self) -> u8 {
        (self.actions[1] << 4) | self.actions[0]
    }

    /// The action id for the reported TWS state.
    pub fn action(self, tws: TwsStatus) -> u8 {
        self.actions[Self::half(tws)]
    }

    /// Whether the button reacts in the reported TWS state.
    pub fn is_enabled(self, tws: TwsStatus) -> bool {
        self.enabled
            .map_or(self.action(tws) != DISABLED_BUTTON_ACTION, |enabled| {
                enabled[Self::half(tws)]
            })
    }

    /// The action the legacy reader reports, or `None` for a disabled button.
    pub fn reported_action(self, tws: TwsStatus) -> Option<u8> {
        self.is_enabled(tws)
            .then_some(self.action(tws))
            .filter(|action| *action != DISABLED_BUTTON_ACTION)
    }

    /// Sets the action for the reported TWS state, preserving the other half.
    pub(crate) fn with_current_action(self, tws: TwsStatus, action: u8) -> Self {
        let mut actions = self.actions;
        actions[Self::half(tws)] = action;
        Self { actions, ..self }
    }

    /// Sets the enabled flag for the reported TWS state, preserving the other half.
    pub(crate) fn with_current_enabled(self, tws: TwsStatus, enabled: bool) -> Self {
        let enabled_flags = self.enabled.map(|mut flags| {
            flags[Self::half(tws)] = enabled;
            flags
        });
        Self {
            enabled: enabled_flags,
            ..self
        }
    }

    /// The enabled byte the `04 83` command carries, when the model reports one.
    pub(crate) fn enabled_byte(self) -> Option<u8> {
        self.enabled
            .map(|enabled| ((enabled[1] as u8) << 4) | u8::from(enabled[0]))
    }

    fn half(tws: TwsStatus) -> usize {
        usize::from(!tws.connected)
    }
}

/// The TWS-aware button block of a dual-battery model, as decoded from its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonConfiguration {
    /// The recorded bytes: enabled/action pairs or action bytes only.
    bytes: [u8; 12],
    /// Whether each button carries an enabled byte before its action byte.
    enabled_flags: bool,
}

impl ButtonConfiguration {
    pub(crate) fn new(bytes: [u8; 12], enabled_flags: bool) -> Self {
        Self {
            bytes,
            enabled_flags,
        }
    }

    /// The decoded status of one button.
    pub fn status(self, button: Button) -> ButtonStatus {
        let width = if self.enabled_flags { 2 } else { 1 };
        let bytes = &self.bytes[button.index() * width..][..width];
        if self.enabled_flags {
            ButtonStatus::decode(Some(bytes[0]), bytes[1])
        } else {
            ButtonStatus::decode(None, bytes[0])
        }
    }
}

/// One frame of a per-button write: the command and its three-byte body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonWriteFrame {
    /// The wire command that carries the body.
    pub command: [u8; 2],
    /// The three-byte body of the legacy per-button command.
    pub body: [u8; 3],
}

/// A per-button write and the status its read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonWrite {
    /// The wire command that carries the first body.
    pub command: [u8; 2],
    /// The three-byte body of the first legacy per-button command.
    pub body: [u8; 3],
    /// The enabled-flag frame that follows the action frame, when the change
    /// also enables a disabled button.
    pub follow_up: Option<ButtonWriteFrame>,
    /// The complete button status, including the preserved other TWS half.
    pub expected: ButtonStatus,
}

/// An ambient sound mode cycle write body and the value its read-back reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientSoundModeCycleWrite {
    /// The one-byte body of the legacy cycle command.
    pub body: [u8; 1],
    /// The complete cycle, including the preserved other TWS variant.
    pub expected: AmbientSoundModeCycle,
}

/// How a model stores its ambient sound mode cycle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientSoundModeCycle {
    /// One cycle shared by both TWS states.
    Shared(SoundModeCycle),
    /// Separate cycles for connected and disconnected earbuds.
    Tws {
        /// The cycle used while both earbuds are connected.
        enabled: SoundModeCycle,
        /// The cycle used while the earbuds are disconnected from each other.
        disconnected: SoundModeCycle,
    },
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
    pub equalizer: Option<EqualizerSetting>,
    /// The reported second equalizer channel, when the state carries one.
    ///
    /// A model that writes one curve for both channels must confirm the second
    /// channel as well; an absent block is not a confirmed value.
    pub equalizer_right: Option<EqualizerSetting>,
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
    /// TWS status of a dual-battery device, if reported.
    pub tws_status: Option<TwsStatus>,
    /// The ambient sound mode cycle, if the state carries one.
    pub ambient_sound_mode_cycle: Option<AmbientSoundModeCycle>,
    /// The TWS-aware button block, if the state carries one.
    pub buttons: Option<ButtonConfiguration>,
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

    /// Builds the six-byte ambient-mode write of a dual-battery model.
    ///
    /// The device receives the whole sound-mode block; only the ambient mode
    /// changes and every other byte keeps the value the device reported.
    pub fn dual_sound_mode_write(self, mode: SoundMode) -> Result<Vec<u8>, ModelError> {
        let Some(SoundModeControls::Dual(block)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        let body = match self.model {
            ModelDriver::A3936 => a3936::sound_mode_write(mode, block)?,
            ModelDriver::A3952 => a3952::sound_mode_write(mode, block)?,
            ModelDriver::A3968 => a3968::sound_mode_write(mode, block)?,
            _ => return Err(ModelError::InvalidSoundModeWrite),
        };
        Ok(body.to_vec())
    }

    /// The action the model reports for one button in the current TWS state.
    ///
    /// A disabled button and an action the legacy registration does not offer
    /// both report no action.
    pub fn button_action(self, button: Button) -> Option<u8> {
        let tws = self.tws_status?;
        let action = self.buttons?.status(button).reported_action(tws)?;
        self.model
            .button_action_supported(button, action)
            .then_some(action)
    }

    /// Builds the per-button write sequence for the reported TWS state.
    ///
    /// The written action byte preserves the other TWS half. A model whose
    /// legacy registration marks a disabled button with `0x0F` changes only the
    /// action byte; a model that reports per-button enabled bytes changes the
    /// enabled byte with `04 83` as well. Enabling a disabled button and changing
    /// its action at once is the legacy two-frame sequence: the action frame
    /// followed by the enabled-flag frame. A fresh read-back must report the
    /// complete expected status, including the preserved other half.
    pub fn button_write(
        self,
        button: Button,
        action: Option<u8>,
    ) -> Result<ButtonWrite, ModelError> {
        if !self.model.capabilities().button_configuration_write {
            return Err(ModelError::InvalidButtonWrite);
        }
        let tws = self.tws_status.ok_or(ModelError::InvalidButtonWrite)?;
        let statuses = self.buttons.ok_or(ModelError::InvalidButtonWrite)?;
        let current = statuses.status(button);
        let enabled_flags = self.model.button_enabled_flags();
        let write = match action {
            Some(action) => {
                if !self.model.button_action_supported(button, action) {
                    return Err(ModelError::InvalidButtonWrite);
                }
                let with_action = current.with_current_action(tws, action);
                if !enabled_flags || current.is_enabled(tws) {
                    ButtonWrite {
                        command: BUTTON_CONFIGURATION_COMMAND,
                        body: [button.side(), button.button_id(), with_action.action_byte()],
                        follow_up: None,
                        expected: with_action,
                    }
                } else {
                    // The legacy sequence writes the action first and enables the
                    // button afterwards.
                    let expected = with_action.with_current_enabled(tws, true);
                    let enabled = expected
                        .enabled_byte()
                        .ok_or(ModelError::InvalidButtonWrite)?;
                    ButtonWrite {
                        command: BUTTON_CONFIGURATION_COMMAND,
                        body: [button.side(), button.button_id(), expected.action_byte()],
                        follow_up: Some(ButtonWriteFrame {
                            command: BUTTON_ENABLED_COMMAND,
                            body: [button.side(), button.button_id(), enabled],
                        }),
                        expected,
                    }
                }
            }
            None if enabled_flags => {
                // Disabling keeps the action byte and clears only the enabled
                // half of the reported TWS state.
                let expected = current.with_current_enabled(tws, false);
                let enabled = expected
                    .enabled_byte()
                    .ok_or(ModelError::InvalidButtonWrite)?;
                ButtonWrite {
                    command: BUTTON_ENABLED_COMMAND,
                    body: [button.side(), button.button_id(), enabled],
                    follow_up: None,
                    expected,
                }
            }
            None => {
                let expected = current.with_current_action(tws, DISABLED_BUTTON_ACTION);
                ButtonWrite {
                    command: BUTTON_CONFIGURATION_COMMAND,
                    body: [button.side(), button.button_id(), expected.action_byte()],
                    follow_up: None,
                    expected,
                }
            }
        };
        Ok(write)
    }

    /// Whether a fresh state reports the expected button status.
    pub fn button_write_matches(self, button: Button, expected: ButtonStatus) -> Option<bool> {
        Some(self.buttons?.status(button) == expected)
    }

    /// Builds the ambient sound mode cycle write for the reported TWS state.
    ///
    /// A TWS-variant model changes the cycle of the currently reported TWS
    /// state and preserves the other variant; the shared-variant models carry
    /// one cycle for both TWS states. The expected value is what a fresh
    /// read-back must report.
    pub fn ambient_sound_mode_cycle_write(
        self,
        cycle: SoundModeCycle,
    ) -> Result<AmbientSoundModeCycleWrite, ModelError> {
        if !self.model.capabilities().ambient_sound_mode_cycle_write {
            return Err(ModelError::InvalidAmbientSoundModeCycleWrite);
        }
        let current = self
            .ambient_sound_mode_cycle
            .ok_or(ModelError::InvalidAmbientSoundModeCycleWrite)?;
        let (body, expected) = match current {
            AmbientSoundModeCycle::Shared(_) => {
                (cycle.encode(), AmbientSoundModeCycle::Shared(cycle))
            }
            AmbientSoundModeCycle::Tws {
                enabled,
                disconnected,
            } => {
                let tws = self
                    .tws_status
                    .ok_or(ModelError::InvalidAmbientSoundModeCycleWrite)?;
                let (enabled, disconnected) = if tws.connected {
                    (cycle, disconnected)
                } else {
                    (enabled, cycle)
                };
                (
                    (disconnected.encode() << 4) | enabled.encode(),
                    AmbientSoundModeCycle::Tws {
                        enabled,
                        disconnected,
                    },
                )
            }
        };
        Ok(AmbientSoundModeCycleWrite {
            body: [body],
            expected,
        })
    }

    /// Whether a fresh state reports the expected ambient sound mode cycle.
    pub fn ambient_sound_mode_cycle_matches(self, expected: AmbientSoundModeCycle) -> bool {
        self.ambient_sound_mode_cycle == Some(expected)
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
    /// The device does not report a writable button configuration.
    #[error("unsupported device button write")]
    InvalidButtonWrite,
    /// The device does not report a writable ambient sound mode cycle.
    #[error("unsupported device ambient sound mode cycle write")]
    InvalidAmbientSoundModeCycleWrite,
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
