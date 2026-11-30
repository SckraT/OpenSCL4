//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3062;
mod a3949;
mod a3953;
mod a3957;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3062::{A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_SOUND_MODE_FIELDS};
pub use a3949::A3949_GAMING_MODE;
pub use a3953::{
    A3953_EQUALIZER_BANDS, A3953_EQUALIZER_PRESET, A3953_EQUALIZER_RIGHT_BANDS,
    A3953_PRESS_SENSITIVITY, A3953_SOUND_MODE_FIELDS, A3953_SPATIAL_AUDIO, SPATIAL_AUDIO_COMMAND,
};
pub use a3957::{
    A3957_EQUALIZER_BANDS, A3957_EQUALIZER_PRESET, A3957_EQUALIZER_RIGHT_BANDS, A3957_GAMING_MODE,
    A3957_SOUND_MODE_FIELDS,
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

/// Write the A3957 gaming-mode flag.
pub const A3957_GAMING_MODE_COMMAND: [u8; 2] = [0x10, 0x85];

/// Write the auto power off value of a model that reports its extra fields.
pub const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];

/// Write the A3953 press sensitivity value.
pub const PRESS_SENSITIVITY_COMMAND: [u8; 2] = [0x04, 0x85];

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
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty 4.
    A3953,
    /// Soundcore Liberty 5.
    A3957,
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
                Self::A3028 | Self::A3029 | Self::A3062 | Self::A3953 | Self::A3957
            ),
            equalizer_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3062 | Self::A3953 | Self::A3957
            ),
            gaming_mode_write: matches!(self, Self::A3949 | Self::A3957),
            auto_power_off_write: matches!(self, Self::A3028 | Self::A3029),
            spatial_audio_write: matches!(self, Self::A3953),
            spatial_audio_content_write: matches!(self, Self::A3953),
            press_sensitivity_write: matches!(self, Self::A3953),
        }
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3062 => "A3062",
            Self::A3949 => "A3949",
            Self::A3953 => "A3953",
            Self::A3957 => "A3957",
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
            Self::A3953 | Self::A3957 => a3953::VISIBLE_EQUALIZER_BANDS,
            Self::A3062 | Self::A3949 | Self::A3954 => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3062 | Self::A3949 | Self::A3953 | Self::A3957 | Self::A3954 => {
                EQUALIZER_COMMAND
            }
        }
    }

    /// The wire command for the model's gaming-mode write.
    pub const fn gaming_mode_command(self) -> [u8; 2] {
        match self {
            Self::A3957 => A3957_GAMING_MODE_COMMAND,
            _ => GAMING_MODE_COMMAND,
        }
    }

    /// Number of equalizer channels the model's write format carries.
    ///
    /// Every channel of a stereo format receives the requested curve, so a
    /// confirmation must compare them separately.
    pub const fn equalizer_write_channels(self) -> usize {
        match self {
            Self::A3953 | Self::A3957 => 2,
            Self::A3028 | Self::A3029 | Self::A3062 => 1,
            Self::A3949 | Self::A3954 => 0,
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
            Self::A3949 => a3949::decode_state(body),
            Self::A3953 => a3953::decode_state(body),
            Self::A3957 => a3957::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// the A3028 family needs the serial that selects its public code, and the
    /// Liberty states must carry their own model prefix.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        let layout_matches = match self {
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3953 => a3953::has_confirmed_layout(body),
            Self::A3957 => a3957::has_confirmed_layout(body),
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
        };
        let serial_matches = match self {
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3953 => a3953::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3957 => a3957::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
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
            spatial_audio: None,
            press_sensitivity: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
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
        match self {
            Self::A3028 | Self::A3029 => a3028::equalizer_write_body(setting, state),
            Self::A3062 => a3062::equalizer_write_body(setting, state),
            Self::A3953 => a3953::equalizer_write_body(setting, state),
            Self::A3957 => a3957::equalizer_write_body(setting, state),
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
    /// The session can confirm writes of the spatial-audio controls.
    pub spatial_audio_write: bool,
    /// The session can confirm writes of the spatial-audio content profile.
    pub spatial_audio_content_write: bool,
    /// The session can confirm writes of the earbud press sensitivity.
    pub press_sensitivity_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoundModeControls {
    A3028([u8; 3]),
    A3062([u8; 5]),
    A3953([u8; 6]),
    A3957([u8; 7]),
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
    /// The reported equalizer curve of the first channel, if the model's state
    /// response carries one. This stays the single public curve for clients.
    pub equalizer: Option<EqualizerSetting>,
    /// The reported curve of the first equalizer channel.
    ///
    /// A model with a stereo write format reports one curve per channel, and a
    /// write is confirmed only when every expected channel matches its field.
    pub equalizer_left: Option<EqualizerSetting>,
    /// The reported curve of the second equalizer channel, when the model has one.
    pub equalizer_right: Option<EqualizerSetting>,
    /// Whether both earbuds are paired, when the model reports its TWS status.
    pub tws_connected: Option<bool>,
    /// Whether gaming mode is on, when the device reports a recognized flag.
    pub gaming_mode: Option<bool>,
    /// The reported auto power off value, when the state carries extra fields.
    pub auto_power_off: Option<AutoPowerOff>,
    /// The reported spatial-audio controls, when the state carries them.
    pub spatial_audio: Option<SpatialAudioState>,
    /// The reported earbud press sensitivity, when the state carries a recognized value.
    pub press_sensitivity: Option<u8>,
    /// The firmware of a device with a single battery, if reported.
    pub firmware_device: Option<FirmwareVersion>,
    /// Left earbud firmware, if reported.
    pub firmware_left: Option<FirmwareVersion>,
    /// Right earbud firmware, if reported.
    pub firmware_right: Option<FirmwareVersion>,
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

    /// Builds an ambient-mode write from the latest measured controls.
    ///
    /// The A3957 sound-mode write is the legacy `06 81` step for an ambient
    /// transition: the acoustic controls are preserved from the confirmed state
    /// and only the ambient byte changes. The legacy migration planner treats an
    /// ambient change as a root transition, so a single step reaches the target
    /// (see `lib/src/devices/soundcore/common/modules/sound_modes_v2`).
    pub fn ambient_sound_mode_write(self, mode: SoundMode) -> Result<Vec<u8>, ModelError> {
        match self.sound_mode_controls {
            Some(SoundModeControls::A3028(controls)) => {
                Ok(a3028::sound_mode_write(mode, controls)?.to_vec())
            }
            Some(SoundModeControls::A3062(controls)) => {
                Ok(a3062::ambient_sound_mode_write(mode, controls)?.to_vec())
            }
            Some(SoundModeControls::A3953(controls)) => {
                Ok(a3953::ambient_sound_mode_write(mode, controls)?.to_vec())
            }
            Some(SoundModeControls::A3957(controls)) => {
                Ok(a3957::ambient_sound_mode_write(mode, controls)?.to_vec())
            }
            Some(SoundModeControls::A3954(_)) | None => Err(ModelError::InvalidSoundModeWrite),
        }
    }

    /// Builds a spatial-audio write, with the driver selecting the command and body.
    ///
    /// The shared request carries only the enabled flag and the mode; the driver
    /// preserves the model's content mode from the confirmed state.
    pub fn spatial_audio_write(
        self,
        write: SpatialAudioWrite,
    ) -> Result<SpatialAudioWriteBody, ModelError> {
        if !self.model.capabilities().spatial_audio_write {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        let current = self
            .spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioWrite)?;
        let body = match self.model {
            ModelDriver::A3953 => a3953::spatial_audio_write(write, current).to_vec(),
            _ => return Err(ModelError::InvalidSpatialAudioWrite),
        };
        Ok(SpatialAudioWriteBody {
            command: a3953::SPATIAL_AUDIO_COMMAND,
            body,
        })
    }

    /// Builds a content-profile write for a device that reports a writable profile.
    ///
    /// The content profile is a separate model setting from the enabled flag and
    /// the stage mode, so this write keeps the other two controls from the fresh
    /// state exactly as the legacy setting handler does before its state
    /// modifier serializes the whole three-byte block.
    pub fn spatial_audio_content_write(
        self,
        content: SpatialAudioContentMode,
    ) -> Result<SpatialAudioContentWrite, ModelError> {
        if !self.model.capabilities().spatial_audio_content_write {
            return Err(ModelError::InvalidSpatialAudioContentWrite);
        }
        let current = self
            .spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioContentWrite)?;
        let body = match self.model {
            ModelDriver::A3953 => a3953::spatial_audio_content_write(content, current),
            _ => return Err(ModelError::InvalidSpatialAudioContentWrite),
        };
        Ok(SpatialAudioContentWrite {
            body,
            expected: SpatialAudioState { content, ..current },
        })
    }

    /// Whether a confirmed equalizer write is available in this state.
    ///
    /// The legacy `*_tws` equalizer registration makes the setting unavailable
    /// while the earbuds are not paired with each other.
    pub fn equalizer_write_available(self) -> bool {
        self.model.capabilities().equalizer_write && self.tws_connected != Some(false)
    }

    /// Builds an equalizer write and the curve each channel must confirm.
    ///
    /// The write format of a stereo model repeats the requested curve for both
    /// channels, so both of them are expected in the read-back.
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<EqualizerWriteBody, ModelError> {
        if !self.equalizer_write_available() {
            return Err(ModelError::EqualizerUnavailable);
        }
        let body = self.model.equalizer_write_body(setting, state)?;
        let expected = if self.model.equalizer_write_channels() > 1 {
            EqualizerChannels {
                left: Some(setting),
                right: Some(setting),
            }
        } else {
            EqualizerChannels {
                left: Some(setting),
                right: None,
            }
        };
        Ok(EqualizerWriteBody { body, expected })
    }

    /// Builds a press-sensitivity write for a device that reports the value.
    pub fn press_sensitivity_write(self, value: u8) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().press_sensitivity_write || self.press_sensitivity.is_none() {
            return Err(ModelError::InvalidPressSensitivityWrite);
        }
        a3953::press_sensitivity_write(value)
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

/// Spatial-audio mode reported by an A3953.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialAudioMode {
    /// The stage stays fixed to the head.
    Fixed,
    /// The stage follows head movement.
    HeadTracking,
}

impl SpatialAudioMode {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::HeadTracking => "HeadTracking",
        }
    }

    const fn wire(self) -> u8 {
        match self {
            Self::Fixed => 1,
            Self::HeadTracking => 2,
        }
    }

    const fn decode(byte: u8) -> Result<Self, ModelError> {
        match byte {
            1 => Ok(Self::Fixed),
            2 => Ok(Self::HeadTracking),
            _ => Err(ModelError::InvalidSpatialAudioWrite),
        }
    }
}

