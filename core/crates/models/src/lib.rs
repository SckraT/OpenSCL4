//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3035;
mod a3040;
mod a3062;
mod a3949;
mod dual_connections;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3035::{
    A3035_AUTO_PLAY_PAUSE, A3035_AUTO_POWER_OFF, A3035_BATTERY_ALERT, A3035_BUTTON_CONFIGURATION,
    A3035_DUAL_CONNECTIONS, A3035_EQUALIZER_BANDS, A3035_EQUALIZER_PRESET, A3035_LDAC,
    A3035_LIMIT_HIGH_VOLUME, A3035_SOUND_MODE_CYCLE, A3035_SOUND_MODE_FIELDS, A3035_VOICE_PROMPT,
};
pub use a3040::{
    A3040_AUTO_POWER_OFF, A3040_BUTTON_CONFIGURATION, A3040_DUAL_CONNECTIONS,
    A3040_EQUALIZER_BANDS, A3040_EQUALIZER_PRESET, A3040_LDAC, A3040_LIMIT_HIGH_VOLUME,
    A3040_LOW_BATTERY_PROMPT, A3040_SOUND_MODE_CYCLE, A3040_SOUND_MODE_FIELDS, A3040_VOICE_PROMPT,
};
pub use a3062::{A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_SOUND_MODE_FIELDS};
pub use a3949::A3949_GAMING_MODE;
pub use dual_connections::{
    DualConnectionsPage, DualConnectionsPeer, DualConnectionsPeers, decode_dual_connections_page,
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

/// Write the double-press button action.
pub const BUTTON_CONFIGURATION_COMMAND: [u8; 2] = [0x04, 0x81];

/// Write the ambient sound mode cycle flags.
pub const SOUND_MODE_CYCLE_COMMAND: [u8; 2] = [0x06, 0x82];

/// Write the high-volume limiter enable flag and limit.
pub const LIMIT_HIGH_VOLUME_COMMAND: [u8; 2] = [0x20, 0x82];

/// Write the high-volume limiter's level reading refresh rate.
pub const LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND: [u8; 2] = [0x20, 0x81];

/// Write the dual-connections enabled flag.
pub const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];

/// Read the remembered dual-connections peers, one page per response.
pub const DUAL_CONNECTIONS_PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];

/// Disconnect the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_DISCONNECT_COMMAND: [u8; 2] = [0x0b, 0x81];

/// Connect the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_CONNECT_COMMAND: [u8; 2] = [0x0b, 0x82];

/// Forget the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];

/// Write the LDAC flag.
pub const LDAC_COMMAND: [u8; 2] = [0x01, 0xff];

/// Read the LDAC flag back with a dedicated request.
pub const LDAC_STATE_COMMAND: [u8; 2] = [0x01, 0x7f];

/// Write the auto play/pause flag.
pub const AUTO_PLAY_PAUSE_COMMAND: [u8; 2] = [0x01, 0x81];

/// Write the voice prompt flag.
pub const VOICE_PROMPT_COMMAND: [u8; 2] = [0x01, 0xae];

/// Write the battery notice flag (A3035 power-on notice, A3040 low battery).
pub const BATTERY_PROMPT_COMMAND: [u8; 2] = [0x01, 0xaf];

