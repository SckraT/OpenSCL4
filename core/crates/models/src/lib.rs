//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3062;
mod a3949;
mod d1202;
mod dual_connections;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
};
pub use a3062::{A3062_EQUALIZER_BANDS, A3062_EQUALIZER_PRESET, A3062_SOUND_MODE_FIELDS};
pub use a3949::A3949_GAMING_MODE;
pub use d1202::{
    AUTO_POWER_OFF as D1202_AUTO_POWER_OFF, D1202_SERVICE_ID, D1202C_SERVICE_ID,
    DUAL_CONNECTIONS as D1202_DUAL_CONNECTIONS, EQUALIZER_BANDS as D1202_EQUALIZER_BANDS,
    EQUALIZER_COMMAND as D1202_EQUALIZER_COMMAND, EQUALIZER_PRESET as D1202_EQUALIZER_PRESET,
    EQUALIZER_RIGHT_BANDS as D1202_EQUALIZER_RIGHT_BANDS, LDAC as D1202_LDAC,
    LIMIT_HIGH_VOLUME as D1202_LIMIT_HIGH_VOLUME, LOW_BATTERY_PROMPT as D1202_LOW_BATTERY_PROMPT,
    SOUND_MODE as D1202_SOUND_MODE, SOUND_MODE_FIELDS as D1202_SOUND_MODE_FIELDS,
    SPATIAL_AUDIO as D1202_SPATIAL_AUDIO, SPATIAL_AUDIO_COMMAND, TOUCH_TONE as D1202_TOUCH_TONE,
};
pub use dual_connections::{PeerDevice, PeersList, PeersPage, decode_peers_page};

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

/// Write the multipoint (dual connections) enabled flag of a supporting model.
pub const DUAL_CONNECTIONS_WRITE_COMMAND: [u8; 2] = [0x0b, 0x84];

/// Read the remembered dual-connections peers, one page per response.
pub const PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];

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

/// Write the touch-tone flag.
pub const TOUCH_TONE_COMMAND: [u8; 2] = [0x01, 0x83];

/// Write the low battery prompt flag.
pub const LOW_BATTERY_PROMPT_COMMAND: [u8; 2] = [0x10, 0x82];

/// Write the high-volume limiter enable flag and decibel limit.
pub const LIMIT_HIGH_VOLUME_COMMAND: [u8; 2] = [0x20, 0x82];