/// Content type the spatial-audio stage is tuned for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialAudioContentMode {
    /// Music.
    Music,
    /// Movie.
    Movie,
}

impl SpatialAudioContentMode {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Movie => "Movie",
        }
    }

    const fn wire(self) -> u8 {
        match self {
            Self::Music => 0,
            Self::Movie => 1,
        }
    }

    const fn decode(byte: u8) -> Result<Self, ModelError> {
        match byte {
            0 => Ok(Self::Music),
            1 => Ok(Self::Movie),
            _ => Err(ModelError::InvalidSpatialAudioWrite),
        }
    }
}

/// Three spatial-audio controls carried by the A3953 state and write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioState {
    /// Whether spatial audio is enabled.
    pub enabled: bool,
    /// The stage mode.
    pub mode: SpatialAudioMode,
    /// The content type the stage is tuned for.
    pub content: SpatialAudioContentMode,
}

impl SpatialAudioState {
    fn decode(bytes: [u8; 3]) -> Result<Self, ModelError> {
        let enabled = match bytes[0] {
            0 => false,
            1 => true,
            _ => return Err(ModelError::InvalidSpatialAudioWrite),
        };
        Ok(Self {
            enabled,
            mode: SpatialAudioMode::decode(bytes[1])?,
            content: SpatialAudioContentMode::decode(bytes[2])?,
        })
    }

