//! The state and setting value types shared by the model drivers.

use crate::a3959;
use crate::{
    Button, COLORFUL_LIGHTS_AUTO_OFF_COMMAND, COLORFUL_LIGHTS_BRIGHTNESS_COMMAND,
    COLORFUL_LIGHTS_COLOR_COMMAND, COLORFUL_LIGHTS_ENABLED_COMMAND, COLORFUL_LIGHTS_MODE_COMMAND,
    DeviceState, FirmwareVersion, Gesture, optional_bool,
};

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

/// Number of (side, gesture) pairs a paired button configuration can carry.
pub const BUTTON_GESTURES: usize = 8;

pub const fn button_index(button: Button, gesture: Gesture) -> usize {
    (gesture as usize) * 2 + (button as usize)
}

/// Reported action state of one paired-layout button gesture.
///
/// The legacy layouts pack the connected and disconnected TWS action ids into
/// one byte, and the `0xF` half marks the gesture as disabled. Both halves must
/// carry a known id or the disabled marker for the entry to be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedButtonStatus {
    raw: u8,
    connected: Option<u8>,
    disconnected: Option<u8>,
}

impl PairedButtonStatus {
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

/// Decoded per-gesture button actions of one paired state response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedButtonConfiguration {
    statuses: [Option<PairedButtonStatus>; BUTTON_GESTURES],
}

impl PairedButtonConfiguration {
    pub(crate) fn new(statuses: [Option<PairedButtonStatus>; BUTTON_GESTURES]) -> Self {
        Self { statuses }
    }

    /// The reported status of one side and gesture.
    ///
    /// `None` means the model does not report that gesture or that the measured
    /// byte carries an action id outside the model's table; neither confirms a
    /// write.
    pub fn status(self, button: Button, gesture: Gesture) -> Option<PairedButtonStatus> {
        self.statuses[button_index(button, gesture)]
    }
}

/// A paired-layout button action write and the half a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedButtonWrite {
    pub(crate) body: [u8; 3],
    pub(crate) expected: PairedButtonExpectation,
}

impl PairedButtonWrite {
    /// The write body: the side, the button id and the packed action byte.
    ///
    /// The command is the model's own: `04 81` for the main table and `04 87`
    /// for the A3330 call-button table.
    pub const fn body(self) -> [u8; 3] {
        self.body
    }

    /// The half of the action byte a read-back must report.
    pub const fn expected(self) -> PairedButtonExpectation {
        self.expected
    }
}

/// Which legacy button table of a paired state a write addresses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairedButtonTable {
    /// The `04 81` table every paired model registers.
    Standard,
    /// The A3330 `04 87` call-button table.
    Call,
}

impl PairedButtonTable {
    pub(crate) fn configuration(self, paired: PairedState) -> Option<PairedButtonConfiguration> {
        match self {
            Self::Standard => paired.buttons,
            Self::Call => paired.call_buttons,
        }
    }
}

/// The action half of a paired-layout button write a fresh read-back must
/// report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedButtonExpectation {
    pub(crate) button: Button,
    pub(crate) gesture: Gesture,
    pub(crate) tws_connected: bool,
    pub(crate) action: Option<u8>,
    pub(crate) table: PairedButtonTable,
}

impl PairedButtonExpectation {
    /// Whether the write selected the connected half of the TWS action byte.
    pub const fn tws_connected(self) -> bool {
        self.tws_connected
    }

    /// The action reported by the changed half of a fresh state, if any.
    pub fn observed(self, state: DeviceState) -> Option<Option<u8>> {
        let paired = state.paired?;
        let status = self
            .table
            .configuration(paired)?
            .status(self.button, self.gesture)?;
        Some(status.action(self.tws_connected))
    }