/// Write the high-volume limiter's level reading refresh rate.
pub const LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND: [u8; 2] = [0x20, 0x81];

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
    /// Soundcore Liberty 4 Pro.
    A3954,
    /// Soundcore P31i.
    D1202,
    /// Soundcore R60i NC.
    D1202C,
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
                Self::A3028 | Self::A3029 | Self::A3062 | Self::D1202 | Self::D1202C
            ),
            equalizer_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::A3062 | Self::D1202 | Self::D1202C
            ),
            gaming_mode_write: matches!(self, Self::A3949),
            auto_power_off_write: matches!(
                self,
                Self::A3028 | Self::A3029 | Self::D1202 | Self::D1202C
            ),
            spatial_audio_write: matches!(self, Self::D1202 | Self::D1202C),
            dual_connections_write: matches!(self, Self::D1202 | Self::D1202C),
            dual_connections_peer_read: matches!(self, Self::D1202 | Self::D1202C),
            dual_connections_peer_forget: matches!(self, Self::D1202 | Self::D1202C),
            ldac_write: matches!(self, Self::D1202 | Self::D1202C),
            touch_tone_write: matches!(self, Self::D1202 | Self::D1202C),
            low_battery_prompt_write: matches!(self, Self::D1202 | Self::D1202C),
            limit_high_volume_write: matches!(self, Self::D1202 | Self::D1202C),
        }
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3062 => "A3062",
            Self::A3949 => "A3949",
            Self::A3954 => "A3954",
            Self::D1202 => "D1202",
            Self::D1202C => "D1202C",
        }
    }

    /// Returns the recorded connection metadata that selects this public code.
    ///
    /// Only the D1202 family needs it: both codes report the same state serial,
    /// so the recorded Soundcore RFCOMM service UUID is the discriminator.
    pub fn service_id(self) -> Option<[u8; 16]> {
        d1202::service_id(self)
    }

    /// Returns the request and reply command for the initial state.
    pub const fn state_command(self) -> [u8; 2] {
        STATE_COMMAND
    }

    /// Number of equalizer bands carried in the model's curve.
    pub const fn equalizer_bands(self) -> usize {
        match self {
            Self::A3028 | Self::A3029 => a3028::EQUALIZER_BAND_COUNT,
            Self::A3062 | Self::A3949 | Self::A3954 | Self::D1202 | Self::D1202C => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 => a3028::A3028_EQUALIZER_COMMAND,
            Self::D1202 | Self::D1202C => d1202::EQUALIZER_COMMAND,
            Self::A3062 | Self::A3949 | Self::A3954 => EQUALIZER_COMMAND,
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

    /// Whether the model's state response reports whether the earbuds are
    /// connected to each other.
    ///
    /// Only a model that reports the status can gate an operation on it: a
    /// model without the status field cannot distinguish a confirmed
    /// connection from a missing one.
    pub const fn reports_tws_status(self) -> bool {
        matches!(self, Self::D1202 | Self::D1202C)
    }

    /// The equalizer channels a fresh read-back must report after writing `setting`.
    ///
    /// The D1202 family writes the requested curve into both channel blocks of
    /// its equalizer command, so a confirmation needs both channels. Every other
    /// pilot compares the single curve its state response decodes.
    pub const fn equalizer_expected_state(self, setting: EqualizerSetting) -> StereoEqualizer {
        match self {
            Self::D1202 | Self::D1202C => StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            },
            Self::A3028 | Self::A3029 | Self::A3062 | Self::A3949 | Self::A3954 => {
                StereoEqualizer {
                    left: Some(setting),
                    right: None,
                }
            }
        }
    }

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
            Self::D1202 | Self::D1202C => d1202::decode_state(self, body),
        }
    }

    /// Decodes one `0B 01` peer-list page for a model that reports the list.
    ///
    /// The page container is the legacy dual-connections module's format; a
    /// model that does not register the module rejects the body.
    pub fn decode_peers_page(self, body: &[u8]) -> Result<PeersPage, ModelError> {
        if self.capabilities().dual_connections_peer_read {
            dual_connections::decode_peers_page(body)
        } else {
            Err(ModelError::InvalidPeers)
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3028 family needs the serial that selects its public code. The
    /// D1202 family shares one measured layout and one state serial, so it is
    /// confirmed by that shared layout rather than by the serial's model number.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        if matches!(self, Self::D1202 | Self::D1202C) {
            return d1202::has_confirmed_layout(body)
                .then(|| self.decode_state(body).ok())
                .flatten();
        }
        let layout_matches = match self {
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
            Self::D1202 | Self::D1202C => false,
        };
        let serial_matches = match self {
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3954 => a3954_state_serial_is_recognized(body),
            Self::A3062 | Self::A3949 => true,
            Self::D1202 | Self::D1202C => false,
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
            spatial_audio: None,
            connection: None,
        })
    }

    /// Builds the driver's measured equalizer write body from a fresh state response.
    ///
    /// The write re-encodes the state's hear-id fields with hear-id disabled, so
    /// the requested curve is the one in effect. The A3028 family writes only its
    /// eight bands and has no hear-id block.
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<Vec<u8>, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::equalizer_write_body(setting, state),
            Self::A3062 => a3062::equalizer_write_body(setting, state),
            Self::D1202 | Self::D1202C => d1202::equalizer_write_body(setting, state),
            Self::A3949 | Self::A3954 => Err(ModelError::InvalidEqualizerWrite),
        }
    }

    /// Builds the driver's spatial audio change from a fresh state response.
    pub fn spatial_audio_write(
        self,
        write: SpatialAudioWrite,
        state: &DeviceState,
        raw_state: &[u8],
    ) -> Result<d1202::SpatialAudioFrame, ModelError> {
        match self {
            Self::D1202 | Self::D1202C => d1202::spatial_audio_write(write, state, raw_state),
            Self::A3028 | Self::A3029 | Self::A3062 | Self::A3949 | Self::A3954 => {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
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
    /// The session can confirm writes of the spatial audio setting.
    pub spatial_audio_write: bool,
    /// The session can confirm writes of the multipoint enabled flag.
    pub dual_connections_write: bool,
    /// The session can read the masked dual-connections peer list.
    pub dual_connections_peer_read: bool,
    /// The session can forget a peer and confirm it from a fresh list read.
    pub dual_connections_peer_forget: bool,
    /// The session can confirm writes of the LDAC flag.
    pub ldac_write: bool,
    /// The session can confirm writes of the touch-tone flag.
    pub touch_tone_write: bool,
    /// The session can confirm writes of the low battery prompt flag.
    pub low_battery_prompt_write: bool,
    /// The session can confirm writes of the high-volume limiter.
    pub limit_high_volume_write: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SoundModeControls {
    A3028([u8; 3]),
    A3062([u8; 5]),
    A3954(A3954SoundModeControls),
    D1202([u8; 7]),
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
    /// clients. A write is confirmed against [`Self::equalizer_left`] and
    /// [`Self::equalizer_right`] instead of this snapshot.
    pub equalizer: Option<EqualizerSetting>,
    /// The curve reported for the first equalizer channel, if any.
    pub equalizer_left: Option<EqualizerSetting>,
    /// The curve reported for the second equalizer channel, if any.
    ///
    /// `None` means the state response did not report a second channel, so a
    /// stereo equalizer write must not be confirmed from the first channel alone.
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
    /// Spatial audio reported by a model that supports it.
    pub spatial_audio: Option<SpatialAudio>,
    /// Read-only connection settings reported by a model that supports them.
    pub connection: Option<ConnectionSettings>,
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

    /// Builds the eight-byte ambient-mode write of the D1202 family.
    pub fn d1202_sound_mode_write(self, mode: SoundMode) -> Result<[u8; 8], ModelError> {
        let Some(SoundModeControls::D1202(controls)) = self.sound_mode_controls else {
            return Err(ModelError::InvalidSoundModeWrite);
        };
        d1202::ambient_sound_mode_write(mode, controls)
    }

    /// Builds a spatial audio change from the fresh state response.
    pub fn spatial_audio_write(
        self,
        write: SpatialAudioWrite,
        raw_state: &[u8],
    ) -> Result<d1202::SpatialAudioFrame, ModelError> {
        if !self.model.capabilities().spatial_audio_write {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        self.spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioWrite)?;
        self.model.spatial_audio_write(write, &self, raw_state)
    }

    /// Whether a fresh read-back can confirm an equalizer write.
    ///
    /// The legacy `*_tws` registration exposes the equalizer only while both
    /// earbuds are connected. A model that reports its TWS status must confirm
    /// that connection: an unrecognized status is not a confirmed connection.
    /// A model that does not report the status at all cannot gate on it.
    pub fn equalizer_write_available(self) -> bool {
        if !self.model.capabilities().equalizer_write {
            return false;
        }
        if self.model.reports_tws_status() {
            self.tws_connected == Some(true)
        } else {
            true
        }
    }

    /// Whether a fresh read-back reports the requested curve on every channel
    /// the model's equalizer write changes.
    pub fn equalizer_matches(self, setting: EqualizerSetting) -> bool {
        let expected = self.model.equalizer_expected_state(setting);
        match expected.right {
            Some(right) => {
                self.equalizer_left == expected.left && self.equalizer_right == Some(right)
            }
            None => match expected.left {
                Some(left) => self.equalizer_left == Some(left) || self.equalizer == Some(left),
                None => false,
            },
        }
    }

    /// Builds the multipoint enabled write of a model that reports the setting.
    pub fn dual_connections_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().dual_connections_write || self.connection.is_none() {
            return Err(ModelError::InvalidDualConnectionsWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the LDAC flag write of a model that reports the flag.
    ///
    /// The legacy write is fire-and-forget; the session confirms it with the
    /// dedicated `01 7F` request. An unrecognized reported flag leaves the
    /// setting unknown, so it cannot admit a write.
    pub fn ldac_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().ldac_write
            || self.connection.and_then(|settings| settings.ldac).is_none()
        {
            return Err(ModelError::InvalidLdacWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the touch-tone flag write of a model that reports the flag.
    pub fn touch_tone_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().touch_tone_write
            || self
                .connection
                .and_then(|settings| settings.touch_tone)
                .is_none()
        {
            return Err(ModelError::InvalidTouchToneWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the low battery prompt flag write of a model that reports the flag.
    pub fn low_battery_prompt_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().low_battery_prompt_write
            || self
                .connection
                .and_then(|settings| settings.low_battery_prompt)
                .is_none()
        {
            return Err(ModelError::InvalidLowBatteryPromptWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds the two-frame high-volume limiter write.
    ///
    /// The legacy state modifier sends `20 82` for the enable flag and the
    /// decibel limit and `20 81` for the reading refresh rate. One session
    /// operation carries both frames, and a fresh state response confirms all
    /// three fields. An unknown reported field rejects the write before any
    /// frame is built.
    pub fn limit_high_volume_write(
        self,
        setting: LimitHighVolume,
    ) -> Result<LimitHighVolumeWrite, ModelError> {
        if !self.model.capabilities().limit_high_volume_write
            || self
                .connection
                .and_then(|settings| settings.limit_high_volume)
                .is_none()
        {
            return Err(ModelError::InvalidLimitHighVolumeWrite);
        }
        d1202::limit_high_volume_write(setting)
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

/// The side of the pair that hosts the current connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostDevice {
    /// The left earbud hosts the connection.
    Left,
    /// The right earbud hosts the connection.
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

/// Spatial audio reported and written by a model that supports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudio {
    /// Whether spatial audio is enabled.
    pub enabled: bool,
    /// The spatial audio mode.
    pub mode: SpatialAudioMode,
}

/// A spatial audio change requested at the session level.
///
/// The driver owns the wire encoding: enabling uses the model's spatial audio
/// command, while disabling follows the model's legacy path. The requested mode
/// keeps the model-specific mode values so the same command shape works for
/// every model that reports spatial audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioWrite {
    /// Whether spatial audio should be enabled.
    pub enabled: bool,
    /// The mode the device should report after the write.
    pub mode: SpatialAudioMode,
}

/// Spatial audio modes of the D1202 family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialAudioMode {
    /// Music.
    Music,
    /// Movie.
    Movie,
    /// Gaming.
    Gaming,
}

impl SpatialAudioMode {
    /// Decodes the measured mode byte.
    ///
    /// An unrecognized byte is not reported as a known mode: the spatial audio
    /// setting stays unknown instead of being clamped to the music mode, so an
    /// unknown value cannot confirm a request for the clamped one.
    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Music),
            2 => Some(Self::Movie),
            3 => Some(Self::Gaming),
            _ => None,
        }
    }

    const fn wire(self) -> u8 {
        match self {
            Self::Music => 0,
            Self::Movie => 2,
            Self::Gaming => 3,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Movie => "Movie",
            Self::Gaming => "Gaming",
        }
    }
}

/// High-volume limit reported by the D1202 family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitHighVolume {
    /// Whether the limit is enabled.
    pub enabled: bool,
    /// The decibel limit.
    pub db_limit: u8,
    /// How often the reading is refreshed.
    pub refresh_rate: DecibelReadingRefreshRate,
}

/// The two wire bodies and the value that confirms a high-volume limiter write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LimitHighVolumeWrite {
    body: [u8; 2],
    refresh_body: [u8; 1],
    expected: LimitHighVolume,
}

impl LimitHighVolumeWrite {
    /// The `20 82` body with the enable flag and decibel limit.
    pub const fn body(self) -> [u8; 2] {
        self.body
    }

    /// The `20 81` body with the reading refresh rate.
    pub const fn refresh_body(self) -> [u8; 1] {
        self.refresh_body
    }

    /// The value a fresh state response must report for this write.
    pub const fn expected(self) -> LimitHighVolume {
        self.expected
    }
}

/// Refresh rate of the high-volume decibel reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecibelReadingRefreshRate {
    /// Every reading.
    RealTime,
    /// Every ten seconds.
    TenSeconds,
    /// Every minute.
    OneMinute,
}

impl DecibelReadingRefreshRate {
    /// Decodes the measured rate byte.
    ///
    /// An unrecognized byte is not reported as the default real-time reading:
    /// clamping it would make an unknown field confirm a request for the
    /// clamped value.
    fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::RealTime),
            1 => Some(Self::TenSeconds),
            2 => Some(Self::OneMinute),
            _ => None,
        }
    }

    /// Encodes the rate byte for the `20 81` write.
    const fn encode(self) -> u8 {
        match self {
            Self::RealTime => 0,
            Self::TenSeconds => 1,
            Self::OneMinute => 2,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::RealTime => "RealTime",
            Self::TenSeconds => "10s",
            Self::OneMinute => "1m",
        }
    }
}

/// Connection settings reported by the D1202 family.
///
/// Every boolean flag is `None` when the reported byte is not a recognized
/// enabled or disabled value, so an unknown value cannot be confirmed as either
/// state and a write from it is rejected before a frame is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionSettings {
    /// Whether the earbuds are connected to each other.
    pub tws_connected: bool,
    /// The side that hosts the current connection.
    pub host_device: HostDevice,
    /// Whether multipoint connections are enabled.
    pub dual_connections_enabled: Option<bool>,
    /// Whether LDAC is enabled.
    pub ldac: Option<bool>,
    /// Whether the touch tone is enabled.
    pub touch_tone: Option<bool>,
    /// Whether the low battery prompt is enabled.
    pub low_battery_prompt: Option<bool>,
    /// The high-volume limit, when every reported field is recognized.
    pub limit_high_volume: Option<LimitHighVolume>,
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
/// A driver that writes two channel blocks requires every channel to report the
/// requested curve; a driver with one decoded curve leaves the second channel
/// `None` and confirms through [`DeviceState::equalizer_left`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StereoEqualizer {
    /// The curve the first equalizer channel must report.
    pub left: Option<EqualizerSetting>,
    /// The curve the second equalizer channel must report, when the write
    /// changes it.
    pub right: Option<EqualizerSetting>,
}