    /// Encodes the three controls accepted by the device.
    pub const fn bytes(self) -> [u8; 3] {
        [self.enabled as u8, self.mode.wire(), self.content.wire()]
    }
}

/// Shared spatial-audio request accepted by the session for every model.
///
/// The driver keeps the model's own mode values and its content mode: it
/// preserves the confirmed content mode and encodes the command body itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioWrite {
    /// Whether spatial audio is enabled.
    pub enabled: bool,
    /// The requested spatial-audio mode of the model.
    pub mode: SpatialAudioMode,
}

/// A resolved spatial-audio write: the command and body chosen by the driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpatialAudioWriteBody {
    command: [u8; 2],
    body: Vec<u8>,
}

impl SpatialAudioWriteBody {
    /// The wire command the driver selected for this write.
    pub const fn command(&self) -> [u8; 2] {
        self.command
    }

    /// The command body the driver encoded.
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

/// A resolved spatial-audio content-profile write and the controls its read-back
/// must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioContentWrite {
    body: [u8; 3],
    expected: SpatialAudioState,
}

impl SpatialAudioContentWrite {
    /// The documented `10 81` body.
    pub const fn body(self) -> [u8; 3] {
        self.body
    }

    /// The three controls a fresh state response must report after the write.
    pub const fn expected(self) -> SpatialAudioState {
        self.expected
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

/// The curve each equalizer channel must report after a confirmed write.
///
/// A `None` entry means the model's write format does not carry that channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EqualizerChannels {
    /// Expected curve of the first channel.
    pub left: Option<EqualizerSetting>,
    /// Expected curve of the second channel, when the format carries one.
    pub right: Option<EqualizerSetting>,
}

impl EqualizerChannels {
    /// Whether the first channel reported its expected curve.
    pub fn left_matches(self, state: DeviceState) -> bool {
        self.left
            .is_none_or(|curve| state.equalizer_left == Some(curve))
    }