    /// Whether the state reports the requested action in the changed half.
    ///
    /// Only the half selected when the write was built is compared, so a TWS
    /// change between the write and its read-back cannot confirm another half.
    pub fn matches(self, state: DeviceState) -> bool {
        self.observed(state) == Some(self.action)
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
    pub(crate) body: [u8; 1],
    pub(crate) expected: i8,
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

/// Read-only settings reported by the paired state layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairedState {
    /// TWS connection status.
    pub tws: TwsStatus,
    /// Whether the button controls are enabled, when the model reports them.
    pub buttons_enabled: Option<bool>,
    /// Per-gesture button actions, when the model reports its action block.
    pub buttons: Option<PairedButtonConfiguration>,
    /// Per-gesture call-button actions, when the model registers a second table
    /// (the A3330). The entries are the same side and gesture pair as the main
    /// table, so they are kept in a separate configuration.
    pub call_buttons: Option<PairedButtonConfiguration>,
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

/// One field of a model's managed sound-mode block that the session can write.
///
/// The packed A3035/A3040/A3062 block and the D1202 family's seven-byte block
/// carry their sub-modes as bytes the legacy registrations expose as settings.
/// The catalog translates one setting value into one of these fields, and the
/// session writes the whole `06 81` body from the confirmed state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManagedSoundModeField {
    /// The manual noise-canceling strength, 1..=5.
    ManualNoiseCanceling,
    /// The read-only adaptive noise-canceling level.
    AdaptiveNoiseCancelingLevel,
    /// The manual transparency strength, 1..=5.
    ManualTransparency,
    /// The noise-canceling sub-mode byte of the model's own enum.
    NoiseCancelingMode,
    /// The transparency sub-mode byte of the model's own enum.
    TransparencyMode,
    /// Whether wind-noise suppression is enabled.
    WindNoiseSuppression,
    /// The multi-scene sub-mode byte of the model's own enum.
    MultiSceneNoiseCanceling,
    /// Whether real-time adaptive noise canceling is enabled.
    RealTimeAdaptiveNoiseCanceling,
}

impl ManagedSoundModeField {
    /// The stable code of the field, used in the evidence and the catalog.
    pub const fn code(self) -> &'static str {
        match self {
            Self::ManualNoiseCanceling => "manualNoiseCanceling",
            Self::AdaptiveNoiseCancelingLevel => "adaptiveNoiseCanceling",
            Self::ManualTransparency => "manualTransparency",
            Self::NoiseCancelingMode => "noiseCancelingMode",
            Self::TransparencyMode => "transparencyMode",
            Self::WindNoiseSuppression => "windNoiseSuppression",
            Self::MultiSceneNoiseCanceling => "multiSceneNoiseCanceling",
            Self::RealTimeAdaptiveNoiseCanceling => "realTimeAdaptiveNoiseCanceling",
        }
    }
}

/// One requested value of a managed sound-mode field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ManagedSoundModeWrite {
    /// The field to change.
    pub field: ManagedSoundModeField,
    /// The requested wire value; booleans are `0`/`1`.
    pub value: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundModeControls {
    A3004([u8; 3]),
    /// The shared four-byte ambient block of the A3028, A3029, A3931, A3933,
    /// A3935 and A3939 families.
    Ambient([u8; 3]),
    A3035([u8; 4]),
    A3040([u8; 5]),
    A3062([u8; 5]),
    /// The six-byte sound-mode block of the A3953 Liberty state.
    A3953([u8; 6]),
    /// The seven-byte sound-mode block of the A3957 Liberty state.
    A3957([u8; 7]),
    /// The six-byte sound-mode block of a dual-battery model, as reported.
    Dual([u8; 6]),
    SeparateIdentity([u8; 4]),
    A3954(A3954SoundModeControls),
    A3959(a3959::A3959SoundModes),
    /// The seven-byte sound-mode block of the D1202 family.
    D1202([u8; 7]),
}

/// A validated equalizer write for one model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EqualizerWrite {
    command: [u8; 2],
    body: Vec<u8>,
}

impl EqualizerWrite {
    pub(crate) fn new(command: [u8; 2], body: Vec<u8>) -> Self {
        Self { command, body }
    }

    /// The wire command selected for this write.
    pub const fn command(&self) -> [u8; 2] {
        self.command
    }

    /// The wire body of the write.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Consumes the write into its command and body.
    pub fn into_parts(self) -> ([u8; 2], Vec<u8>) {
        (self.command, self.body)
    }
}

/// Firmware versions read from a separate `01 05` identity response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdentityFirmware {
    /// Left earbud firmware, when the response reports it.
    pub left: Option<FirmwareVersion>,
    /// Right earbud firmware, when the response reports it.
    pub right: Option<FirmwareVersion>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A3954SoundModeControls {
    pub(crate) position: u8,
    pub(crate) airplane_mode: u8,
    pub(crate) wind_noise_suppression: bool,
    pub(crate) wind_noise_detected: bool,
}
