//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3062;
mod a3931;
mod a3933;
mod a3949;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3062::{A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_SOUND_MODE_FIELDS};
pub use a3931::{
    AUTO_POWER_OFF as A3931_AUTO_POWER_OFF, BUTTON_CONFIGURATION as A3931_BUTTON_CONFIGURATION,
    EQUALIZER_BAND_COUNT as A3931_EQUALIZER_BAND_COUNT,
    EQUALIZER_CHANNEL_1 as A3931_EQUALIZER_CHANNEL_1,
    EQUALIZER_CHANNEL_2 as A3931_EQUALIZER_CHANNEL_2, EQUALIZER_COMMAND as A3931_EQUALIZER_COMMAND,
    EQUALIZER_PRESET as A3931_EQUALIZER_PRESET, SOUND_MODE_FIELDS as A3931_SOUND_MODE_FIELDS,
    STATE_LENGTH as A3931_STATE_LENGTH, TOUCH_TONE as A3931_TOUCH_TONE,
};
pub use a3933::{
    AMBIENT_SOUND_MODE_CYCLE as A3933_AMBIENT_SOUND_MODE_CYCLE,
    BUTTON_CONFIGURATION as A3933_BUTTON_CONFIGURATION,
    CASE_BATTERY_LEVEL as A3933_CASE_BATTERY_LEVEL,
    EQUALIZER_BAND_COUNT as A3933_EQUALIZER_BAND_COUNT,
    EQUALIZER_CHANNEL_1 as A3933_EQUALIZER_CHANNEL_1,
    EQUALIZER_CHANNEL_2 as A3933_EQUALIZER_CHANNEL_2, EQUALIZER_COMMAND as A3933_EQUALIZER_COMMAND,
    EQUALIZER_PRESET as A3933_EQUALIZER_PRESET, FIRMWARE as A3933_FIRMWARE,
    GAMING_MODE as A3933_GAMING_MODE, SERIAL as A3933_SERIAL,
    SOUND_MODE_FIELDS as A3933_SOUND_MODE_FIELDS, STATE_LENGTH as A3933_STATE_LENGTH,
    STATE_LENGTH_WITHOUT_EXTRA_FIELDS as A3933_STATE_LENGTH_WITHOUT_EXTRA_FIELDS,
    TOUCH_TONE as A3933_TOUCH_TONE, WEARING_DETECTION as A3933_WEARING_DETECTION,
};
pub use a3949::A3949_GAMING_MODE;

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

/// Write one button's action on a model with a configurable button table.
pub const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];

/// Reset every button action to the device defaults.
pub const BUTTON_RESET_COMMAND: [u8; 2] = [0x04, 0x82];

/// Write the touch-tone flag.
pub const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];

/// Write the wearing-detection flag.
pub const WEARING_DETECTION_COMMAND: [u8; 2] = [0x01, 0x81];

/// Write the ambient sound mode cycle.
pub const SOUND_MODE_CYCLE_COMMAND: [u8; 2] = [0x06, 0x82];

