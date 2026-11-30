//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3062;
mod a3947;
mod a3949;
mod a3955;
mod equalizer;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3062::{A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_SOUND_MODE_FIELDS};
pub use a3947::{
    A3947_AUTO_POWER_OFF, A3947_BUTTONS, A3947_EQUALIZER_BANDS, A3947_EQUALIZER_PRESET,
    A3947_GAMING_MODE, A3947_GAMING_MODE_COMMAND, A3947_SOUND_MODE_FIELDS,
};
pub use a3949::A3949_GAMING_MODE;
pub use a3955::{
    A3955_ANC_PERSONALIZED_TO_EAR_CANAL, A3955_AUTO_POWER_OFF, A3955_BUTTONS,
    A3955_EQUALIZER_BANDS, A3955_EQUALIZER_PRESET, A3955_SOUND_MODE_FIELDS,
    IMMERSIVE_EXPERIENCE_COMMAND,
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

/// Write one button's action for the earbuds of the reported TWS status.
pub const BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];

/// Write one button's enabled flag for the reported TWS status.
pub const BUTTON_ENABLED_COMMAND: [u8; 2] = [0x04, 0x83];

/// Reset every button action to the device defaults.
pub const RESET_BUTTONS_COMMAND: [u8; 2] = [0x04, 0x82];

/// The measured P40i ear-canal ANC write.
pub const ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND: [u8; 2] = [0x03, 0x90];

/// The action ids the measured Liberty 4 NC and P40i button tables offer.
///
/// The ids come from the legacy `COMMON_ACTIONS` table shared by both drivers.
pub const BUTTON_ACTIONS: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];

/// The action id the legacy table uses for a disabled button.
const DISABLED_BUTTON_ACTION: u8 = 0x0f;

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
    /// Soundcore Liberty 4 NC.
    A3947,
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty 4 Pro.
    A3954,
    /// Soundcore P40i.
    A3955,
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
                Self::A3028 | Self::A3029 | Self::A3062 | Self::A3947 | Self::A3955
            ),
            equalizer_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3062 | Self::A3947 | Self::A3955
            ),
            gaming_mode_write: matches!(self, Self::A3947 | Self::A3949),
            auto_power_off_write: matches!(self, Self::A3028 | Self::A3029),
            immersive_experience_write: matches!(self, Self::A3955),
            extended_sound_mode_write: matches!(self, Self::A3947 | Self::A3955),
            anc_personalized_to_ear_canal_write: matches!(self, Self::A3955),
            button_configuration_write: matches!(self, Self::A3947 | Self::A3955),
            button_reset: matches!(self, Self::A3947 | Self::A3955),
            button_enabled_flags: matches!(self, Self::A3947),
        }
    }

    /// Whether the model's state stores the named extended sound-mode field.
    pub const fn supports_extended_sound_mode(self, setting: ExtendedSoundModeSetting) -> bool {
        match self {
            Self::A3947 => matches!(
                setting,
                ExtendedSoundModeSetting::Transparency(_)
                    | ExtendedSoundModeSetting::NoiseCanceling(
                        NoiseCancelingMode::Manual
                            | NoiseCancelingMode::Adaptive
                            | NoiseCancelingMode::Transportation,
                    )
                    | ExtendedSoundModeSetting::ManualNoiseCanceling(_)
                    | ExtendedSoundModeSetting::Transportation(_)
                    | ExtendedSoundModeSetting::WindNoiseSuppression(_)
                    | ExtendedSoundModeSetting::EnvironmentDetection(_)
            ),
            Self::A3955 => matches!(
                setting,
                ExtendedSoundModeSetting::Transparency(_)
                    | ExtendedSoundModeSetting::NoiseCanceling(
                        NoiseCancelingMode::Manual
                            | NoiseCancelingMode::Adaptive
                            | NoiseCancelingMode::MultiScene,
                    )
                    | ExtendedSoundModeSetting::ManualNoiseCanceling(_)
                    | ExtendedSoundModeSetting::MultiScene(_)
                    | ExtendedSoundModeSetting::WindNoiseSuppression(_)
            ),
            Self::A3028 | Self::A3029 | Self::A3062 | Self::A3949 | Self::A3954 => false,
        }
    }

    /// The model-specific order of the eight measured buttons in the state block.
    pub const fn button_state_index(self, button: Button) -> usize {
        match self {
            Self::A3955 => match button {
                Button::LeftSinglePress => 0,
                Button::RightSinglePress => 1,
                Button::LeftDoublePress => 2,
                Button::RightDoublePress => 3,
                Button::LeftTriplePress => 4,
                Button::RightTriplePress => 5,
                Button::LeftLongPress => 6,
                Button::RightLongPress => 7,
            },
            Self::A3947 | Self::A3028 | Self::A3029 | Self::A3062 | Self::A3949 | Self::A3954 => {
                match button {
                    Button::LeftSinglePress => 0,
                    Button::RightSinglePress => 1,
                    Button::LeftDoublePress => 2,
                    Button::RightDoublePress => 3,
                    Button::LeftLongPress => 4,
                    Button::RightLongPress => 5,
                    Button::LeftTriplePress => 6,
                    Button::RightTriplePress => 7,
                }
            }
        }
    }

    /// The button id of the legacy per-button frame.
    pub const fn button_id(self, button: Button) -> u8 {
        match button {
            Button::LeftSinglePress | Button::RightSinglePress => 2,
            Button::LeftDoublePress | Button::RightDoublePress => 0,
            Button::LeftTriplePress | Button::RightTriplePress => 5,
            Button::LeftLongPress | Button::RightLongPress => 1,
        }
    }

    /// The legacy side byte: zero for the left earbud.
    pub const fn button_side(self, button: Button) -> u8 {
        match button {
            Button::LeftSinglePress
            | Button::LeftDoublePress
            | Button::LeftTriplePress
            | Button::LeftLongPress => 0,
            Button::RightSinglePress
            | Button::RightDoublePress
            | Button::RightTriplePress
            | Button::RightLongPress => 1,
        }
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3062 => "A3062",
            Self::A3947 => "A3947",
            Self::A3949 => "A3949",
            Self::A3954 => "A3954",
            Self::A3955 => "A3955",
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
            Self::A3062 | Self::A3947 | Self::A3949 | Self::A3954 | Self::A3955 => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's gaming-mode write.
    pub const fn gaming_mode_command(self) -> [u8; 2] {
        match self {
            Self::A3947 => A3947_GAMING_MODE_COMMAND,
            Self::A3949 => GAMING_MODE_COMMAND,
            Self::A3028 | Self::A3029 | Self::A3062 | Self::A3954 | Self::A3955 => {
                GAMING_MODE_COMMAND
            }
        }
    }

    /// The measured offset of the gaming-mode flag in the model's state.
    pub const fn gaming_mode_offset(self) -> Option<usize> {
        match self {
            Self::A3947 => Some(A3947_GAMING_MODE),
            Self::A3949 => Some(A3949_GAMING_MODE),
            Self::A3028 | Self::A3029 | Self::A3062 | Self::A3954 | Self::A3955 => None,
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3062 | Self::A3947 | Self::A3949 | Self::A3954 | Self::A3955 => {
                EQUALIZER_COMMAND
            }
        }
    }

    /// Whether the legacy driver gates its equalizer module on the TWS status.
    pub const fn equalizer_requires_connected_tws(self) -> bool {
        matches!(self, Self::A3947 | Self::A3955)
    }

    /// Number of equalizer channels in the model's measured write format.
    ///
    /// The Liberty 4 NC and P40i write both curves of a stereo pair, so a
    /// read-back must report the requested curve on both. The other measured
    /// formats carry one curve.
    pub const fn equalizer_channels(self) -> usize {
        match self {
            Self::A3947 | Self::A3955 => 2,
            Self::A3028 | Self::A3029 | Self::A3062 | Self::A3949 | Self::A3954 => 1,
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

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3947 => a3947::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
            Self::A3955 => a3955::decode_state(body),
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3028 family needs the serial that selects its public code. The
    /// Liberty 4 NC and P40i decoders already require their model serial.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        let layout_matches = match self {
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3947 => body.len() == a3947::STATE_LENGTH,
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
            Self::A3955 => body.len() == a3955::STATE_LENGTH,
        };
        let serial_matches = match self {
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3954 => a3954_state_serial_is_recognized(body),
            Self::A3947 => a3947::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3955 => a3955::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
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
            gaming_mode: None,
            auto_power_off: None,
            extended_sound_modes: None,
            anc_personalized_to_ear_canal: None,
            buttons: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
            tws_connected: None,
        })
    }

    /// Builds the driver's measured equalizer write body from a fresh state response.
    ///
    /// The write echoes the state's hear-id fields with hear-id disabled, so the
    /// requested curve is the one in effect. The A3028 family writes only its
    /// eight bands and has no hear-id block. The Liberty 4 NC and P40i write the
    /// curve twice: as the preset curve and, after the DRC transform, as the
    /// active curve.
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<Vec<u8>, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::equalizer_write_body(setting, state),
            Self::A3062 => a3062::equalizer_write_body(setting, state),
            Self::A3947 => a3947::equalizer_write_body(setting, state),
            Self::A3949 | Self::A3954 => Err(ModelError::InvalidEqualizerWrite),
            Self::A3955 => a3955::equalizer_write_body(setting, state),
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
    /// The session can accept writes of a value the state does not report.
    pub immersive_experience_write: bool,
    /// The session can confirm writes of the extended sound-mode sub-modes.
    pub extended_sound_mode_write: bool,
    /// The session can confirm the P40i ear-canal ANC write from the state.
    pub anc_personalized_to_ear_canal_write: bool,
    /// The session can write one button at a time and confirm it from the state.
    pub button_configuration_write: bool,
    /// The session can send the button reset action.
    pub button_reset: bool,
    /// The state reports a per-button enabled flag before the action byte.
    pub button_enabled_flags: bool,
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
    /// For a stereo format this is the first confirmed channel, kept as the
    /// single-channel view clients already use. The write comparison uses
    /// [`Self::equalizer_left`] and [`Self::equalizer_right`].
    pub equalizer: Option<EqualizerSetting>,
    /// The curve of the first equalizer channel, when reported.
    pub equalizer_left: Option<EqualizerSetting>,
    /// The curve of the second equalizer channel, when the device reports one.
    ///
    /// A stereo write cannot be confirmed unless this channel reports the
    /// requested curve as well.
    pub equalizer_right: Option<EqualizerSetting>,
    /// Whether gaming mode is on, when the device reports a recognized flag.
    pub gaming_mode: Option<bool>,
    /// The reported auto power off value, when the state carries extra fields.
    pub auto_power_off: Option<AutoPowerOff>,
    /// The decoded extended sound-mode block of the Liberty 4 NC and P40i.
    pub extended_sound_modes: Option<ExtendedSoundModes>,
    /// The reported ear-canal ANC flag of the P40i, when the state carries it.
    pub anc_personalized_to_ear_canal: Option<bool>,
    /// The reported button block of the Liberty 4 NC and P40i.
    pub buttons: Option<ButtonConfiguration>,
    /// The firmware of a device with a single battery, if reported.
    pub firmware_device: Option<FirmwareVersion>,
    /// Left earbud firmware, if reported.
    pub firmware_left: Option<FirmwareVersion>,
    /// Right earbud firmware, if reported.
    pub firmware_right: Option<FirmwareVersion>,
    /// Whether the two earbuds report a connected TWS link, when the state
    /// carries the measured status.
    pub tws_connected: Option<bool>,
}