    /// Whether the second channel reported its expected curve.
    pub fn right_matches(self, state: DeviceState) -> bool {
        self.right
            .is_none_or(|curve| state.equalizer_right == Some(curve))
    }

    /// Whether the confirmed state reports every expected channel curve.
    pub fn matches(self, state: DeviceState) -> bool {
        self.left_matches(state) && self.right_matches(state)
    }
}

/// A resolved equalizer write and the curves its read-back must report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EqualizerWriteBody {
    body: Vec<u8>,
    expected: EqualizerChannels,
}

impl EqualizerWriteBody {
    /// The command body the driver encoded.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The curves the read-back must report.
    pub const fn expected(&self) -> EqualizerChannels {
        self.expected
    }
}

/// Re-encodes raw band bytes through the measured gain scale.
///
/// The legacy structures clamp out-of-range raw values when they parse a curve,
/// so echoing a state must echo the clamped value.
pub(crate) fn canonical_band_bytes(bytes: &[u8]) -> [u8; EQUALIZER_BANDS] {
    let mut canonical = [0; EQUALIZER_BANDS];
    for (byte, raw) in canonical.iter_mut().zip(bytes) {
        let gain = EqualizerSetting::band_gain(*raw).clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN);
        *byte = EqualizerSetting::band_byte(gain);
    }
    canonical
}