/// Write the low battery prompt flag.
pub const LOW_BATTERY_PROMPT_COMMAND: [u8; 2] = [0x01, 0xaf];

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
    /// Soundcore Space One (A3035).
    A3035,
    /// Soundcore Space Q45 (A3040).
    A3040,
    /// Soundcore Space One Pro.
    A3062,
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
                Self::A3028 | Self::A3029 | Self::A3035 | Self::A3040 | Self::A3062
            ),
            equalizer_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3035 | Self::A3040 | Self::A3062
            ),
            gaming_mode_write: matches!(self, Self::A3949),
            auto_power_off_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3035 | Self::A3040
            ),
            button_configuration_write: matches!(self, Self::A3035 | Self::A3040),
            ambient_sound_mode_cycle_write: matches!(self, Self::A3035 | Self::A3040),
            limit_high_volume_write: matches!(self, Self::A3035 | Self::A3040),
            dual_connections_write: matches!(self, Self::A3035 | Self::A3040),
            dual_connections_peer_read: matches!(self, Self::A3035 | Self::A3040),
            dual_connections_peer_forget: matches!(self, Self::A3035 | Self::A3040),
            ldac_write: matches!(self, Self::A3035 | Self::A3040),
            auto_play_pause_write: matches!(self, Self::A3035),
            battery_alert_write: matches!(self, Self::A3035),
            voice_prompt_write: matches!(self, Self::A3035 | Self::A3040),
            low_battery_prompt_write: matches!(self, Self::A3040),
        }
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3035 => "A3035",
            Self::A3040 => "A3040",
            Self::A3062 => "A3062",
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
            Self::A3035 => a3035::EQUALIZER_BAND_COUNT,
            Self::A3040 => a3040::EQUALIZER_BAND_COUNT,
            Self::A3062 | Self::A3949 | Self::A3954 => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3035 | Self::A3040 | Self::A3062 | Self::A3949 | Self::A3954 => {
                EQUALIZER_COMMAND
            }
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
            Self::A3035 => a3035::decode_state(body),
            Self::A3040 => a3040::decode_state(body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
        }
    }

    /// Decodes one `0B 01` peer-list page for a model that reports the list.
    ///
    /// The page container is shared by the models that register the legacy
    /// dual-connections module; a model without that module rejects the body.
    pub fn decode_dual_connections_page(
        self,
        body: &[u8],
    ) -> Result<DualConnectionsPage, ModelError> {
        if self.capabilities().dual_connections_peer_read {
            decode_dual_connections_page(body)
        } else {
            Err(ModelError::InvalidDualConnectionsPage)
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3028 family and A3035/A3040 need the serial that selects their
    /// public code.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        let layout_matches = match self {
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3035 => a3035::has_confirmed_layout(body),
            Self::A3040 => a3040::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
        };
        let serial_matches = match self {
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3035 => a3035::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3040 => a3040::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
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
            gaming_mode: None,
            auto_power_off: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
            settings: SettingsSnapshot::default(),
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
            Self::A3035 => a3035::equalizer_write_body(setting, state),
            Self::A3040 => a3040::equalizer_write_body(setting, state),
            Self::A3062 => a3062::equalizer_write_body(setting, state),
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
    /// The session can confirm writes of the double-press button action.
    pub button_configuration_write: bool,
    /// The session can confirm writes of the ambient sound mode cycle flags.
    pub ambient_sound_mode_cycle_write: bool,
    /// The session can confirm writes of the high-volume limiter.
    pub limit_high_volume_write: bool,
    /// The session can confirm writes of the dual-connections flag.
    pub dual_connections_write: bool,
    /// The session can read the masked dual-connections peer list.
    pub dual_connections_peer_read: bool,
    /// The session can forget a peer and confirm it from a fresh list read.
    pub dual_connections_peer_forget: bool,
    /// The session can confirm writes of the LDAC flag.
    pub ldac_write: bool,
    /// The session can confirm writes of the auto play/pause flag.
    pub auto_play_pause_write: bool,
    /// The session can confirm writes of the battery notice flag.
    pub battery_alert_write: bool,
    /// The session can confirm writes of the voice prompt flag.
    pub voice_prompt_write: bool,
    /// The session can confirm writes of the low battery prompt flag.
    pub low_battery_prompt_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoundModeControls {
    A3028([u8; 3]),
    A3035([u8; 4]),
    A3040([u8; 5]),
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
    pub equalizer: Option<EqualizerSetting>,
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
    /// Additional settings the model's state reports.
    pub settings: SettingsSnapshot,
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
        match self.sound_mode_controls {
            Some(SoundModeControls::A3035(controls)) => a3035::sound_mode_write(mode, controls),
            Some(SoundModeControls::A3040(controls)) => a3040::sound_mode_write(mode, controls),
            Some(SoundModeControls::A3062(controls)) => {
                a3062::ambient_sound_mode_write(mode, controls)
            }
            _ => Err(ModelError::InvalidSoundModeWrite),
        }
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
        band_byte(gain)
    }

    /// Decodes one band gain from the measured wire scale.
    pub(crate) fn band_gain(byte: u8) -> i16 {
        band_gain(byte)
    }
}

/// Encodes one band gain in the measured wire scale.
pub(crate) fn band_byte(gain: i16) -> u8 {
    (gain - EQUALIZER_MIN_GAIN) as u8
}

/// Decodes one band gain from the measured wire scale.
pub(crate) fn band_gain(byte: u8) -> i16 {
    i16::from(byte) + EQUALIZER_MIN_GAIN
}

/// Applies the A3035/A3040 dynamic range compression to a requested curve.
///
/// The legacy write sends the same curve through the compression before the
/// device applies it; the last two hidden bands keep the family defaults.
pub(crate) fn apply_drc(gains: [i16; EQUALIZER_BANDS]) -> [i16; EQUALIZER_BANDS] {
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

    // The legacy curve keeps one fractional digit, so its integers are tenths
    // of a decibel and the matrix expects decibels.
    let adjustments = gains.map(|gain| f64::from(gain) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;
    let compressed: [f64; 8] = std::array::from_fn(|coefficient_index| {
        let coefficients = BAND_COEFFICIENTS[coefficient_index];
        let value = adjustments
            .iter()
            .take(8)
            .enumerate()
            .fold(0.0, |sum, (index, adjustment)| {
                if (coefficient_index == 1 || coefficient_index == 3) && index == 2 {
                    sum - lows_subtraction
                } else if (coefficient_index == 4 || coefficient_index == 6) && index == 5 {
                    sum - highs_subtraction
                } else {
                    sum + adjustment * coefficients[index]
                }
            });
        value / 10.0
    });
    let mut result = [0_i16; EQUALIZER_BANDS];
    for (index, band) in compressed.iter().enumerate() {
        let tenths = (band * 10.0).round() as i16;
        result[index] = tenths.clamp(EQUALIZER_MIN_GAIN, EQUALIZER_MAX_GAIN);
    }
    // The compression only affects the first eight bands; the two hidden bands
    // keep their family defaults.
    result[EQUALIZER_BANDS - 2] = 0;
    result[EQUALIZER_BANDS - 1] = -120;
    result
}

/// The double-press action a model exposes in its button configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonAction {
    /// BassUp, the only action the family's state parser recognizes.
    BassUp,
}

impl ButtonAction {
    /// The wire value of an explicitly disabled action.
    pub const DISABLED: u8 = 0x0f;

    /// The action's wire value.
    pub const fn wire(self) -> u8 {
        match self {
            Self::BassUp => 7,
        }
    }

    /// Reads a known action from its wire value; the disabled marker is not an
    /// action, and an unrecognized byte is not reported as a confirmed value.
    pub fn decode(byte: u8) -> Option<Self> {
        match byte {
            7 => Some(Self::BassUp),
            _ => None,
        }
    }
}

/// The double-press button configuration reported by a model's measured state.
///
/// The explicit disabled marker and a recognized action are distinct values, so
/// only the marker confirms a disable request. An unknown byte is reported as
/// `None`, like a model that does not report the field at all; a write is
/// admitted only from a recognized configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonConfiguration {
    /// The action is explicitly disabled with the model's absent marker.
    Disabled,
    /// A recognized press action.
    Action(ButtonAction),
}

