//! The sound-mode and spatial-audio value types shared by the model drivers.

use crate::{A3954_SOUND_MODE, A3954_STATE_LENGTH, ModelDriver, ModelError};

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

    pub(crate) fn decode(byte: u8) -> Option<Self> {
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

    pub(crate) fn decode(model: ModelDriver, byte: u8) -> Option<Self> {
        match (model, byte) {
            (
                ModelDriver::A3947
                | ModelDriver::A3955
                | ModelDriver::A3957
                | ModelDriver::A3936
                | ModelDriver::A3952
                | ModelDriver::A3968,
                0,
            ) => Some(Self::Manual),
            (
                ModelDriver::A3947
                | ModelDriver::A3955
                | ModelDriver::A3957
                | ModelDriver::A3936
                | ModelDriver::A3952
                | ModelDriver::A3968,
                1,
            ) => Some(Self::Adaptive),
            (ModelDriver::A3947 | ModelDriver::A3957, 2) => Some(Self::Transportation),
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

    pub(crate) fn decode(byte: u8) -> Option<Self> {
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

    pub(crate) fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Transport),
            1 => Some(Self::Outdoor),
            2 => Some(Self::Indoor),
            3 => Some(Self::Custom),
            _ => None,
        }
    }
}

/// Noise-canceling sub-mode of the four-byte ambient sound-mode block.
///
/// The values are the legacy `NoiseCancelingMode` byte order. The A3027, A3030,
/// A3028, A3029 and A3031 register the `Transport`, `Indoor` and `Outdoor`
/// entries; the A3951 also registers the fourth parser value (`Custom`) as a
/// selectable setting. For the other families it stays an unknown state byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmbientNoiseCancelingMode {
    /// Transport scenario.
    Transport,
    /// Outdoor scenario.
    Outdoor,
    /// Indoor scenario.
    Indoor,
    /// A3951 user-defined noise-canceling level.
    ///
    /// The legacy parser accepts the fourth wire value for the shared family,
    /// but only the A3951 registration exposes it as a selectable setting.
    Custom,
}

impl AmbientNoiseCancelingMode {
    /// The wire value of the sub-mode.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Transport => 0,
            Self::Outdoor => 1,
            Self::Indoor => 2,
            Self::Custom => 3,
        }
    }

    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Transport => "Transport",
            Self::Outdoor => "Outdoor",
            Self::Indoor => "Indoor",
            Self::Custom => "Custom",
        }
    }

    /// Decodes the parser's four wire values; model registration still decides
    /// which of them are selectable.
    pub(crate) fn decode(byte: u8) -> Option<Self> {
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

/// The complete final control block a read-back must report for a sub-mode write.
///
/// The Liberty models report a seven-byte block and the six-button dual-battery
/// models the shared six-byte block; the session keeps one expectation and one
/// dispatch path for both widths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendedSubmodeControls {
    /// The seven-byte control block of the A3947, A3955 and A3957.
    Seven([u8; 7]),
    /// The shared six-byte block of the A3936, A3952 and A3968.
    Six([u8; 6]),
    /// The six-byte sound-mode block of the A3953.
    A3953([u8; 6]),
}

/// The decoded seven-byte extended sound-mode block of the Liberty 4 NC and P40i.
///
/// Every field the legacy parser accepts is decoded into a value; a byte outside
/// the documented set decodes as `None`, never as a known default. The raw block
/// is kept so a sub-mode write can echo the fields it does not change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtendedSoundModes {
    pub(crate) block: [u8; 7],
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
    pub(crate) fn with_change(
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

    /// The sub-mode value the fresh block reports for the requested field.
    pub fn observed(self, setting: ExtendedSoundModeSetting) -> Option<ExtendedSoundModeSetting> {
        match setting {
            ExtendedSoundModeSetting::Transparency(_) => self
                .transparency_mode
                .map(ExtendedSoundModeSetting::Transparency),
            ExtendedSoundModeSetting::NoiseCanceling(_) => self
                .noise_canceling_mode
                .map(ExtendedSoundModeSetting::NoiseCanceling),
            ExtendedSoundModeSetting::ManualNoiseCanceling(_) => self
                .manual_noise_canceling
                .map(ExtendedSoundModeSetting::ManualNoiseCanceling),
            ExtendedSoundModeSetting::Transportation(_) => self
                .transportation_mode
                .map(ExtendedSoundModeSetting::Transportation),
            ExtendedSoundModeSetting::MultiScene(_) => self
                .multi_scene_noise_canceling
                .map(ExtendedSoundModeSetting::MultiScene),
            ExtendedSoundModeSetting::WindNoiseSuppression(_) => self
                .wind_noise_suppression
                .map(ExtendedSoundModeSetting::WindNoiseSuppression),
            ExtendedSoundModeSetting::EnvironmentDetection(_) => self
                .environment_detection
                .map(ExtendedSoundModeSetting::EnvironmentDetection),
        }
    }
}