/// Action ids the legacy `COMMON_ACTIONS` table offers to the button families.
pub const BUTTON_ACTION_IDS: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];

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
    /// Soundcore Life Dot 2 NC (A3931).
    A3931,
    /// Soundcore Life Note 3 (A3933).
    A3933,
    /// Soundcore Life A2 NC (A3935).
    A3935,
    /// Soundcore Life P3 (A3939).
    A3939,
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty 4 Pro.
    A3954,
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
                Self::A3028
                    | Self::A3029
                    | Self::A3062
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3939
            ),
            equalizer_write: matches!(
                self,
                Self::A3028
                    | Self::A3029
                    | Self::A3062
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3939
            ),
            gaming_mode_write: matches!(self, Self::A3933 | Self::A3939 | Self::A3949),
            auto_power_off_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3931 | Self::A3935
            ),
            button_configuration_write: matches!(
                self,
                Self::A3931 | Self::A3935 | Self::A3933 | Self::A3939
            ),
            button_reset: matches!(self, Self::A3931 | Self::A3935 | Self::A3933 | Self::A3939),
            touch_tone_write: matches!(self, Self::A3931 | Self::A3935 | Self::A3933 | Self::A3939),
            wearing_detection_write: matches!(self, Self::A3933 | Self::A3939),
            ambient_sound_mode_cycle_write: matches!(self, Self::A3933 | Self::A3939),
        }
    }

    /// Whether the legacy button table of this model offers an action id.
    ///
    /// Both button families register the shared `COMMON_ACTIONS` table, whose
    /// ids the write passes through unchanged.
    pub fn button_action_supported(self, action: u8) -> bool {
        self.capabilities().button_configuration_write && BUTTON_ACTION_IDS.contains(&action)
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3062 => "A3062",
            Self::A3931 => "A3931",
            Self::A3933 => "A3933",
            Self::A3935 => "A3935",
            Self::A3939 => "A3939",
            Self::A3949 => "A3949",
            Self::A3954 => "A3954",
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
            Self::A3931 | Self::A3935 => a3931::EQUALIZER_BAND_COUNT,
            Self::A3062 | Self::A3933 | Self::A3939 | Self::A3949 | Self::A3954 => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3931 | Self::A3935 => a3931::EQUALIZER_COMMAND,
            Self::A3933 | Self::A3939 => a3933::EQUALIZER_COMMAND,
            Self::A3062 | Self::A3949 | Self::A3954 => EQUALIZER_COMMAND,
        }
    }

    /// Number of durations in the model's auto power off table.
    ///
    /// A model without the write capability reports zero.
    pub const fn auto_power_off_duration_count(self) -> u8 {
        match self {
            Self::A3028 | Self::A3029 => a3028::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3931 | Self::A3935 => a3931::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3062 | Self::A3933 | Self::A3939 | Self::A3949 | Self::A3954 => 0,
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

    /// The curve a fresh read-back must report on each equalizer channel.
    ///
    /// The A3931 and A3933 families write the requested curve to both channels,
    /// and their state reports both channels separately, so both are expected.
    /// The A3028 and A3062 families expose and write one channel; the models
    /// without an equalizer write expect none.
    pub fn equalizer_expected_state(self, setting: EqualizerSetting) -> StereoEqualizer {
        match self {
            Self::A3931 | Self::A3935 | Self::A3933 | Self::A3939 => StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            },
            Self::A3028 | Self::A3029 | Self::A3062 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            Self::A3949 | Self::A3954 => StereoEqualizer {
                left: None,
                right: None,
            },
        }
    }

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3931 | Self::A3935 => a3931::decode_state(self, body),
            Self::A3933 | Self::A3939 => a3933::decode_state(self, body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// the A3028 family needs the serial that selects its public code, and the
    /// A3933 family needs the serial in its state. The A3931 pair carries no
    /// serial in its state: the separate identity response selects the code.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        let layout_matches = match self {
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3931 | Self::A3935 => a3931::has_confirmed_layout(body),
            Self::A3933 | Self::A3939 => a3933::has_confirmed_layout(body),
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
        };
        let serial_matches = match self {
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3931 | Self::A3935 => true,
            Self::A3933 | Self::A3939 => {
                a3933::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3954 => a3954_state_serial_is_recognized(body),
            Self::A3062 | Self::A3949 => true,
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
            buttons: None,
            touch_tone: None,
            wearing_detection: None,
            ambient_sound_mode_cycle: None,
        })
    }

    /// Builds the driver's measured equalizer write body from a fresh state response.
    ///
    /// The write echoes the state's hear-id fields with hear-id disabled, so the
    /// requested curve is the one in effect. The A3028 family writes only its
    /// eight bands and has no hear-id block; the A3931 pair adds the DRC echo
    /// the legacy builder sends after both channels.
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<Vec<u8>, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::equalizer_write_body(setting, state),
            Self::A3062 => a3062::equalizer_write_body(setting, state),
            Self::A3931 | Self::A3935 => a3931::equalizer_write_body(setting, state),
            Self::A3933 | Self::A3939 => a3933::equalizer_write_body(setting, state),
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
    /// The session can confirm writes of one button's action.
    pub button_configuration_write: bool,
    /// The session can confirm a button reset through the device acknowledgement.
    pub button_reset: bool,
    /// The session can confirm writes of the touch-tone flag.
    pub touch_tone_write: bool,
    /// The session can confirm writes of the wearing-detection flag.
    pub wearing_detection_write: bool,
    /// The session can confirm writes of the ambient sound mode cycle.
    pub ambient_sound_mode_cycle_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoundModeControls {
    Ambient([u8; 3]),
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
    /// clients. A write is confirmed against [`DeviceState::equalizer_left`] and
    /// [`DeviceState::equalizer_right`].
    pub equalizer: Option<EqualizerSetting>,
    /// The curve of the first equalizer channel, when the driver reports it.
    ///
    /// The single-channel families report their one curve here.
    pub equalizer_left: Option<EqualizerSetting>,
    /// The curve of the second equalizer channel, when the driver reports it.
    ///
    /// The A3931 and A3933 families report both channels; the single-channel
    /// families leave this `None`.
    pub equalizer_right: Option<EqualizerSetting>,
    /// Whether the earbuds report that they are connected to each other.
    ///
    /// `None` when the model does not report a TWS status. Settings that need
    /// both earbuds are unavailable while this is `Some(false)`.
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
    /// The reported button entries, when the state carries the configuration
    /// block. An unrecognized enabled byte leaves the whole block unavailable.
    pub buttons: Option<ButtonConfiguration>,
    /// The reported touch-tone flag, when the state carries it.
    pub touch_tone: Option<bool>,
    /// The reported wearing-detection flag, when the state carries it.
    pub wearing_detection: Option<bool>,
    /// The reported ambient sound mode cycle, when the state carries it.
    pub ambient_sound_mode_cycle: Option<SoundModeCycle>,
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
    pub fn a3062_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 6], ModelError> {
        let Some(SoundModeControls::A3062(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        a3062::ambient_sound_mode_write(mode, controls)
    }

    /// Builds the shared four-byte ambient-mode write from the latest measured
    /// controls of the A3028, A3029, A3931, A3933, A3935 and A3939 families.
    pub fn ambient_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 4], ModelError> {
        let Some(SoundModeControls::Ambient(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        ambient_sound_mode_write_body(mode, controls)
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
            AutoPowerOffSetting::Enabled(index)
                if index < self.model.auto_power_off_duration_count() =>
            {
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

    /// Whether an equalizer write is available in this confirmed state.
    ///
    /// The legacy `*_tws` equalizer registration makes the setting unavailable
    /// while the earbuds are not connected to each other. A model that does not
    /// report its TWS status is always available.
    pub fn equalizer_write_available(self) -> bool {
        self.model.capabilities().equalizer_write && self.tws_connected != Some(false)
    }

    /// Whether the state reports every equalizer channel a write expects.
    ///
    /// A stereo write cannot be confirmed by a state that omits one of the
    /// channels it changes.
    pub fn reports_equalizer_channels(self, expected: StereoEqualizer) -> bool {
        expected.left.is_none_or(|_| self.equalizer_left.is_some())
            && expected
                .right
                .is_none_or(|_| self.equalizer_right.is_some())
    }

    /// Builds one button action write and the half a read-back must report.
    ///
    /// The action id is packed into the half byte the reported TWS status
    /// selects, keeping the other half as the device reported it. A button the
    /// device reports disabled for the active half is refused: enabling it takes
    /// the separate `04 83` frame, which a single write does not express.
    pub fn button_write(
        self,
        button: Button,
        gesture: Gesture,
        action: u8,
    ) -> Result<ButtonWrite, ModelError> {
        if !self.model.button_action_supported(action) {
            return Err(ModelError::InvalidButtonWrite);
        }
        let buttons = self.buttons.ok_or(ModelError::InvalidButtonWrite)?;
        let status = buttons
            .status(button, gesture)
            .ok_or(ModelError::InvalidButtonWrite)?;
        let tws_connected = self.tws_connected.ok_or(ModelError::InvalidButtonWrite)?;
        if !status.is_enabled() {
            return Err(ModelError::ButtonUnavailable);
        }
        let packed = if gesture.packs_tws_halves() {
            if tws_connected {
                (status.raw_action() & 0xF0) | action
            } else {
                (action << 4) | (status.raw_action() & 0x0F)
            }
        } else {
            action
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

    /// Validates the reset-button action for the connected model.
    pub fn button_reset(self) -> Result<(), ModelError> {
        if !self.model.capabilities().button_reset {
            return Err(ModelError::InvalidButtonReset);
        }
        Ok(())
    }

    /// Builds the one-byte touch-tone flag write.
    ///
    /// The flag is unavailable when the state does not report it; an unknown
    /// byte decodes as `None` and refuses the write before any frame is sent.
    pub fn touch_tone_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().touch_tone_write || self.touch_tone.is_none() {
            return Err(ModelError::InvalidTouchToneWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the one-byte wearing-detection flag write.
    pub fn wearing_detection_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().wearing_detection_write || self.wearing_detection.is_none() {
            return Err(ModelError::InvalidWearingDetectionWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the one-byte ambient sound mode cycle write.
    pub fn ambient_sound_mode_cycle_write(
        self,
        cycle: SoundModeCycle,
    ) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().ambient_sound_mode_cycle_write
            || self.ambient_sound_mode_cycle.is_none()
        {
            return Err(ModelError::InvalidAmbientSoundModeCycleWrite);
        }
        Ok([cycle.encode()])
    }

    /// Fills firmware fields from the separate identity response.
    ///
    /// The A3931 and A3935 states carry no firmware versions: the pair reads
    /// them from the `01 05` response that also selects the public code. A state
    /// that reports its own firmware versions keeps them.
    pub fn with_identity_firmware(self, identity: Identity) -> Self {
        if identity.model != self.model {
            return self;
        }
        Self {
            firmware_left: self.firmware_left.or(identity.firmware_left),
            firmware_right: self.firmware_right.or(identity.firmware_right),
            ..self
        }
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

/// The equalizer curve a write expects on each channel.
///
/// A driver that reports its channels separately requires every expected channel
/// to match the requested curve; a `None` entry means the write format does not
/// carry that channel or the state does not report it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StereoEqualizer {
    /// The curve the first equalizer channel must report, when it is confirmed.
    pub left: Option<EqualizerSetting>,
    /// The curve the second equalizer channel must report, when it is confirmed.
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
    /// A long press.
    Long,
}

impl Gesture {
    /// The button id byte of the legacy per-button write.
    pub const fn button_id(self) -> u8 {
        match self {
            Self::Double => 0,
            Self::Long => 1,
            Self::Single => 2,
        }
    }

    /// Whether the action byte packs the connected and disconnected ids.
    ///
    /// The legacy registration parses double and long presses with
    /// `ActionKind::TwsLowBits`; single presses carry one id.
    pub const fn packs_tws_halves(self) -> bool {
        matches!(self, Self::Double | Self::Long)
    }

    const fn state_index(self, button: Button) -> usize {
        match (button, self) {
            (Button::Left, Self::Double) => 0,
            (Button::Left, Self::Long) => 1,
            (Button::Right, Self::Double) => 2,
            (Button::Right, Self::Long) => 3,
            (Button::Left, Self::Single) => 4,
            (Button::Right, Self::Single) => 5,
        }
    }
}

/// Number of button entries in the state configuration block.
pub const BUTTON_COUNT: usize = 6;

/// Reported state of one button entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonStatus {
    enabled: bool,
    action: u8,
}

impl ButtonStatus {
    /// Whether the button reacts in the reported TWS state.
    pub const fn is_enabled(self) -> bool {
        self.enabled
    }

    /// The action id for the reported TWS state.
    pub const fn action(self, gesture: Gesture, tws_connected: bool) -> u8 {
        if !gesture.packs_tws_halves() {
            self.action
        } else if tws_connected {
            self.action & 0x0F
        } else {
            self.action >> 4
        }
    }

    const fn raw_action(self) -> u8 {
        self.action
    }
}

/// Button entries of a state that carries the twelve-byte configuration block.
///
/// The entries are ordered by the legacy registration: left double, left long,
/// right double, right long, left single and right single. Every entry is the
/// single enabled flag followed by the raw action byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonConfiguration {
    statuses: [ButtonStatus; BUTTON_COUNT],
}

impl ButtonConfiguration {
    fn decode(bytes: &[u8]) -> Option<Self> {
        let bytes: &[u8; BUTTON_COUNT * 2] = bytes.try_into().ok()?;
        let mut statuses = Vec::with_capacity(BUTTON_COUNT);
        for index in 0..BUTTON_COUNT {
            statuses.push(ButtonStatus {
                enabled: strict_bool(bytes[index * 2])?,
                action: bytes[index * 2 + 1],
            });
        }
        Some(Self {
            statuses: statuses.try_into().ok()?,
        })
    }

    /// The reported entry for one button gesture.
    pub fn status(self, button: Button, gesture: Gesture) -> Option<ButtonStatus> {
        self.statuses.get(gesture.state_index(button)).copied()
    }
}

/// The legacy `set_ambient_sound_mode_cycle` body flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundModeCycle {
    /// Noise canceling participates in the cycle.
    pub noise_canceling: bool,
    /// Transparency participates in the cycle.
    pub transparency: bool,
    /// Normal mode participates in the cycle.
    pub normal: bool,
}

impl SoundModeCycle {
    const NOISE_CANCELING_BIT: u8 = 1 << 0;
    const TRANSPARENCY_BIT: u8 = 1 << 1;
    const NORMAL_BIT: u8 = 1 << 2;

    fn decode(byte: u8) -> Option<Self> {
        if byte & !(Self::NOISE_CANCELING_BIT | Self::TRANSPARENCY_BIT | Self::NORMAL_BIT) != 0 {
            return None;
        }
        Some(Self {
            noise_canceling: byte & Self::NOISE_CANCELING_BIT != 0,
            transparency: byte & Self::TRANSPARENCY_BIT != 0,
            normal: byte & Self::NORMAL_BIT != 0,
        })
    }

    /// Encodes the legacy cycle byte.
    pub const fn encode(self) -> u8 {
        (self.noise_canceling as u8) | ((self.transparency as u8) << 1) | ((self.normal as u8) << 2)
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
    /// Only the half selected when the write was built is compared, matching
    /// the legacy read-back of the button the user changed.
    pub fn matches(self, state: DeviceState) -> bool {
        state.buttons.is_some_and(|buttons| {
            buttons
                .status(self.button, self.gesture)
                .is_some_and(|status| {
                    status.action(self.gesture, self.tws_connected) == self.action
                })
        })
    }
}

/// A decoded `01 05` identity response.
///
/// The 26-byte layout is ten firmware bytes followed by the model serial: the
/// serial selects the public code and the firmware versions belong to the two
/// earbuds. A model whose state reports its own identifiers does not use them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    /// The driver selected by the serial in the response.
    pub model: ModelDriver,
    /// Left earbud firmware, when the response carries a recognized version.
    pub firmware_left: Option<FirmwareVersion>,
    /// Right earbud firmware, when the response carries a recognized version.
    pub firmware_right: Option<FirmwareVersion>,
}

impl Identity {
    /// Decodes an identity response.
    pub fn decode(body: &[u8]) -> Result<Self, ModelError> {
        let model = ModelDriver::identify(body)?;
        // The 31-byte A3954 identity does not use the same firmware layout; its
        // state response carries the versions.
        let (firmware_left, firmware_right) = if body.len() == 26 {
            (
                identity_firmware(&body[0..5]),
                identity_firmware(&body[5..10]),
            )
        } else {
            (None, None)
        };
        Ok(Self {
            model,
            firmware_left,
            firmware_right,
        })
    }
}

/// Parses one identity firmware string, treating an unrecognized one as absent.
fn identity_firmware(bytes: &[u8]) -> Option<FirmwareVersion> {
    FirmwareVersion::parse(bytes).ok().flatten()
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
    /// The confirmed state cannot support an equalizer write: the earbuds are
    /// not connected to each other, or the state does not report every channel
    /// the write changes.
    #[error("device equalizer state is unavailable for a write")]
    EqualizerUnavailable,
    /// The device does not report a writable gaming-mode flag.
    #[error("unsupported device gaming mode write")]
    InvalidGamingModeWrite,
    /// The device does not report a writable auto power off value.
    #[error("unsupported device auto power off write")]
    InvalidAutoPowerOffWrite,
    /// The selected button action or its state is not writable.
    #[error("unsupported device button action write")]
    InvalidButtonWrite,
    /// The button is disabled for the active TWS half and needs the separate
    /// enabled-flag frame that a single write does not carry.
    #[error("device button is disabled and cannot be enabled by a single write")]
    ButtonUnavailable,
    /// The device does not register the reset-buttons action.
    #[error("unsupported device button reset")]
    InvalidButtonReset,
    /// The device does not report a writable touch-tone flag.
    #[error("unsupported device touch tone write")]
    InvalidTouchToneWrite,
    /// The device does not report a writable wearing-detection flag.
    #[error("unsupported device wearing detection write")]
    InvalidWearingDetectionWrite,
    /// The device does not report a writable ambient sound mode cycle.
    #[error("unsupported device ambient sound mode cycle write")]
    InvalidAmbientSoundModeCycleWrite,
    /// A firmware string does not follow the reported version format.
    #[error("invalid device firmware version")]
    InvalidFirmware,
}

/// Decodes one strict flag byte: only `0` and `1` are recognized values.
pub(crate) fn strict_bool(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the twelve-byte button configuration block at the model's offsets.
pub(crate) fn button_configuration(
    body: &[u8],
    offsets: std::ops::Range<usize>,
) -> Option<ButtonConfiguration> {
    ButtonConfiguration::decode(body.get(offsets)?)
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

/// Validates the unexposed ambient-sound-mode control bytes shared by the
/// four-byte families.
///
/// The legacy `SoundModes` structure accepts the documented noise-canceling and
/// transparency values and clamps the custom noise-canceling field, keeping
/// `255` as its unset marker.
fn ambient_sound_mode_controls(
    noise_canceling: u8,
    transparency: u8,
    custom: u8,
) -> Result<[u8; 3], ModelError> {
    if noise_canceling > 3 || transparency > 1 {
        return Err(ModelError::UnknownSoundMode);
    }
    Ok([
        noise_canceling,
        transparency,
        clamp_custom_noise_canceling(custom),
    ])
}

fn clamp_custom_noise_canceling(value: u8) -> u8 {
    if value == u8::MAX {
        value
    } else {
        value.min(10)
    }
}

/// Builds the four-byte ambient sound-mode write shared by the A3028, A3029,
/// A3931, A3933, A3935 and A3939 families.
fn ambient_sound_mode_write_body(
    mode: SoundMode,
    controls: [u8; 3],
) -> Result<[u8; 4], ModelError> {
    let [noise_canceling @ 0..=3, transparency @ 0..=1, custom] = controls else {
        return Err(ModelError::InvalidSoundModeWrite);
    };
    if mode == SoundMode::AirplaneMode {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    // The legacy structure clamps this unexposed field; echo its effective value.
    Ok([
        mode.wire(),
        noise_canceling,
        transparency,
        clamp_custom_noise_canceling(custom),
    ])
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