/// Auto power off value reported by the optional extra fields of the A3028 family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AutoPowerOff {
    /// Whether the device powers off after the selected idle duration.
    pub enabled: bool,
    /// Index into the model's four-entry duration table.
    pub duration: u8,
}

/// A requested auto power off change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoPowerOffSetting {
    /// Enable auto power off with an index into the model's duration table.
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
    /// The device does not report a writable spatial audio setting.
    #[error("unsupported device spatial audio write")]
    InvalidSpatialAudioWrite,
    /// The device does not report a writable multipoint enabled flag.
    #[error("unsupported device dual connections write")]
    InvalidDualConnectionsWrite,
    /// The device does not report the dual-connections peer list.
    #[error("invalid device dual connections peer page")]
    InvalidPeers,
    /// The requested peer position is outside the confirmed list.
    #[error("unsupported device dual connections peer")]
    InvalidDualConnectionsPeer,
    /// The legacy driver sends the peer action without a response, so the
    /// session has no measured acknowledgement contract to confirm it.
    #[error("unsupported unconfirmed device dual connections peer action")]
    UnconfirmedDualConnectionsPeer,
    /// The device does not report a writable LDAC flag.
    #[error("unsupported device LDAC write")]
    InvalidLdacWrite,
    /// The device does not report a writable touch-tone flag.
    #[error("unsupported device touch tone write")]
    InvalidTouchToneWrite,
    /// The device does not report a writable low battery prompt flag.
    #[error("unsupported device low battery prompt write")]
    InvalidLowBatteryPromptWrite,
    /// The device does not report a writable high-volume limiter value.
    #[error("unsupported device high-volume limiter write")]
    InvalidLimitHighVolumeWrite,
    /// The confirmed state cannot support an equalizer write: the earbuds are
    /// not connected to each other, so the legacy registration hides the
    /// equalizer.
    #[error("device equalizer state is unavailable for a write")]
    EqualizerUnavailable,
    /// The serial names a model family whose public code needs a discriminating
    /// identification feature that this probe does not carry.
    #[error("ambiguous device model")]
    AmbiguousModel,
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

    /// Whether the serial starts with an ASCII prefix.
    fn starts_with(&self, prefix: &[u8]) -> bool {
        self.0.starts_with(prefix)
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