impl DeviceState {
    /// Whether the current state permits an equalizer write.
    ///
    /// The measured Liberty 4 NC and P40i equalizer modules are unavailable while
    /// the earbuds are not both connected. An unrecognized TWS status byte is not
    /// a confirmed connected link, so only an explicit connected value admits the
    /// write. The other models report no TWS status for this gate.
    pub const fn equalizer_write_available(self) -> bool {
        !self.model.equalizer_requires_connected_tws() || matches!(self.tws_connected, Some(true))
    }

    /// Whether the reported equalizer matches the requested curve on every
    /// channel the model writes.
    ///
    /// The Liberty 4 NC and P40i write both stereo channels, so a read-back must
    /// report the requested curve on both; a channel the device does not report
    /// never confirms the write. Formats with one curve keep comparing that one
    /// reported channel.
    pub fn equalizer_matches(self, setting: EqualizerSetting) -> bool {
        if self.model.equalizer_channels() == 1 {
            return self.equalizer == Some(setting);
        }
        self.equalizer_left == Some(setting) && self.equalizer_right == Some(setting)
    }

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

    /// Builds an ambient-mode write from the latest extended sound-mode fields.
    ///
    /// The Liberty 4 NC and P40i share the seven-byte `06 81` layout; only the
    /// ambient-mode byte changes and the other measured controls are echoed.
    pub fn extended_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 7], ModelError> {
        if !self.model.capabilities().extended_sound_mode_write
            || !matches!(
                mode,
                SoundMode::NoiseCanceling | SoundMode::Transparency | SoundMode::Normal
            )
        {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let Some(mut modes) = self.extended_sound_modes else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        modes.block[0] = mode.wire();
        Ok(modes.block)
    }

    /// Builds one extended sound-mode sub-mode write from a fresh state.
    ///
    /// The legacy drivers change these fields through the ordered sound-mode
    /// migration. A field whose migration requirement is already met is a
    /// single `06 81` step, which is the write built here; a field that needs a
    /// parent change first is refused with the named missing step instead of
    /// imitating a multi-step sequence.
    pub fn extended_submode_write(
        self,
        setting: ExtendedSoundModeSetting,
    ) -> Result<[u8; 7], ModelError> {
        if !self.model.supports_extended_sound_mode(setting) {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let Some(modes) = self.extended_sound_modes else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        let ambient = self.sound_mode.ok_or(ModelError::InvalidSoundModeWrite)?;
        modes.with_change(self.model, setting, ambient)
    }

    /// Whether a fresh state reports the requested extended sub-mode value.
    pub fn extended_submode_matches(self, setting: ExtendedSoundModeSetting) -> bool {
        let Some(modes) = self.extended_sound_modes else {
            return false;
        };
        match setting {
            ExtendedSoundModeSetting::Transparency(value) => modes.transparency_mode == Some(value),
            ExtendedSoundModeSetting::NoiseCanceling(value) => {
                modes.noise_canceling_mode == Some(value)
            }
            ExtendedSoundModeSetting::ManualNoiseCanceling(level) => {
                modes.manual_noise_canceling == Some(level)
            }
            ExtendedSoundModeSetting::Transportation(value) => {
                modes.transportation_mode == Some(value)
            }
            ExtendedSoundModeSetting::MultiScene(value) => {
                modes.multi_scene_noise_canceling == Some(value)
            }
            ExtendedSoundModeSetting::WindNoiseSuppression(enabled) => {
                modes.wind_noise_suppression == Some(enabled)
            }
            ExtendedSoundModeSetting::EnvironmentDetection(enabled) => {
                modes.environment_detection == Some(enabled)
            }
        }
    }

    /// Builds the P40i ear-canal ANC write.
    pub fn anc_personalized_to_ear_canal_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self
            .model
            .capabilities()
            .anc_personalized_to_ear_canal_write
            || self.anc_personalized_to_ear_canal.is_none()
        {
            return Err(ModelError::InvalidAncPersonalizedWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Whether a fresh state reports the requested ear-canal ANC flag.
    pub fn anc_personalized_to_ear_canal_matches(self, enabled: bool) -> bool {
        self.anc_personalized_to_ear_canal == Some(enabled)
    }

    /// The action the model reports for one button in the current TWS state.
    ///
    /// A disabled button and an action the legacy table does not offer both
    /// report no action.
    pub fn button_action(self, button: Button) -> Option<u8> {
        let connected = self.tws_connected?;
        let action = self
            .buttons?
            .status(self.model, button)
            .reported(connected)?;
        BUTTON_ACTIONS.contains(&action).then_some(action)
    }

    /// Whether the state reports the button as enabled, when it carries a flag.
    pub fn button_enabled(self, button: Button) -> Option<bool> {
        let connected = self.tws_connected?;
        self.buttons?.status(self.model, button).enabled(connected)
    }

    /// Builds a per-button action write for the reported TWS state.
    ///
    /// The action byte preserves the other TWS half. `None` disables the button
    /// with the legacy disabled id. Models that report an enabled flag also get
    /// the `04 83` frame when the flag differs from the enabled target, so the
    /// two legacy frames are sent as one operation.
    pub fn button_write(
        self,
        button: Button,
        action: Option<u8>,
    ) -> Result<ButtonWrite, ModelError> {
        if !self.model.capabilities().button_configuration_write {
            return Err(ModelError::InvalidButtonWrite);
        }
        let connected = self.tws_connected.ok_or(ModelError::InvalidButtonWrite)?;
        let buttons = self.buttons.ok_or(ModelError::InvalidButtonWrite)?;
        if action.is_some_and(|action| !BUTTON_ACTIONS.contains(&action)) {
            return Err(ModelError::InvalidButtonWrite);
        }
        let status = buttons.status(self.model, button);
        let target_action = action.unwrap_or(DISABLED_BUTTON_ACTION);
        let side = self.model.button_side(button);
        let button_id = self.model.button_id(button);
        let body = [
            side,
            button_id,
            status.action_byte(connected, target_action),
        ];
        let expected_enabled = if self.model.capabilities().button_enabled_flags {
            let current = status
                .enabled(connected)
                .ok_or(ModelError::InvalidButtonWrite)?;
            let enabled =
                (!current).then_some([side, button_id, status.enabled_byte(connected, true)]);
            Some(enabled)
        } else {
            None
        };
        Ok(ButtonWrite {
            body,
            enabled: expected_enabled.flatten(),
            expected: ButtonExpectation {
                connected,
                action: target_action,
                enabled: expected_enabled.map(|_| true),
            },
        })
    }

    /// Whether a fresh state reports the expected button status half.
    pub fn button_write_matches(self, button: Button, expected: ButtonExpectation) -> bool {
        let Some(buttons) = self.buttons else {
            return false;
        };
        let status = buttons.status(self.model, button);
        status.action(expected.connected) == expected.action
            && expected
                .enabled
                .is_none_or(|enabled| status.enabled(expected.connected) == Some(enabled))
    }

    /// Checks that the model can send the reset action.
    pub fn button_reset(self) -> Result<(), ModelError> {
        if !self.model.capabilities().button_reset {
            return Err(ModelError::InvalidButtonReset);
        }
        Ok(())
    }

    /// Builds a write for an action the state does not report.
    ///
    /// The P40i immersive experience has no readable field, so the session can
    /// only confirm the device's acceptance of this one-byte body.
    pub fn immersive_experience_write(
        self,
        experience: ImmersiveExperience,
    ) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().immersive_experience_write {
            return Err(ModelError::InvalidImmersiveExperienceWrite);
        }
        Ok(a3955::immersive_experience_write(experience))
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

/// The P40i immersive-experience value.
///
/// The legacy driver records the measured write value and notes that the state
/// update does not report the current experience, so this setting is write-only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmersiveExperience {
    /// Immersive experience disabled.
    Disabled,
    /// Gaming mode.
    GamingMode,
    /// Movie mode.
    MovieMode,
}

impl ImmersiveExperience {
    /// The one-byte wire value of the immersive experience.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Disabled => 0,
            Self::GamingMode => 1,
            Self::MovieMode => 2,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::GamingMode => "GamingMode",
            Self::MovieMode => "MovieMode",
        }
    }
}

/// Transparency sub-mode of the measured extended sound modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransparencyMode {
    /// Fully transparent.
    FullyTransparent,
    /// Vocal mode.
    VocalMode,
}