impl ButtonConfiguration {
    /// Reads a configuration from the model's single configuration byte.
    pub fn decode(byte: u8) -> Option<Self> {
        if byte == ButtonAction::DISABLED {
            Some(Self::Disabled)
        } else {
            ButtonAction::decode(byte).map(Self::Action)
        }
    }
}

/// Which modes the device's ambient-mode cycle includes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientSoundModeCycle {
    /// Whether the cycle includes noise canceling.
    pub noise_canceling: bool,
    /// Whether the cycle includes transparency.
    pub transparency: bool,
    /// Whether the cycle includes normal sound.
    pub normal: bool,
}

impl AmbientSoundModeCycle {
    /// Reads the model's flag byte.
    pub const fn decode(byte: u8) -> Self {
        Self {
            noise_canceling: byte & 1 != 0,
            transparency: byte & 2 != 0,
            normal: byte & 4 != 0,
        }
    }

    /// Encodes the model's flag byte.
    pub const fn encode(self) -> u8 {
        (self.noise_canceling as u8) | ((self.transparency as u8) << 1) | ((self.normal as u8) << 2)
    }
}

/// How often the high-volume limiter refreshes its level reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VolumeLimitRefreshRate {
    /// Every reading.
    RealTime,
    /// Every ten seconds.
    TenSeconds,
    /// Every minute.
    OneMinute,
}