/// Encodes the driver-compensated curve carried by a Liberty equalizer write.
///
/// The transform is a transcription of the legacy `VolumeAdjustments::apply_drc`
/// for the ten-tenths scale (the decompiled application's `HearId2Utils.b`).
/// The two invisible bands take that function's own defaults, not the requested
/// curve, matching the driver byte for byte.
pub(crate) fn drc_band_bytes(volume_adjustments: [i16; EQUALIZER_BANDS]) -> [u8; EQUALIZER_BANDS] {
    const SMALLER_COEFFICIENT: f64 = 0.85;
    const LARGER_COEFFICIENT: f64 = 0.95;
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
    let adjustments = volume_adjustments.map(|gain| f64::from(gain) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;
    let compensated: [f64; 8] = std::array::from_fn(|band| {
        BAND_COEFFICIENTS[band]
            .iter()
            .take(8)
            .enumerate()
            .fold(0.0, |acc, (index, coefficient)| {
                if (band == 1 || band == 3) && index == 2 {
                    acc - lows_subtraction
                } else if (band == 4 || band == 6) && index == 5 {
                    acc - highs_subtraction
                } else {
                    acc + adjustments[index] * coefficient
                }
            })
    });
    // The transform itself is a ten-band curve with the invisible bands at its
    // own defaults, so they are written as 0 dB and the minimum gain.
    const BAND_DEFAULTS: [i16; EQUALIZER_BANDS] = [0, 0, 0, 0, 0, 0, 0, 0, 0, EQUALIZER_MIN_GAIN];
    let gains: [i16; EQUALIZER_BANDS] = std::array::from_fn(|band| {
        compensated
            .get(band)
            .map_or(BAND_DEFAULTS[band], |adjustment| {
                (adjustment / 10.0 * 10.0).round() as i16
            })
    });
    gains
        .map(|gain| EqualizerSetting::band_byte(gain.clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN)))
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
    /// The confirmed state makes the equalizer write unavailable.
    #[error("device equalizer is unavailable in the reported connection state")]
    EqualizerUnavailable,
    /// The device does not report a writable gaming-mode flag.
    #[error("unsupported device gaming mode write")]
    InvalidGamingModeWrite,
    /// The device does not report a writable auto power off value.
    #[error("unsupported device auto power off write")]
    InvalidAutoPowerOffWrite,
    /// The device does not report writable spatial-audio controls.
    #[error("unsupported device spatial audio write")]
    InvalidSpatialAudioWrite,
    /// The device does not report a writable spatial-audio content profile.
    #[error("unsupported device spatial audio content write")]
    InvalidSpatialAudioContentWrite,
    /// The requested press sensitivity is outside the documented scale.
    #[error("unsupported device press sensitivity write")]
    InvalidPressSensitivityWrite,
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
    fn registry_selects_the_liberty_drivers_from_their_states() {
        for (driver, fixture) in [
            (
                ModelDriver::A3953,
                include_bytes!("../../../data/a3953-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3957,
                include_bytes!("../../../data/a3957-pilot-state.bin").as_slice(),
            ),
        ] {
            let body = &fixture[9..fixture.len() - 1];
            assert_eq!(registry::identify_state(body), Ok(driver));
            assert_eq!(registry::by_code(driver.code()), Some(driver));
            assert!(!driver.capabilities().positioned_sound_mode_write);
        }
        assert!(ModelDriver::A3953.capabilities().spatial_audio_write);
        assert!(
            ModelDriver::A3953
                .capabilities()
                .spatial_audio_content_write
        );
        assert!(ModelDriver::A3953.capabilities().press_sensitivity_write);
        assert!(ModelDriver::A3957.capabilities().gaming_mode_write);
        assert!(!ModelDriver::A3957.capabilities().spatial_audio_write);
        assert!(
            !ModelDriver::A3957
                .capabilities()
                .spatial_audio_content_write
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
                ModelDriver::A3953,
                include_bytes!("../../../data/a3953-pilot-state.bin").as_slice(),
            ),
            (
                ModelDriver::A3957,
                include_bytes!("../../../data/a3957-pilot-state.bin").as_slice(),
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
    fn liberty_confirmation_requires_the_model_serial() {
        for (driver, fixture, other) in [
            (
                ModelDriver::A3953,
                include_bytes!("../../../data/a3953-pilot-state.bin").as_slice(),
                b"3957TEST00000000".as_slice(),
            ),
            (
                ModelDriver::A3957,
                include_bytes!("../../../data/a3957-pilot-state.bin").as_slice(),
                b"3953TEST00000000".as_slice(),
            ),
        ] {
            let body = &fixture[9..fixture.len() - 1];
            assert!(driver.decode_confirmed_state(body).is_some());
            let mut contradictory = body.to_vec();
            contradictory[16..32].copy_from_slice(other);
            assert!(
                driver.decode_confirmed_state(&contradictory).is_none(),
                "a contradictory serial must not admit writes for {}",
                driver.code()
            );
            assert!(
                driver.decode_state(&contradictory).is_err(),
                "the model decoder rejects another model's serial"
            );
        }
    }

    #[test]
    fn drc_compensation_matches_the_legacy_measurements() {
        // Explicit results from the legacy `VolumeAdjustments::apply_drc` tests.
        for (gains, expected) in [
            (
                [-60, 60, 23, 120, 22, -120, -4, 16, 0, 0],
                [-11, 14, -8, 16, 3, -18, 6, 1, 0, -120],
            ),
            (
                [120, 120, 120, 120, 120, 120, 120, 120, 0, 0],
                [10, 6, 7, 7, 7, 7, 7, 13, 0, -120],
            ),
            (
                [-120, -120, -120, -120, -120, -120, -120, -120, 0, 0],
                [-10, -6, -7, -7, -7, -7, -7, -13, 0, -120],
            ),
        ] {
            let bytes = drc_band_bytes(gains);
            let decoded: [i16; EQUALIZER_BANDS] = bytes.map(EqualizerSetting::band_gain);
            assert_eq!(decoded, expected);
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