impl TransparencyMode {
    /// The wire value of the sub-mode.
    pub const fn wire(self) -> u8 {
        match self {
            Self::FullyTransparent => 0,
            Self::VocalMode => 1,
        }
    }

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::FullyTransparent => "FullyTransparent",
            Self::VocalMode => "VocalMode",
        }
    }

    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::FullyTransparent),
            1 => Some(Self::VocalMode),
            _ => None,
        }
    }
}

/// Noise-canceling sub-mode of the measured extended sound modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoiseCancelingMode {
    /// Manual level.
    Manual,
    /// Adaptive level.
    Adaptive,
    /// Transportation scenario selector.
    Transportation,
    /// Multi-scene scenario selector.
    MultiScene,
}

impl NoiseCancelingMode {
    /// The wire value of the sub-mode.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Manual => 0,
            Self::Adaptive => 1,
            Self::Transportation | Self::MultiScene => 2,
        }
    }

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Adaptive => "Adaptive",
            Self::Transportation => "Transportation",
            Self::MultiScene => "MultiScene",
        }
    }

    fn decode(model: ModelDriver, byte: u8) -> Option<Self> {
        match (model, byte) {
            (ModelDriver::A3947, 0) | (ModelDriver::A3955, 0) => Some(Self::Manual),
            (ModelDriver::A3947, 1) | (ModelDriver::A3955, 1) => Some(Self::Adaptive),
            (ModelDriver::A3947, 2) => Some(Self::Transportation),
            (ModelDriver::A3955, 2) => Some(Self::MultiScene),
            _ => None,
        }
    }
}

