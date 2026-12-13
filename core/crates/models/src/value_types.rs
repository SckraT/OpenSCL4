//! The state and setting value types shared by the model drivers.

use crate::optional_bool;

/// Case toggles carried by one A3954 case-feature write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaseFeatures {
    /// Atmospheric pressure detection during descent.
    pub atmospheric: bool,
    /// Remote camera shutter from the case.
    pub remote_camera: bool,
    /// Find-my-device ringing from the case.
    pub find_device: bool,
    /// Spatial audio controlled from the case.
    pub case_spatial_audio: bool,
}

impl CaseFeatures {
    /// Encodes a `07 87` write, whose barometer flag follows the other three.
    pub const fn bytes(self) -> [u8; 4] {
        [
            self.remote_camera as u8,
            self.find_device as u8,
            self.case_spatial_audio as u8,
            self.atmospheric as u8,
        ]
    }

    /// Reads the state reply, which carries the barometer flag first.
    pub(crate) fn decode(body: &[u8]) -> Option<Self> {
        let [
            atmospheric @ 0..=1,
            remote_camera @ 0..=1,
            find_device @ 0..=1,
            case_spatial_audio @ 0..=1,
        ] = body
        else {
            return None;
        };
        Some(Self {
            atmospheric: *atmospheric == 1,
            remote_camera: *remote_camera == 1,
            find_device: *find_device == 1,
            case_spatial_audio: *case_spatial_audio == 1,
        })
    }
}

/// Language of the A3954 charging case prompts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CaseLanguage {
    /// Japanese.
    #[default]
    Japanese,
    /// English.
    English,
    /// Chinese.
    Chinese,
}

impl CaseLanguage {
    /// The measured value for a valid wire byte.
    pub(crate) const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Japanese),
            1 => Some(Self::English),
            2 => Some(Self::Chinese),
            _ => None,
        }
    }

    pub(crate) const fn wire(self) -> u8 {
        match self {
            Self::Japanese => 0,
            Self::English => 1,
            Self::Chinese => 2,
        }
    }

    /// Returns the stable identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Japanese => "Japanese",
            Self::English => "English",
            Self::Chinese => "Chinese",
        }
    }
}

/// Atmospheric pressure reported by the A3954 charging case.
///
/// The legacy driver decodes one byte and displays it as hundredths of a
/// standard atmosphere (`AirPressure::Display`, `x-standard-atmospheres`), so
/// the byte is not a percentage: `0x62` is `0.98 Atm`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AirPressure(u8);

impl AirPressure {
    /// Wraps the raw hundredths reading, as the legacy parser does.
    pub const fn from_hundredths(hundredths: u8) -> Self {
        Self(hundredths)
    }

    /// The raw hundredths reading.
    pub const fn hundredths(self) -> u8 {
        self.0
    }
}

impl std::fmt::Display for AirPressure {
    /// Formats the value the way the legacy structure does, e.g. `0.98`.
    ///
    /// The legacy formatter does not pad the fractional part (`1.0` for one
    /// atmosphere), so this keeps the same output.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.0 / 100, self.0 % 100)
    }
}

/// The wait time the A3954 Easy Chat keeps listening.
///
/// The legacy enum registers three wire values and has no separate read for
/// them; the measured state carries the same code at body offset 158.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasyChatWaitTime {
    /// Five seconds.
    FiveSeconds,
    /// Ten seconds.
    TenSeconds,
    /// Fifteen seconds.
    FifteenSeconds,
}

impl EasyChatWaitTime {
    /// The measured wire code.
    pub const fn wire(self) -> u8 {
        match self {
            Self::FiveSeconds => 0,
            Self::TenSeconds => 1,
            Self::FifteenSeconds => 2,
        }
    }

    /// The wait time of a measured wire code; an unknown code has no value.
    pub const fn from_wire(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::FiveSeconds),
            1 => Some(Self::TenSeconds),
            2 => Some(Self::FifteenSeconds),
            _ => None,
        }
    }

    /// The wait time in seconds, for consumers that publish a scalar.
    pub const fn seconds(self) -> u8 {
        match self {
            Self::FiveSeconds => 5,
            Self::TenSeconds => 10,
            Self::FifteenSeconds => 15,
        }
    }
}

/// Easy Chat state of the measured A3954 layout.
///
/// The two fields come from two separate state bytes, and the legacy state
/// modifier writes both together, so a one-field change keeps the other
/// reported value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EasyChat {
    /// Whether Easy Chat is enabled.
    pub enabled: bool,
    /// How long the earbuds keep listening for the wake phrase.
    pub wait_time: EasyChatWaitTime,
}

impl EasyChat {
    /// Reads both measured bytes; an unrecognized code makes the field unknown.
    pub fn from_wire(enabled: u8, wait_time: u8) -> Option<Self> {
        let enabled = optional_bool(enabled)?;
        let wait_time = EasyChatWaitTime::from_wire(wait_time)?;
        Some(Self { enabled, wait_time })
    }
}

/// One Easy Chat field changed against the reported current value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EasyChatSetting {
    /// Enable or disable Easy Chat.
    Enabled(bool),
    /// Change the wait time.
    WaitTime(EasyChatWaitTime),
}

impl EasyChatSetting {
    /// The whole Easy Chat value a read-back must report after this change.
    pub const fn expected(self, current: EasyChat) -> EasyChat {
        match self {
            Self::Enabled(enabled) => EasyChat { enabled, ..current },
            Self::WaitTime(wait_time) => EasyChat {
                wait_time,
                ..current
            },
        }
    }

    /// The `10 9D` body: both fields, with the changed one applied.
    pub const fn write_body(self, current: EasyChat) -> [u8; 2] {
        let expected = self.expected(current);
        [
            if expected.enabled { 1 } else { 0 },
            expected.wait_time.wire(),
        ]
    }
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

/// The measured TWS status of a paired or dual-battery state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwsStatus {
    /// Whether the earbuds are connected to each other.
    ///
    /// `None` when the state reports a byte outside the measured values: an
    /// unknown byte is not a confirmed disconnection. This mirrors
    /// [`DeviceState::tws_connected`](crate::DeviceState::tws_connected).
    pub connected: Option<bool>,
    /// The side that hosts the connection.
    pub host: HostDevice,
}

impl TwsStatus {
    /// Whether the left earbud hosts the connection.
    pub const fn host_is_left(self) -> bool {
        matches!(self.host, HostDevice::Left)
    }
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
    pub(crate) fn decode(byte: u8) -> Option<Self> {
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