impl SoundMode {
    pub(crate) fn decode(byte: u8) -> Result<Self, ModelError> {
        match byte {
            0 => Ok(Self::NoiseCanceling),
            1 => Ok(Self::Transparency),
            2 => Ok(Self::Normal),
            3 => Ok(Self::AirplaneMode),
            _ => Err(ModelError::UnknownSoundMode),
        }
    }

    /// The wire value of the ambient sound mode.
    pub const fn wire(self) -> u8 {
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

/// Playback mode of the spatial-audio stage.
///
/// The enum is the shared spelling of the setting, not a wire format: the
/// A3953 offers `Music` and `Movie`, the A3954 offers the whole measured set,
/// and each driver accepts only the values its legacy registration exposes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialAudioMode {
    /// Music.
    Music,
    /// Podcast.
    Podcast,
    /// Movie.
    Movie,
    /// Gaming.
    Gaming,
}

impl SpatialAudioMode {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Podcast => "Podcast",
            Self::Movie => "Movie",
            Self::Gaming => "Gaming",
        }
    }
}

/// The stage variant of the spatial-audio controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpatialAudioMusicMode {
    /// The stage stays fixed to the head.
    Fixed,
    /// The stage follows head movement.
    HeadTracking,
}

impl SpatialAudioMusicMode {
    /// Returns the stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::HeadTracking => "HeadTracking",
        }
    }

    pub(crate) const fn wire(self) -> u8 {
        match self {
            Self::Fixed => 1,
            Self::HeadTracking => 2,
        }
    }
}

/// Spatial-audio controls carried by a model's state and write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioState {
    /// Whether spatial audio is enabled.
    pub enabled: bool,
    /// The playback mode the stage is tuned for.
    pub mode: SpatialAudioMode,
    /// The stage variant: fixed or head tracking.
    ///
    /// `None` when the model's spatial-audio setting carries no stage variant
    /// (the D1202 family): the value is absent rather than defaulted, so an
    /// unknown stage can never confirm a tracking request.
    pub music_mode: Option<SpatialAudioMusicMode>,
}

/// Shared spatial-audio request accepted by the session for every model.
///
/// The request names only the controls it changes: a field left `None` keeps
/// the value of the fresh confirmed state, so a request never substitutes a
/// default for a control the caller did not ask to change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioWrite {
    /// Whether spatial audio is enabled.
    pub enabled: bool,
    /// The requested playback mode, or none to keep the confirmed one.
    pub mode: Option<SpatialAudioMode>,
    /// The requested stage variant, or none to keep the confirmed one.
    pub music_mode: Option<SpatialAudioMusicMode>,
}

/// One resolved spatial-audio request and the controls its read-back must report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpatialAudioCommand {
    pub(crate) command: [u8; 2],
    pub(crate) body: Vec<u8>,
    pub(crate) expected: SpatialAudioState,
}

impl SpatialAudioCommand {
    pub(crate) fn new(command: [u8; 2], body: Vec<u8>, expected: SpatialAudioState) -> Self {
        Self {
            command,
            body,
            expected,
        }
    }

    /// The wire command the driver selected for this request.
    pub const fn command(&self) -> [u8; 2] {
        self.command
    }

    /// The command body the driver encoded.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// The controls a fresh state response must report after the request.
    pub const fn expected(&self) -> SpatialAudioState {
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
    pub(crate) fn new(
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