/// Transportation scenario of the Liberty 4 NC noise-canceling sub-mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportationMode {
    /// Plane.
    Plane,
    /// Train.
    Train,
    /// Bus.
    Bus,
    /// Car.
    Car,
}

impl TransportationMode {
    /// The wire value of the scenario.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Plane => 0,
            Self::Train => 1,
            Self::Bus => 2,
            Self::Car => 3,
        }
    }

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Plane => "Plane",
            Self::Train => "Train",
            Self::Bus => "Bus",
            Self::Car => "Car",
        }
    }

    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Plane),
            1 => Some(Self::Train),
            2 => Some(Self::Bus),
            3 => Some(Self::Car),
            _ => None,
        }
    }
}

/// Multi-scene scenario of the P40i noise-canceling sub-mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultiSceneNoiseCanceling {
    /// Transport.
    Transport,
    /// Outdoor.
    Outdoor,
    /// Indoor.
    Indoor,
    /// The legacy parser accepts the value but the setting table does not offer it.
    Custom,
}

impl MultiSceneNoiseCanceling {
    /// The wire value of the scenario.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Transport => 0,
            Self::Outdoor => 1,
            Self::Indoor => 2,
            Self::Custom => 3,
        }
    }

    /// Whether the legacy setting table offers the scenario for a write.
    pub const fn is_selectable(self) -> bool {
        !matches!(self, Self::Custom)
    }

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Transport => "Transport",
            Self::Outdoor => "Outdoor",
            Self::Indoor => "Indoor",
            Self::Custom => "Custom",
        }
    }

    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Transport),
            1 => Some(Self::Outdoor),
            2 => Some(Self::Indoor),
            3 => Some(Self::Custom),
            _ => None,
        }
    }
}

/// One extended sound-mode field the session can write on its own step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendedSoundModeSetting {
    /// Transparency sub-mode.
    Transparency(TransparencyMode),
    /// Noise-canceling sub-mode.
    NoiseCanceling(NoiseCancelingMode),
    /// Manual noise-canceling level on the device's one-to-five scale.
    ManualNoiseCanceling(u8),
    /// Transportation scenario.
    Transportation(TransportationMode),
    /// Multi-scene scenario.
    MultiScene(MultiSceneNoiseCanceling),
    /// Wind-noise suppression flag.
    WindNoiseSuppression(bool),
    /// Environment detection flag.
    EnvironmentDetection(bool),
}

impl ExtendedSoundModeSetting {
    /// The field name used in the typed migration refusal and in diagnostics.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Transparency(_) => "transparency mode",
            Self::NoiseCanceling(_) => "noise canceling mode",
            Self::ManualNoiseCanceling(_) => "manual noise canceling",
            Self::Transportation(_) => "transportation mode",
            Self::MultiScene(_) => "multi-scene noise canceling",
            Self::WindNoiseSuppression(_) => "wind noise suppression",
            Self::EnvironmentDetection(_) => "environment detection",
        }
    }
}

/// The decoded seven-byte extended sound-mode block of the Liberty 4 NC and P40i.
///
/// Every field the legacy parser accepts is decoded into a value; a byte outside
/// the documented set decodes as `None`, never as a known default. The raw block
/// is kept so a sub-mode write can echo the fields it does not change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtendedSoundModes {
    block: [u8; 7],
    /// Manual noise-canceling level, when the state reports a documented value.
    pub manual_noise_canceling: Option<u8>,
    /// Adaptive noise-canceling level, when the state reports a documented value.
    pub adaptive_noise_canceling: Option<u8>,
    /// Transparency sub-mode.
    pub transparency_mode: Option<TransparencyMode>,
    /// Noise-canceling sub-mode.
    pub noise_canceling_mode: Option<NoiseCancelingMode>,
    /// Wind-noise suppression flag.
    pub wind_noise_suppression: Option<bool>,
    /// Wind-noise detection flag.
    pub wind_noise_detected: Option<bool>,
    /// Environment-detection flag of the Liberty 4 NC.
    pub environment_detection: Option<bool>,
    /// Transportation scenario of the Liberty 4 NC.
    pub transportation_mode: Option<TransportationMode>,
    /// Multi-scene scenario of the P40i.
    pub multi_scene_noise_canceling: Option<MultiSceneNoiseCanceling>,
    /// Adaptive-sensitivity byte of the P40i, read-only for the pilot.
    pub adaptive_sensitivity_level: Option<u8>,
}