impl VolumeLimitRefreshRate {
    /// Reads the model's wire value.
    ///
    /// Only the documented `0`, `1` and `2` values decode. Any other byte is
    /// not a rate, so it reports no confirmed value instead of falling back to
    /// `RealTime`: such a byte can neither prove a write nor admit one.
    pub const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::RealTime),
            1 => Some(Self::TenSeconds),
            2 => Some(Self::OneMinute),
            _ => None,
        }
    }

    /// Encodes the model's wire value.
    pub const fn encode(self) -> u8 {
        match self {
            Self::RealTime => 0,
            Self::TenSeconds => 1,
            Self::OneMinute => 2,
        }
    }
}

/// The high-volume limiter setting reported by the state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitHighVolume {
    /// Whether the limiter is enabled.
    pub enabled: bool,
    /// The limit in decibels, on the model's five-decibel grid.
    pub db_limit: u8,
    /// How often the level reading refreshes.
    pub refresh_rate: VolumeLimitRefreshRate,
}

/// Additional settings decoded from a model's measured state.
///
/// A field is `None` when the model's state does not report that setting or
/// reports a value outside the documented set, so a write is admitted only for
/// values the device can confirm. A boolean flag therefore never decodes an
/// unknown byte as a disable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SettingsSnapshot {
    /// The double-press button configuration, when the state reports a recognized value.
    pub button_double_press: Option<ButtonConfiguration>,
    /// The ambient sound mode cycle flags, when the state reports them.
    pub ambient_sound_mode_cycle: Option<AmbientSoundModeCycle>,
    /// The high-volume limiter, when the state reports it.
    pub limit_high_volume: Option<LimitHighVolume>,
    /// Whether two simultaneous connections are enabled.
    pub dual_connections: Option<bool>,
    /// Whether LDAC is enabled.
    pub ldac: Option<bool>,
    /// Whether auto play/pause is enabled.
    pub auto_play_pause: Option<bool>,
    /// Whether the battery notice prompt is enabled.
    pub battery_alert: Option<bool>,
    /// Whether the voice prompt is enabled.
    pub voice_prompt: Option<bool>,
    /// Whether the low battery prompt is enabled.
    pub low_battery_prompt: Option<bool>,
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

/// Reads a documented on/off flag byte.
///
/// Only `0` and `1` are known values. Any other byte reports no confirmed flag,
/// so it can neither confirm an enable nor a disable.
pub(crate) fn decode_flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the two-byte auto power off fields shared by the supporting models.
///
/// The legacy registrations of the A3028 family and of the A3035/A3040 use the
/// same half-hour duration table with [`AUTO_POWER_OFF_DURATION_COUNT`] entries.
/// Only a recognized enabled flag and an index inside that table produce a
/// confirmed value, so a disable never repeats an unchecked index.
pub(crate) fn auto_power_off_fields(fields: &[u8]) -> Option<AutoPowerOff> {
    let [enabled, duration]: [u8; 2] = fields.try_into().ok()?;
    let enabled = decode_flag(enabled)?;
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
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
    #[error("unsupported device button configuration write")]
    InvalidButtonConfigurationWrite,
    /// The device does not report a writable ambient sound mode cycle.
    #[error("unsupported device ambient sound mode cycle write")]
    InvalidAmbientSoundModeCycleWrite,
    /// The device does not report a writable high-volume limiter.
    #[error("unsupported device high-volume limiter write")]
    InvalidLimitHighVolumeWrite,
    /// The device does not report a writable dual-connections flag.
    #[error("unsupported device dual connections write")]
    InvalidDualConnectionsWrite,
    /// A peer-list page does not follow the measured container layout.
    #[error("invalid device dual connections peer page")]
    InvalidDualConnectionsPage,
    /// The device cannot address the requested peer position.
    #[error("invalid device dual connections peer")]
    InvalidDualConnectionsPeer,
    /// The operation has no measured acknowledgement or list read-back.
    #[error("unconfirmed device dual connections peer action")]
    UnconfirmedDualConnectionsPeer,
    /// The device does not report a writable LDAC flag.
    #[error("unsupported device LDAC write")]
    InvalidLdacWrite,
    /// The device does not report a writable auto play/pause flag.
    #[error("unsupported device auto play/pause write")]
    InvalidAutoPlayPauseWrite,
    /// The device does not report a writable battery notice flag.
    #[error("unsupported device battery notice write")]
    InvalidBatteryAlertWrite,
    /// The device does not report a writable voice prompt flag.
    #[error("unsupported device voice prompt write")]
    InvalidVoicePromptWrite,
    /// The device does not report a writable low battery prompt flag.
    #[error("unsupported device low battery prompt write")]
    InvalidLowBatteryPromptWrite,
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