impl ExtendedSoundModes {
    /// Builds the single-step write for one sub-mode from a fresh block.
    fn with_change(
        self,
        model: ModelDriver,
        setting: ExtendedSoundModeSetting,
        ambient: SoundMode,
    ) -> Result<[u8; 7], ModelError> {
        let mut block = self.block;
        match setting {
            ExtendedSoundModeSetting::Transparency(value) => {
                if ambient != SoundMode::Transparency {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                block[2] = value.wire();
            }
            ExtendedSoundModeSetting::NoiseCanceling(value) => {
                if !model.supports_extended_sound_mode(setting) {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                if ambient != SoundMode::NoiseCanceling {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                block[3] = value.wire();
            }
            ExtendedSoundModeSetting::ManualNoiseCanceling(level) => {
                if !(1..=5).contains(&level) {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                if ambient != SoundMode::NoiseCanceling {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                match self.noise_canceling_mode {
                    Some(NoiseCancelingMode::Manual) => {}
                    Some(_) => return Err(ModelError::AncSubmodeMigration(setting.code())),
                    None => {
                        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
                    }
                }
                block[1] = (level << 4) | (block[1] & 0x0f);
            }
            ExtendedSoundModeSetting::Transportation(value) => {
                if model != ModelDriver::A3947 {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                match self.noise_canceling_mode {
                    Some(NoiseCancelingMode::Transportation) => {}
                    Some(_) => return Err(ModelError::AncSubmodeMigration(setting.code())),
                    None => {
                        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
                    }
                }
                block[6] = value.wire();
            }
            ExtendedSoundModeSetting::MultiScene(value) => {
                if model != ModelDriver::A3955 || !value.is_selectable() {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                match self.noise_canceling_mode {
                    Some(NoiseCancelingMode::MultiScene) => {}
                    Some(_) => return Err(ModelError::AncSubmodeMigration(setting.code())),
                    None => {
                        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
                    }
                }
                block[6] = value.wire();
            }
            ExtendedSoundModeSetting::WindNoiseSuppression(enabled) => {
                if !matches!(ambient, SoundMode::NoiseCanceling | SoundMode::Transparency) {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                block[4] = (block[4] & !1) | u8::from(enabled);
            }
            ExtendedSoundModeSetting::EnvironmentDetection(enabled) => {
                if model != ModelDriver::A3947 {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                match self.noise_canceling_mode {
                    Some(NoiseCancelingMode::Adaptive) => {}
                    Some(_) => return Err(ModelError::AncSubmodeMigration(setting.code())),
                    None => {
                        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
                    }
                }
                block[5] = u8::from(enabled);
            }
        }
        Ok(block)
    }
}

/// One control button of the measured Liberty 4 NC and P40i layouts.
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
    /// Left earbud triple press.
    LeftTriplePress,
    /// Right earbud triple press.
    RightTriplePress,
    /// Left earbud long press.
    LeftLongPress,
    /// Right earbud long press.
    RightLongPress,
}

impl Button {
    /// Every button in the order the legacy registration lists the press kinds.
    pub const ALL: [Self; 8] = [
        Self::LeftSinglePress,
        Self::RightSinglePress,
        Self::LeftDoublePress,
        Self::RightDoublePress,
        Self::LeftTriplePress,
        Self::RightTriplePress,
        Self::LeftLongPress,
        Self::RightLongPress,
    ];

    /// Returns the stable code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::LeftSinglePress => "LeftSinglePress",
            Self::RightSinglePress => "RightSinglePress",
            Self::LeftDoublePress => "LeftDoublePress",
            Self::RightDoublePress => "RightDoublePress",
            Self::LeftTriplePress => "LeftTriplePress",
            Self::RightTriplePress => "RightTriplePress",
            Self::LeftLongPress => "LeftLongPress",
            Self::RightLongPress => "RightLongPress",
        }
    }
}

/// The TWS-aware enabled state and action ids of one button.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ButtonStatus {
    enabled: Option<[bool; 2]>,
    actions: [u8; 2],
}

impl ButtonStatus {
    pub(crate) fn decode(enabled: Option<u8>, action: u8) -> Self {
        Self {
            enabled: enabled.map(|byte| [byte & 0x0f == 1, byte >> 4 == 1]),
            actions: [action & 0x0f, action >> 4],
        }
    }

    /// The action id for the reported TWS state.
    pub fn action(self, connected: bool) -> u8 {
        self.actions[Self::half(connected)]
    }

    /// The enabled flag for the reported TWS state, when the model reports one.
    pub fn enabled(self, connected: bool) -> Option<bool> {
        self.enabled.map(|enabled| enabled[Self::half(connected)])
    }

    /// The action the legacy reader reports, or `None` for a disabled button.
    pub fn reported(self, connected: bool) -> Option<u8> {
        let action = self.action(connected);
        (action != DISABLED_BUTTON_ACTION).then_some(action)
    }

    pub(crate) fn action_byte(self, connected: bool, action: u8) -> u8 {
        if connected {
            (self.actions[1] << 4) | action
        } else {
            (action << 4) | self.actions[0]
        }
    }

    pub(crate) fn enabled_byte(self, connected: bool, enabled: bool) -> u8 {
        let flags = self.enabled.unwrap_or([false, false]);
        let flags = if connected {
            [enabled, flags[1]]
        } else {
            [flags[0], enabled]
        };
        (u8::from(flags[1]) << 4) | u8::from(flags[0])
    }

    fn half(connected: bool) -> usize {
        usize::from(!connected)
    }
}

/// The TWS-aware button block of the measured layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonConfiguration {
    bytes: [u8; 16],
    enabled_flags: bool,
}

impl ButtonConfiguration {
    pub(crate) fn decode(body: &[u8], enabled_flags: bool) -> Option<Self> {
        let width = if enabled_flags { 16 } else { 8 };
        let mut bytes = [0u8; 16];
        bytes[..width].copy_from_slice(body.get(..width)?);
        Some(Self {
            bytes,
            enabled_flags,
        })
    }

    /// The decoded status of one button.
    pub fn status(self, model: ModelDriver, button: Button) -> ButtonStatus {
        let index = model.button_state_index(button);
        if self.enabled_flags {
            ButtonStatus::decode(Some(self.bytes[index * 2]), self.bytes[index * 2 + 1])
        } else {
            ButtonStatus::decode(None, self.bytes[index])
        }
    }
}

/// A per-button write and the status half its read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonWrite {
    body: [u8; 3],
    enabled: Option<[u8; 3]>,
    expected: ButtonExpectation,
}

impl ButtonWrite {
    /// The three-byte `04 81` body.
    pub const fn body(self) -> [u8; 3] {
        self.body
    }

    /// The optional three-byte `04 83` body of a model with an enabled flag.
    pub const fn enabled(self) -> Option<[u8; 3]> {
        self.enabled
    }

    /// The expectation for the read-back.
    pub const fn expected(self) -> ButtonExpectation {
        self.expected
    }
}

/// The TWS half of a button status a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonExpectation {
    connected: bool,
    action: u8,
    enabled: Option<bool>,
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
    /// The device does not support the write-only immersive experience.
    #[error("unsupported device immersive experience write")]
    InvalidImmersiveExperienceWrite,
    /// A firmware string does not follow the reported version format.
    #[error("invalid device firmware version")]
    InvalidFirmware,
    /// The extended sub-mode needs the ordered legacy migration sequence.
    #[error("the {0} change needs the legacy ordered sound-mode migration")]
    AncSubmodeMigration(&'static str),
    /// The state does not report a recognized value for a field the write needs.
    #[error("the {0} field is not a recognized device value")]
    UnknownSoundModeField(&'static str),
    /// The device does not support the P40i ear-canal ANC write.
    #[error("unsupported device ear-canal ANC write")]
    InvalidAncPersonalizedWrite,
    /// The selected button action does not match the model's legacy table.
    #[error("unsupported device button write")]
    InvalidButtonWrite,
    /// The device does not support the button reset action.
    #[error("unsupported device button reset")]
    InvalidButtonReset,
}

/// Decodes the seven extended sound-mode fields and their ambient mode.
///
/// A byte outside the documented set decodes as `None` where the field is
/// readable, never as a known default: such a value does not confirm a write and
/// cannot satisfy a sub-mode migration requirement. The raw block is retained so
/// a single-step write can echo the fields it does not change. An unrecognized
/// ambient byte leaves the whole state unusable, matching the existing decoder.
fn decode_extended_sound_modes(
    model: ModelDriver,
    body: &[u8],
) -> Result<(SoundMode, ExtendedSoundModes), ModelError> {
    let fields = match model {
        ModelDriver::A3947 => A3947_SOUND_MODE_FIELDS,
        ModelDriver::A3955 => A3955_SOUND_MODE_FIELDS,
        _ => return Err(ModelError::UnknownModel),
    };
    let block: [u8; 7] = body
        .get(fields)
        .and_then(|controls| controls.try_into().ok())
        .ok_or(ModelError::IncompleteState)?;
    let mode = match block[0] {
        0 => SoundMode::NoiseCanceling,
        1 => SoundMode::Transparency,
        2 => SoundMode::Normal,
        _ => return Err(ModelError::UnknownSoundMode),
    };
    let (manual_noise_canceling, adaptive_noise_canceling) = match model {
        ModelDriver::A3947 => (
            Some(block[1] >> 4).filter(|level| *level <= 5),
            Some(block[1] & 0x0f).filter(|level| *level <= 5),
        ),
        ModelDriver::A3955 => (
            Some(block[1] >> 4).filter(|level| (1..=5).contains(level)),
            Some(block[1] & 0x0f).filter(|level| (1..=3).contains(level)),
        ),
        _ => (None, None),
    };
    let (environment_detection, transportation_mode, multi_scene, adaptive_sensitivity_level) =
        match model {
            ModelDriver::A3947 => (
                match block[5] {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                },
                TransportationMode::decode(block[6]),
                None,
                None,
            ),
            ModelDriver::A3955 => (
                None,
                None,
                MultiSceneNoiseCanceling::decode(block[6]),
                Some(block[5]),
            ),
            _ => (None, None, None, None),
        };
    Ok((
        mode,
        ExtendedSoundModes {
            block,
            manual_noise_canceling,
            adaptive_noise_canceling,
            transparency_mode: TransparencyMode::decode(block[2]),
            noise_canceling_mode: NoiseCancelingMode::decode(model, block[3]),
            wind_noise_suppression: Some(block[4] & 1 != 0),
            wind_noise_detected: Some(block[4] & 2 != 0),
            environment_detection,
            transportation_mode,
            multi_scene_noise_canceling: multi_scene,
            adaptive_sensitivity_level,
        },
    ))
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
                ModelDriver::A3947,
                include_bytes!("../../../data/a3947-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3954,
                include_bytes!("../../../data/a3954-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3955,
                include_bytes!("../../../data/a3955-pilot-state.bin").as_slice(),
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

    const A3947_STATE: &[u8] = include_bytes!("../../../data/a3947-pilot-state.bin");
    const A3955_STATE: &[u8] = include_bytes!("../../../data/a3955-pilot-state.bin");

    fn state_body(frame: &[u8]) -> Vec<u8> {
        frame[9..frame.len() - 1].to_vec()
    }

    fn patched(frame: &[u8], edits: &[(usize, u8)]) -> Vec<u8> {
        let mut body = state_body(frame);
        for (offset, value) in edits {
            body[*offset] = *value;
        }
        body
    }

    fn decode_body(model: ModelDriver, body: &[u8]) -> DeviceState {
        model.decode_state(body).expect("measured state")
    }

    fn liberty() -> DeviceState {
        decode_body(ModelDriver::A3947, &state_body(A3947_STATE))
    }

    fn p40i() -> DeviceState {
        decode_body(ModelDriver::A3955, &state_body(A3955_STATE))
    }

    #[test]
    fn extended_sound_modes_decode_the_measured_liberty_state() {
        let state = liberty();
        let modes = state.extended_sound_modes.expect("extended fields");
        assert_eq!(modes.manual_noise_canceling, Some(5));
        assert_eq!(modes.adaptive_noise_canceling, Some(0));
        assert_eq!(modes.transparency_mode, Some(TransparencyMode::VocalMode));
        assert_eq!(modes.noise_canceling_mode, Some(NoiseCancelingMode::Manual));
        assert_eq!(modes.wind_noise_suppression, Some(true));
        assert_eq!(modes.wind_noise_detected, Some(false));
        assert_eq!(modes.environment_detection, Some(true));
        assert_eq!(modes.transportation_mode, Some(TransportationMode::Car));
        assert_eq!(modes.multi_scene_noise_canceling, None);
        // The measured button block decodes in the legacy parse order.
        assert_eq!(state.button_action(Button::LeftSinglePress), Some(6));
        assert_eq!(state.button_action(Button::RightSinglePress), Some(5));
        assert_eq!(state.button_action(Button::LeftDoublePress), Some(2));
        assert_eq!(state.button_action(Button::RightDoublePress), Some(3));
        assert_eq!(state.button_action(Button::LeftTriplePress), Some(1));
        assert_eq!(state.button_action(Button::RightTriplePress), Some(0));
        assert_eq!(state.button_action(Button::LeftLongPress), Some(4));
        assert_eq!(state.button_action(Button::RightLongPress), Some(4));
        // The enabled flag is decoded but the legacy driver ignores it for
        // A3947, so the triple-press buttons still report their actions.
        assert_eq!(state.button_enabled(Button::LeftTriplePress), Some(false));
        assert_eq!(state.button_enabled(Button::LeftSinglePress), Some(true));
    }

    #[test]
    fn extended_sound_modes_decode_the_measured_p40i_state() {
        let state = p40i();
        let modes = state.extended_sound_modes.expect("extended fields");
        assert_eq!(modes.manual_noise_canceling, Some(5));
        assert_eq!(modes.adaptive_noise_canceling, Some(1));
        assert_eq!(modes.transparency_mode, Some(TransparencyMode::VocalMode));
        assert_eq!(
            modes.noise_canceling_mode,
            Some(NoiseCancelingMode::MultiScene)
        );
        assert_eq!(modes.wind_noise_suppression, Some(true));
        assert_eq!(modes.wind_noise_detected, Some(false));
        assert_eq!(modes.environment_detection, None);
        assert_eq!(
            modes.multi_scene_noise_canceling,
            Some(MultiSceneNoiseCanceling::Outdoor)
        );
        assert_eq!(modes.adaptive_sensitivity_level, Some(0xff));
        assert_eq!(state.anc_personalized_to_ear_canal, Some(true));
        assert_eq!(state.button_action(Button::LeftSinglePress), None);
        assert_eq!(state.button_action(Button::RightSinglePress), None);
        assert_eq!(state.button_action(Button::LeftDoublePress), Some(3));
        assert_eq!(state.button_action(Button::RightDoublePress), Some(6));
        assert_eq!(state.button_action(Button::LeftTriplePress), Some(4));
        assert_eq!(state.button_action(Button::RightTriplePress), None);
        assert_eq!(state.button_action(Button::LeftLongPress), Some(4));
        assert_eq!(state.button_action(Button::RightLongPress), Some(4));
    }

    #[test]
    fn liberty_submode_writes_change_one_field_and_echo_the_rest() {
        let fields = A3947_SOUND_MODE_FIELDS.start;
        let liberty =
            |edits: &[(usize, u8)]| decode_body(ModelDriver::A3947, &patched(A3947_STATE, edits));
        assert_eq!(
            liberty(&[]).extended_submode_write(ExtendedSoundModeSetting::NoiseCanceling(
                NoiseCancelingMode::Adaptive,
            )),
            Ok([0x00, 0x50, 0x01, 0x01, 0x01, 0x01, 0x03])
        );
        assert_eq!(
            liberty(&[]).extended_submode_write(ExtendedSoundModeSetting::ManualNoiseCanceling(3)),
            Ok([0x00, 0x30, 0x01, 0x00, 0x01, 0x01, 0x03])
        );
        assert_eq!(
            liberty(&[])
                .extended_submode_write(ExtendedSoundModeSetting::WindNoiseSuppression(false)),
            Ok([0x00, 0x50, 0x01, 0x00, 0x00, 0x01, 0x03])
        );
        assert_eq!(
            liberty(&[(fields, 0x01)]).extended_submode_write(
                ExtendedSoundModeSetting::Transparency(TransparencyMode::FullyTransparent)
            ),
            Ok([0x01, 0x50, 0x00, 0x00, 0x01, 0x01, 0x03])
        );
        assert_eq!(
            liberty(&[(fields + 3, 0x02)]).extended_submode_write(
                ExtendedSoundModeSetting::Transportation(TransportationMode::Bus)
            ),
            Ok([0x00, 0x50, 0x01, 0x02, 0x01, 0x01, 0x02])
        );
        assert_eq!(
            liberty(&[(fields + 3, 0x01)])
                .extended_submode_write(ExtendedSoundModeSetting::EnvironmentDetection(false)),
            Ok([0x00, 0x50, 0x01, 0x01, 0x01, 0x00, 0x03])
        );
    }

    #[test]
    fn liberty_submode_transitions_that_need_the_migration_are_refused() {
        let fields = A3947_SOUND_MODE_FIELDS.start;
        let liberty =
            |edits: &[(usize, u8)]| decode_body(ModelDriver::A3947, &patched(A3947_STATE, edits));
        assert_eq!(
            liberty(&[]).extended_submode_write(ExtendedSoundModeSetting::Transparency(
                TransparencyMode::VocalMode
            )),
            Err(ModelError::AncSubmodeMigration("transparency mode"))
        );
        assert_eq!(
            liberty(&[]).extended_submode_write(ExtendedSoundModeSetting::Transportation(
                TransportationMode::Plane
            )),
            Err(ModelError::AncSubmodeMigration("transportation mode"))
        );
        assert_eq!(
            liberty(&[])
                .extended_submode_write(ExtendedSoundModeSetting::EnvironmentDetection(true)),
            Err(ModelError::AncSubmodeMigration("environment detection"))
        );
        assert_eq!(
            liberty(&[(fields, 0x02)]).extended_submode_write(
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Manual)
            ),
            Err(ModelError::AncSubmodeMigration("noise canceling mode"))
        );
        assert_eq!(
            liberty(&[(fields, 0x02)])
                .extended_submode_write(ExtendedSoundModeSetting::WindNoiseSuppression(true)),
            Err(ModelError::AncSubmodeMigration("wind noise suppression"))
        );
        assert_eq!(
            liberty(&[(fields + 3, 0x01)])
                .extended_submode_write(ExtendedSoundModeSetting::ManualNoiseCanceling(4)),
            Err(ModelError::AncSubmodeMigration("manual noise canceling"))
        );
    }

    #[test]
    fn p40i_submode_writes_change_one_field_and_echo_the_rest() {
        let fields = A3955_SOUND_MODE_FIELDS.start;
        let p40i =
            |edits: &[(usize, u8)]| decode_body(ModelDriver::A3955, &patched(A3955_STATE, edits));
        assert_eq!(
            p40i(&[]).extended_submode_write(ExtendedSoundModeSetting::NoiseCanceling(
                NoiseCancelingMode::Adaptive
            )),
            Ok([0x00, 0x51, 0x01, 0x01, 0x01, 0xff, 0x01])
        );
        assert_eq!(
            p40i(&[(fields + 3, 0x00)])
                .extended_submode_write(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Ok([0x00, 0x21, 0x01, 0x00, 0x01, 0xff, 0x01])
        );
        assert_eq!(
            p40i(&[]).extended_submode_write(ExtendedSoundModeSetting::MultiScene(
                MultiSceneNoiseCanceling::Indoor
            )),
            Ok([0x00, 0x51, 0x01, 0x02, 0x01, 0xff, 0x02])
        );
        assert_eq!(
            p40i(&[]).extended_submode_write(ExtendedSoundModeSetting::WindNoiseSuppression(false)),
            Ok([0x00, 0x51, 0x01, 0x02, 0x00, 0xff, 0x01])
        );
        assert_eq!(
            p40i(&[(fields, 0x01)]).extended_submode_write(ExtendedSoundModeSetting::Transparency(
                TransparencyMode::FullyTransparent
            )),
            Ok([0x01, 0x51, 0x00, 0x02, 0x01, 0xff, 0x01])
        );
    }

    #[test]
    fn p40i_submode_transitions_that_need_the_migration_are_refused() {
        let fields = A3955_SOUND_MODE_FIELDS.start;
        let p40i =
            |edits: &[(usize, u8)]| decode_body(ModelDriver::A3955, &patched(A3955_STATE, edits));
        assert_eq!(
            p40i(&[]).extended_submode_write(ExtendedSoundModeSetting::Transparency(
                TransparencyMode::FullyTransparent
            )),
            Err(ModelError::AncSubmodeMigration("transparency mode"))
        );
        assert_eq!(
            p40i(&[(fields, 0x02)]).extended_submode_write(
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Manual)
            ),
            Err(ModelError::AncSubmodeMigration("noise canceling mode"))
        );
        assert_eq!(
            p40i(&[(fields + 3, 0x00)]).extended_submode_write(
                ExtendedSoundModeSetting::MultiScene(MultiSceneNoiseCanceling::Indoor)
            ),
            Err(ModelError::AncSubmodeMigration(
                "multi-scene noise canceling"
            ))
        );
        assert_eq!(
            p40i(&[(fields, 0x02)])
                .extended_submode_write(ExtendedSoundModeSetting::WindNoiseSuppression(false)),
            Err(ModelError::AncSubmodeMigration("wind noise suppression"))
        );
        // The P40i has no transportation or environment-detection field.
        assert_eq!(
            p40i(&[]).extended_submode_write(ExtendedSoundModeSetting::Transportation(
                TransportationMode::Car
            )),
            Err(ModelError::InvalidSoundModeWrite)
        );
        assert_eq!(
            p40i(&[]).extended_submode_write(ExtendedSoundModeSetting::EnvironmentDetection(true)),
            Err(ModelError::InvalidSoundModeWrite)
        );
    }

    #[test]
    fn unknown_submode_bytes_decode_as_none_and_do_not_confirm_a_write() {
        let fields = A3947_SOUND_MODE_FIELDS.start;
        let unknown_mode = decode_body(
            ModelDriver::A3947,
            &patched(A3947_STATE, &[(fields + 3, 0x03)]),
        );
        assert_eq!(
            unknown_mode
                .extended_sound_modes
                .expect("extended fields")
                .noise_canceling_mode,
            None
        );
        assert_eq!(
            unknown_mode.extended_submode_write(ExtendedSoundModeSetting::ManualNoiseCanceling(2)),
            Err(ModelError::UnknownSoundModeField("noise canceling mode"))
        );
        assert!(
            !unknown_mode
                .extended_submode_matches(ExtendedSoundModeSetting::ManualNoiseCanceling(2))
        );
        // The measured P40i adaptive level byte is a documented read-only value,
        // but an out-of-range level is unknown rather than a coerced default.
        let p40i_fields = A3955_SOUND_MODE_FIELDS.start;
        let unknown_adaptive = decode_body(
            ModelDriver::A3955,
            &patched(A3955_STATE, &[(p40i_fields + 1, 0x57)]),
        );
        assert_eq!(
            unknown_adaptive
                .extended_sound_modes
                .expect("extended fields")
                .adaptive_noise_canceling,
            None
        );
        assert_eq!(
            unknown_adaptive
                .extended_sound_modes
                .expect("extended fields")
                .manual_noise_canceling,
            Some(5)
        );
    }

    #[test]
    fn liberty_button_write_preserves_the_other_tws_half() {
        let state = liberty();
        let write = state
            .button_write(Button::LeftSinglePress, Some(1))
            .expect("button write");
        assert_eq!(write.body(), [0, 2, 0x61]);
        assert_eq!(write.enabled(), None);
        let read_back = decode_body(ModelDriver::A3947, &patched(A3947_STATE, &[(110, 0x61)]));
        assert!(read_back.button_write_matches(Button::LeftSinglePress, write.expected()));

        let disabled = state
            .button_write(Button::LeftSinglePress, None)
            .expect("disable write");
        assert_eq!(disabled.body(), [0, 2, 0x6f]);
        assert_eq!(disabled.enabled(), None);
        let read_back = decode_body(ModelDriver::A3947, &patched(A3947_STATE, &[(110, 0x6f)]));
        assert!(read_back.button_write_matches(Button::LeftSinglePress, disabled.expected()));

        // An enabled flag that differs from the enabled target needs the second
        // legacy frame; both frames are one operation.
        let enable = state
            .button_write(Button::LeftTriplePress, Some(0))
            .expect("enable write");
        assert_eq!(enable.body(), [0, 5, 0x20]);
        assert_eq!(enable.enabled(), Some([0, 5, 0x01]));
    }

    #[test]
    fn liberty_button_read_back_must_report_the_written_half() {
        let state = liberty();
        let expected = state
            .button_write(Button::LeftSinglePress, Some(1))
            .expect("button write")
            .expected();
        let read_back = decode_body(ModelDriver::A3947, &patched(A3947_STATE, &[(110, 0x61)]));
        assert!(read_back.button_write_matches(Button::LeftSinglePress, expected));
        // Only the written TWS half confirms: the preserved disconnected half may
        // change without breaking the confirmation.
        let other_half = decode_body(ModelDriver::A3947, &patched(A3947_STATE, &[(110, 0x71)]));
        assert!(other_half.button_write_matches(Button::LeftSinglePress, expected));
        // A different action in the written half does not confirm.
        let wrong = decode_body(ModelDriver::A3947, &patched(A3947_STATE, &[(110, 0x62)]));
        assert!(!wrong.button_write_matches(Button::LeftSinglePress, expected));
    }

    #[test]
    fn p40i_button_write_preserves_the_other_tws_half() {
        let state = p40i();
        let write = state
            .button_write(Button::LeftDoublePress, Some(6))
            .expect("button write");
        assert_eq!(write.body(), [0, 0, 0x66]);
        assert_eq!(write.enabled(), None);
        let read_back = decode_body(ModelDriver::A3955, &patched(A3955_STATE, &[(112, 0x66)]));
        assert!(read_back.button_write_matches(Button::LeftDoublePress, write.expected()));

        let disabled = state
            .button_write(Button::LeftDoublePress, None)
            .expect("disable write");
        assert_eq!(disabled.body(), [0, 0, 0x6f]);

        // With the earbuds disconnected the high nibble is the active half.
        let disconnected = decode_body(ModelDriver::A3955, &patched(A3955_STATE, &[(1, 0x00)]));
        let write = disconnected
            .button_write(Button::LeftDoublePress, Some(3))
            .expect("disconnected button write");
        assert_eq!(write.body(), [0, 0, 0x33]);
    }

    #[test]
    fn every_button_and_press_kind_has_a_measured_identity() {
        // Both drivers register eight buttons from four press kinds on two sides;
        // the per-button frames use the legacy side, press-kind id and order.
        let expected = [
            (Button::LeftSinglePress, 0, 2, "Left", "SinglePress"),
            (Button::RightSinglePress, 1, 2, "Right", "SinglePress"),
            (Button::LeftDoublePress, 0, 0, "Left", "DoublePress"),
            (Button::RightDoublePress, 1, 0, "Right", "DoublePress"),
            (Button::LeftTriplePress, 0, 5, "Left", "TriplePress"),
            (Button::RightTriplePress, 1, 5, "Right", "TriplePress"),
            (Button::LeftLongPress, 0, 1, "Left", "LongPress"),
            (Button::RightLongPress, 1, 1, "Right", "LongPress"),
        ];
        assert_eq!(expected.len(), Button::ALL.len());
        for model in [ModelDriver::A3947, ModelDriver::A3955] {
            for (button, side, button_id, side_name, press_name) in expected {
                assert!(Button::ALL.contains(&button));
                assert_eq!(model.button_side(button), side);
                assert_eq!(model.button_id(button), button_id);
                let code = button.code();
                assert!(code.starts_with(side_name));
                assert!(code.ends_with(press_name));
            }
        }
        let liberty = liberty();
        for button in Button::ALL {
            let write = liberty.button_write(button, Some(6)).expect("button write");
            assert_eq!(write.body()[0], ModelDriver::A3947.button_side(button));
            assert_eq!(write.body()[1], ModelDriver::A3947.button_id(button));
        }
        let p40i = p40i();
        for button in Button::ALL {
            let write = p40i.button_write(button, Some(6)).expect("button write");
            assert_eq!(write.body()[0], ModelDriver::A3955.button_side(button));
            assert_eq!(write.body()[1], ModelDriver::A3955.button_id(button));
        }
    }

    #[test]
    fn button_writes_reject_actions_outside_the_legacy_table() {
        for action in [7, 9, 0x0f] {
            assert_eq!(
                liberty().button_write(Button::LeftSinglePress, Some(action)),
                Err(ModelError::InvalidButtonWrite)
            );
            assert_eq!(
                p40i().button_write(Button::LeftDoublePress, Some(action)),
                Err(ModelError::InvalidButtonWrite)
            );
        }
    }

    #[test]
    fn p40i_ear_canal_anc_write_is_confirmed_from_the_state() {
        let state = p40i();
        assert_eq!(state.anc_personalized_to_ear_canal_write(false), Ok([0]));
        assert!(state.anc_personalized_to_ear_canal_matches(true));
        assert!(!state.anc_personalized_to_ear_canal_matches(false));
        let disabled = decode_body(
            ModelDriver::A3955,
            &patched(A3955_STATE, &[(A3955_ANC_PERSONALIZED_TO_EAR_CANAL, 0x00)]),
        );
        assert!(disabled.anc_personalized_to_ear_canal_matches(false));
        assert_eq!(
            liberty().anc_personalized_to_ear_canal_write(true),
            Err(ModelError::InvalidAncPersonalizedWrite)
        );
    }
}
