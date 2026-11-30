//! Model drivers for the device pilot.

#![forbid(unsafe_code)]

use std::fmt;

mod a3028;
mod a3062;
mod a3949;
pub mod dual_connections;
pub mod registry;

pub use a3028::{
    A3028_AUTO_POWER_OFF, A3028_EQUALIZER_BANDS, A3028_EQUALIZER_COMMAND, A3028_EQUALIZER_PRESET,
    A3028_SOUND_MODE_FIELDS, AUTO_POWER_OFF_DURATION_COUNT,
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

/// Write the A3954 case toggles.
pub const CASE_FEATURES_COMMAND: [u8; 2] = [0x07, 0x87];

/// Write the A3954 case language.
pub const CASE_LANGUAGE_COMMAND: [u8; 2] = [0x07, 0x8A];

/// Write the A3954 spatial-audio controls.
pub const SPATIAL_AUDIO_COMMAND: [u8; 2] = [0x10, 0x81];

/// Write one A3954 button action.
pub const A3954_BUTTON_COMMAND: [u8; 2] = [0x04, 0x81];

/// Reset every A3954 button action to the device defaults.
pub const A3954_RESET_BUTTONS_COMMAND: [u8; 2] = [0x04, 0x82];

/// Enable or disable simultaneous connections to two devices.
pub const DUAL_CONNECTIONS_COMMAND: [u8; 2] = [0x0b, 0x84];

/// Read the remembered dual-connections peers, one page per response.
pub const DUAL_CONNECTIONS_PEERS_COMMAND: [u8; 2] = [0x0b, 0x01];

/// Disconnect the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_DISCONNECT_COMMAND: [u8; 2] = [0x0b, 0x81];

/// Connect the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_CONNECT_COMMAND: [u8; 2] = [0x0b, 0x82];

/// Forget the peer whose address is carried in the body.
pub const DUAL_CONNECTIONS_FORGET_COMMAND: [u8; 2] = [0x0b, 0x83];

/// Write the A3954-specific sound leak compensation flag.
pub const SOUND_LEAK_COMPENSATION_COMMAND: [u8; 2] = [0x10, 0x9A];

/// Write the A3949 gaming-mode flag.
pub const GAMING_MODE_COMMAND: [u8; 2] = [0x01, 0x87];

/// Write the auto power off value of a model that reports its extra fields.
pub const AUTO_POWER_OFF_COMMAND: [u8; 2] = [0x01, 0x86];

const A3954_STATE_LENGTH: usize = 165;
const A3954_CASE_FIRMWARE: std::ops::Range<usize> = 32..37;
const A3954_CASE_BATTERY: usize = 37;
/// Body offset of the TWS-connected flag; the preceding byte is the host device.
const A3954_TWS_CONNECTED: usize = 1;
/// Body offsets of the equalizer preset id and the first measured channel.
pub const A3954_EQUALIZER_PRESET: std::ops::Range<usize> = 44..46;
/// Body offsets of the first equalizer channel in the measured state layout.
pub const A3954_EQUALIZER_BANDS: std::ops::Range<usize> = 46..56;
/// Body offsets of the second channel, used when the first is absent.
pub const A3954_EQUALIZER_BANDS_SECOND: std::ops::Range<usize> = 56..66;
/// Body offset of the hear-id enable flag in the measured state layout.
pub const A3954_HEAR_ID_ENABLED: usize = 67;
/// Body offsets of the custom hear-id block echoed by an equalizer write.
const A3954_HEAR_ID_VOLUME: std::ops::Range<usize> = 68..88;
const A3954_HEAR_ID_TIME: std::ops::Range<usize> = 88..92;
const A3954_HEAR_ID_TYPE: usize = 92;
/// The measured hear-id type value of a custom curve.
const A3954_HEAR_ID_TYPE_CUSTOM: u8 = 1;
const A3954_HEAR_ID_CUSTOM: std::ops::Range<usize> = 93..113;
const A3954_HEAR_ID_GENRE: std::ops::Range<usize> = 113..115;
const A3954_SOUND_MODE: usize = 125;
/// Body offsets of the eight non-slide button action bytes in state order.
pub const A3954_BUTTONS_MAIN: std::ops::Range<usize> = 116..124;
/// Body offsets of the four slide button action bytes in state order.
pub const A3954_BUTTONS_SLIDE: std::ops::Range<usize> = 161..165;
/// Number of button actions reported by the A3954 state.
pub const A3954_BUTTON_COUNT: usize = 12;
/// Action half of a button byte that disables the button.
pub const A3954_DISABLED_ACTION: u8 = 0x0F;
/// The action ids the legacy A3954 driver offers for every non-slide button.
///
/// This is `COMMON_ACTIONS` from the legacy button module
/// (`lib/src/devices/soundcore/common/modules/button_configuration.rs`), which
/// the A3954 registration uses for the six non-slide press kinds. Disabling is
/// not an action id: it is requested separately and encoded as
/// [`A3954_DISABLED_ACTION`].
pub const A3954_BUTTON_ACTIONS: &[u8] = &[0, 1, 2, 3, 4, 5, 6];
/// The only action the legacy A3954 driver offers for a slide-up gesture.
pub const A3954_SLIDE_UP_ACTIONS: &[u8] = &[0];
/// The only action the legacy A3954 driver offers for a slide-down gesture.
pub const A3954_SLIDE_DOWN_ACTIONS: &[u8] = &[1];
/// Body offset of the dual-connections enable flag.
pub const A3954_DUAL_CONNECTIONS: usize = 142;
/// Every A3954 button in the measured state order.
pub const A3954_BUTTONS: [A3954Button; A3954_BUTTON_COUNT] = [
    A3954Button::LeftSinglePress,
    A3954Button::RightSinglePress,
    A3954Button::LeftDoublePress,
    A3954Button::RightDoublePress,
    A3954Button::LeftTriplePress,
    A3954Button::RightTriplePress,
    A3954Button::LeftLongPress,
    A3954Button::RightLongPress,
    A3954Button::LeftSlideUp,
    A3954Button::RightSlideUp,
    A3954Button::LeftSlideDown,
    A3954Button::RightSlideDown,
];
/// Body offsets of the case-feature toggles.
pub const A3954_CASE_FEATURES: std::ops::Range<usize> = 132..136;
/// Body offsets of the auto power off value.
pub const A3954_AUTO_POWER_OFF: std::ops::Range<usize> = 143..145;
/// Body offsets of the earbud spatial-audio controls.
pub const A3954_SPATIAL_AUDIO: std::ops::Range<usize> = 148..151;
/// Body offset of the sound leak compensation flag.
pub const A3954_SOUND_LEAK_COMPENSATION: usize = 153;
/// Body offset of the case language.
pub const A3954_CASE_LANGUAGE: usize = 157;
/// Length of the measured A3954 equalizer write body.
const A3954_EQUALIZER_WRITE_LENGTH: usize = 114;
/// Offsets of the preset and the two channel curves inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_PRESET: std::ops::Range<usize> = 0..2;
/// Offsets of the two channel curves inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_BANDS: std::ops::Range<usize> = 4..24;
/// Offset of the disabled hear-id flag inside the equalizer write.
pub const A3954_EQUALIZER_WRITE_HEAR_ID_ENABLED: usize = 26;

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
            equalizer_write: matches!(self, Self::A3028 | Self::A3029 | Self::A3062 | Self::A3954),
            gaming_mode_write: matches!(self, Self::A3949),
            auto_power_off_write: matches!(self, Self::A3028 | Self::A3029 | Self::A3954),
            case_features_write: matches!(self, Self::A3954),
            spatial_audio_write: matches!(self, Self::A3954),
            sound_leak_compensation_write: matches!(self, Self::A3954),
            case_language_write: matches!(self, Self::A3954),
            button_configuration_write: matches!(self, Self::A3954),
            button_reset: matches!(self, Self::A3954),
            dual_connections_write: matches!(self, Self::A3954),
            dual_connections_peer_read: matches!(self, Self::A3954),
            dual_connections_peer_forget: matches!(self, Self::A3954),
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
            Self::A3062 | Self::A3949 | Self::A3954 => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3028 | Self::A3029 => a3028::A3028_EQUALIZER_COMMAND,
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

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        match self {
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3028 family needs the serial that selects its public code.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        let layout_matches = match self {
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
        };
        let serial_matches = match self {
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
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
        let tws_connected = a3954_bool(body[A3954_TWS_CONNECTED]);
        let sound_mode = SoundMode::decode(body[A3954_SOUND_MODE])?;
        // The legacy driver marks the curve unavailable until both earbuds are
        // connected; a write then must be rejected before transmission.
        let (equalizer_left, equalizer_right) = if tws_connected == Some(true) {
            a3954_equalizer_channels(body)
        } else {
            (None, None)
        };
        Ok(DeviceState {
            model: self,
            battery,
            sound_mode: Some(sound_mode),
            sound_mode_controls: Some(SoundModeControls::A3954(A3954SoundModeControls {
                position: body[A3954_SOUND_MODE + 1],
                airplane_mode: body[A3954_SOUND_MODE + 2],
                wind_noise_suppression: body[A3954_SOUND_MODE + 3] & 1 != 0,
            })),
            equalizer: equalizer_left.or(equalizer_right),
            equalizer_left,
            equalizer_right,
            gaming_mode: None,
            auto_power_off: a3954_auto_power_off(body),
            tws_connected,
            case_features: CaseFeatures::decode(&body[A3954_CASE_FEATURES]),
            spatial_audio: SpatialAudio::decode(&body[A3954_SPATIAL_AUDIO]),
            sound_leak_compensation: a3954_bool(body[A3954_SOUND_LEAK_COMPENSATION]),
            case_language: CaseLanguage::decode(body[A3954_CASE_LANGUAGE]),
            buttons: a3954_buttons(body),
            dual_connections: a3954_bool(body[A3954_DUAL_CONNECTIONS]),
            firmware_device: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
            firmware_case: FirmwareVersion::parse(&body[A3954_CASE_FIRMWARE])?,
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
            Self::A3949 => Err(ModelError::InvalidEqualizerWrite),
            Self::A3954 => a3954_equalizer_write_body(setting, state),
        }
    }

    /// Builds the measured spatial-audio disable body from a fresh state response.
    ///
    /// The legacy A3954 state modifier turns spatial audio off by resending the
    /// current equalizer configuration unchanged, keeping both measured channel
    /// curves and the hear-id block. The common equalizer writer is not used
    /// because it disables hear id and duplicates one requested curve.
    pub fn spatial_audio_disable_body(self, state: &[u8]) -> Result<Vec<u8>, ModelError> {
        match self {
            Self::A3954 => a3954_spatial_audio_disable_body(state),
            _ => Err(ModelError::InvalidSpatialAudioWrite),
        }
    }

    /// Decodes one `0B 01` peer-list page for a model that reports the list.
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

    /// Whether `action` is an assignable legacy action id for this button.
    pub fn button_action_supported(self, button: A3954Button, action: u8) -> bool {
        self.capabilities().button_configuration_write && button.supports_action(action)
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
    /// The session can confirm writes of the case-feature toggles.
    pub case_features_write: bool,
    /// The session can confirm writes of the earbud spatial-audio controls.
    pub spatial_audio_write: bool,
    /// The session can confirm writes of the sound leak compensation flag.
    pub sound_leak_compensation_write: bool,
    /// The session can confirm writes of the case language.
    pub case_language_write: bool,
    /// The session can confirm writes of one button action.
    pub button_configuration_write: bool,
    /// The session can confirm a button reset from the device acknowledgement.
    pub button_reset: bool,
    /// The session can confirm writes of the dual-connections enable flag.
    pub dual_connections_write: bool,
    /// The session can read the masked dual-connections peer list.
    pub dual_connections_peer_read: bool,
    /// The session can forget a peer and confirm it from a fresh list read.
    pub dual_connections_peer_forget: bool,
}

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
    /// Encodes the four toggles in the measured wire order.
    pub const fn bytes(self) -> [u8; 4] {
        [
            self.atmospheric as u8,
            self.remote_camera as u8,
            self.find_device as u8,
            self.case_spatial_audio as u8,
        ]
    }

    /// Reads the four toggles; a non-boolean byte makes the field unknown.
    fn decode(body: &[u8]) -> Option<Self> {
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

/// Spatial-audio playback mode reported by an A3954.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpatialAudioMode {
    /// Music.
    #[default]
    Music,
    /// Podcast.
    Podcast,
    /// Movie.
    Movie,
    /// Gaming.
    Gaming,
}

impl SpatialAudioMode {
    /// The measured value for a valid wire byte.
    const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Music),
            1 => Some(Self::Podcast),
            2 => Some(Self::Movie),
            3 => Some(Self::Gaming),
            _ => None,
        }
    }

    const fn wire(self) -> u8 {
        match self {
            Self::Music => 0,
            Self::Podcast => 1,
            Self::Movie => 2,
            Self::Gaming => 3,
        }
    }

    /// Returns the stable identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Podcast => "Podcast",
            Self::Movie => "Movie",
            Self::Gaming => "Gaming",
        }
    }
}

/// Head-tracking variant of the A3954 spatial-audio music mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpatialAudioMusicMode {
    /// Fixed.
    #[default]
    Fixed,
    /// Head tracking.
    HeadTracking,
}

impl SpatialAudioMusicMode {
    /// The measured value for a valid wire byte.
    ///
    /// The captured A3954 state reports zero in this byte while spatial audio
    /// is off; the legacy parser normalizes that byte to its default `Fixed`,
    /// so zero is a known encoding of the fixed mode. Any other unrecognized
    /// byte cannot confirm a write and is reported as unknown.
    const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 | 1 => Some(Self::Fixed),
            2 => Some(Self::HeadTracking),
            _ => None,
        }
    }

    const fn wire(self) -> u8 {
        match self {
            Self::Fixed => 1,
            Self::HeadTracking => 2,
        }
    }

    /// Returns the stable identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::HeadTracking => "HeadTracking",
        }
    }
}

/// Earbud spatial-audio controls carried by one A3954 write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpatialAudio {
    /// Whether spatial audio is on.
    pub enabled: bool,
    /// Playback mode.
    pub mode: SpatialAudioMode,
    /// Music mode.
    pub music_mode: SpatialAudioMusicMode,
}

impl SpatialAudio {
    /// Encodes the three controls in the measured wire order.
    pub const fn bytes(self) -> [u8; 3] {
        [self.enabled as u8, self.music_mode.wire(), self.mode.wire()]
    }

    /// Reads the three controls; a non-boolean enable flag or an unrecognized
    /// music mode makes the field unknown.
    fn decode(body: &[u8]) -> Option<Self> {
        let [enabled @ 0..=1, music_mode, mode] = body else {
            return None;
        };
        Some(Self {
            enabled: *enabled == 1,
            mode: SpatialAudioMode::decode(*mode)?,
            music_mode: SpatialAudioMusicMode::decode(*music_mode)?,
        })
    }
}

/// One spatial-audio change requested at the session level.
///
/// The driver chooses the wire command: enabling and disabling have different
/// legacy paths, and some models report only part of the controls. The mode is
/// the model's own playback-mode set; controls the request does not name are
/// kept from the fresh state response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpatialAudioWrite {
    /// Whether spatial audio is on.
    pub enabled: bool,
    /// Playback mode the device should apply.
    pub mode: SpatialAudioMode,
}

/// The wire command and the controls that confirm one spatial-audio change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpatialAudioCommand {
    /// The command that carries the change.
    pub command: [u8; 2],
    /// The command body to transmit.
    pub body: Vec<u8>,
    /// The controls a fresh state response must report.
    pub expected: SpatialAudio,
}

/// One A3954 button whose action can be reassigned.
///
/// The order is the measured state order: left and right single presses,
/// double presses, triple presses and long presses, followed by the slide
/// gestures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A3954Button {
    /// Left single press.
    LeftSinglePress,
    /// Right single press.
    RightSinglePress,
    /// Left double press.
    LeftDoublePress,
    /// Right double press.
    RightDoublePress,
    /// Left triple press.
    LeftTriplePress,
    /// Right triple press.
    RightTriplePress,
    /// Left long press.
    LeftLongPress,
    /// Right long press.
    RightLongPress,
    /// Left slide up.
    LeftSlideUp,
    /// Right slide up.
    RightSlideUp,
    /// Left slide down.
    LeftSlideDown,
    /// Right slide down.
    RightSlideDown,
}

impl A3954Button {
    /// The position of this button's byte in the state response.
    pub const fn index(self) -> usize {
        match self {
            Self::LeftSinglePress => 0,
            Self::RightSinglePress => 1,
            Self::LeftDoublePress => 2,
            Self::RightDoublePress => 3,
            Self::LeftTriplePress => 4,
            Self::RightTriplePress => 5,
            Self::LeftLongPress => 6,
            Self::RightLongPress => 7,
            Self::LeftSlideUp => 8,
            Self::RightSlideUp => 9,
            Self::LeftSlideDown => 10,
            Self::RightSlideDown => 11,
        }
    }

    /// The wire side byte: left is zero and right is one.
    pub const fn side(self) -> u8 {
        match self {
            Self::LeftSinglePress
            | Self::LeftDoublePress
            | Self::LeftTriplePress
            | Self::LeftLongPress
            | Self::LeftSlideUp
            | Self::LeftSlideDown => 0,
            Self::RightSinglePress
            | Self::RightDoublePress
            | Self::RightTriplePress
            | Self::RightLongPress
            | Self::RightSlideUp
            | Self::RightSlideDown => 1,
        }
    }

    /// The wire button id of this button's press kind.
    ///
    /// The ids are the `button_id` values of the legacy A3954 registration
    /// (`lib/src/devices/soundcore/a3954.rs`); the slide gestures are distinct
    /// ids, not extra press kinds of the same id.
    pub const fn button_id(self) -> u8 {
        match self {
            Self::LeftSinglePress | Self::RightSinglePress => 2,
            Self::LeftDoublePress | Self::RightDoublePress => 0,
            Self::LeftTriplePress | Self::RightTriplePress => 5,
            Self::LeftLongPress | Self::RightLongPress => 1,
            Self::LeftSlideUp | Self::RightSlideUp => 6,
            Self::LeftSlideDown | Self::RightSlideDown => 7,
        }
    }

    /// The action ids the legacy A3954 driver offers for this button.
    pub const fn actions(self) -> &'static [u8] {
        match self {
            Self::LeftSlideUp | Self::RightSlideUp => A3954_SLIDE_UP_ACTIONS,
            Self::LeftSlideDown | Self::RightSlideDown => A3954_SLIDE_DOWN_ACTIONS,
            _ => A3954_BUTTON_ACTIONS,
        }
    }

    /// Whether `action` is an assignable legacy action id for this button.
    ///
    /// [`A3954_DISABLED_ACTION`] is not an action id: disabling is requested
    /// with `None`.
    pub const fn supports_action(self, action: u8) -> bool {
        let actions = self.actions();
        let mut index = 0;
        while index < actions.len() {
            if actions[index] == action {
                return true;
            }
            index += 1;
        }
        false
    }

    /// The stable CLI identifier.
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
            Self::LeftSlideUp => "LeftSlideUp",
            Self::RightSlideUp => "RightSlideUp",
            Self::LeftSlideDown => "LeftSlideDown",
            Self::RightSlideDown => "RightSlideDown",
        }
    }
}

/// The two TWS halves of one A3954 button action byte.
///
/// The legacy `ActionStatus::TwsLowBits` encoding packs the action used while
/// both earbuds are connected into the low nibble and the action used while
/// they are separated into the high nibble. A half equal to
/// [`A3954_DISABLED_ACTION`] means the button is disabled in that state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonStatus {
    /// The action used while both earbuds are connected.
    pub connected_action: u8,
    /// The action used while the earbuds are separated.
    pub disconnected_action: u8,
}

/// The measured button actions of an A3954 state response.
///
/// Availability is per button: a button whose reported action byte contains a
/// value outside its legacy assignment table is unknown, while the other
/// buttons of the same state stay readable and writable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonConfiguration {
    statuses: [Option<ButtonStatus>; A3954_BUTTON_COUNT],
}

impl ButtonConfiguration {
    const fn new(statuses: [Option<ButtonStatus>; A3954_BUTTON_COUNT]) -> Self {
        Self { statuses }
    }

    /// The reported halves of one button's action byte, or none when the state
    /// carries an unrecognized action for that button.
    pub const fn status(self, button: A3954Button) -> Option<ButtonStatus> {
        self.statuses[button.index()]
    }
}

/// The half of a button action byte a read-back must report for a write.
///
/// The write changes the half selected by the TWS status at the time the frame
/// is built, so confirmation compares that half even when the read-back reports
/// a different TWS status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonActionExpectation {
    button: A3954Button,
    connected: bool,
    action: u8,
}

impl ButtonActionExpectation {
    /// The button whose action was written.
    pub const fn button(self) -> A3954Button {
        self.button
    }

    /// Whether the written half is the one used while both earbuds are connected.
    pub const fn connected(self) -> bool {
        self.connected
    }

    /// The action id or disabled sentinel the written half must report.
    pub const fn action(self) -> u8 {
        self.action
    }
}

/// The wire body and the half that confirms one button action write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonActionWrite {
    body: [u8; 3],
    expected: ButtonActionExpectation,
}

impl ButtonActionWrite {
    /// The `04 81` body: side, button id and packed action byte.
    pub const fn body(self) -> [u8; 3] {
        self.body
    }

    /// The half a fresh state response must report.
    pub const fn expected(self) -> ButtonActionExpectation {
        self.expected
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
    const fn decode(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Self::Japanese),
            1 => Some(Self::English),
            2 => Some(Self::Chinese),
            _ => None,
        }
    }

    const fn wire(self) -> u8 {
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
    /// This is the first confirmed channel, kept as the single-curve view for
    /// clients. Confirmation of a write uses the two channel fields below.
    pub equalizer: Option<EqualizerSetting>,
    /// The first measured equalizer channel, if the state carries one.
    pub equalizer_left: Option<EqualizerSetting>,
    /// The second measured equalizer channel, if the state carries one.
    pub equalizer_right: Option<EqualizerSetting>,
    /// Whether gaming mode is on, when the device reports a recognized flag.
    pub gaming_mode: Option<bool>,
    /// The reported auto power off value, when the state carries extra fields.
    pub auto_power_off: Option<AutoPowerOff>,
    /// Whether both earbuds are connected, when the state reports TWS status.
    pub tws_connected: Option<bool>,
    /// The reported case-feature toggles, if the state carries them.
    pub case_features: Option<CaseFeatures>,
    /// The reported earbud spatial-audio controls, if the state carries them.
    pub spatial_audio: Option<SpatialAudio>,
    /// Whether sound leak compensation is on, if the state reports the flag.
    pub sound_leak_compensation: Option<bool>,
    /// The reported case language, if the state carries it.
    pub case_language: Option<CaseLanguage>,
    /// The reported button actions, if the state carries them.
    ///
    /// The block is present whenever the measured layout carries the bytes;
    /// availability is per button, see [`ButtonConfiguration::status`].
    pub buttons: Option<ButtonConfiguration>,
    /// Whether simultaneous connections to two devices are enabled, when the
    /// state reports a recognized flag.
    pub dual_connections: Option<bool>,
    /// The firmware of a device with a single battery, if reported.
    pub firmware_device: Option<FirmwareVersion>,
    /// Left earbud firmware, if reported.
    pub firmware_left: Option<FirmwareVersion>,
    /// Right earbud firmware, if reported.
    pub firmware_right: Option<FirmwareVersion>,
    /// Charging-case firmware, if reported.
    pub firmware_case: Option<FirmwareVersion>,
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

    /// Builds a case-feature write for a device that reports the toggles.
    pub fn case_features_write(self, setting: CaseFeatures) -> Result<[u8; 4], ModelError> {
        if !self.model.capabilities().case_features_write || self.case_features.is_none() {
            return Err(ModelError::InvalidCaseFeaturesWrite);
        }
        Ok(setting.bytes())
    }

    /// Whether the current state admits a live or preset equalizer write.
    ///
    /// The legacy A3954 exposes the curve only while both earbuds are
    /// connected, and it reports no curve otherwise. The same gate rejects the
    /// write before any frame is sent; the machine checks it again against the
    /// fresh state response read just before the write.
    pub fn equalizer_write_available(self) -> bool {
        self.model.capabilities().equalizer_write
            && self.tws_connected != Some(false)
            && self.equalizer.is_some()
    }

    /// The stereo result a fresh response must report after writing `setting`.
    ///
    /// The A3954 writes the requested curve to both channels, so both expected
    /// channels are known. A driver that writes one channel expects only the
    /// first channel; its state reports no second channel.
    pub fn equalizer_write_expected(
        self,
        setting: EqualizerSetting,
    ) -> Result<StereoEqualizer, ModelError> {
        if !self.equalizer_write_available() {
            return Err(ModelError::InvalidEqualizerWrite);
        }
        if self.model == ModelDriver::A3954 {
            Ok(StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            })
        } else {
            Ok(StereoEqualizer {
                left: Some(setting),
                right: None,
            })
        }
    }

    /// Builds a spatial-audio change from a fresh state response and its raw bytes.
    ///
    /// Enabling uses the model's spatial-audio command. Disabling follows the
    /// legacy A3954 state modifier: it resends the current equalizer
    /// configuration (`03 87`), which is the packet the official app uses to
    /// turn spatial audio off. That path keeps both measured curves and the
    /// hear-id fields, including the enable flag, exactly as the state reports
    /// them. It carries no spatial mode, so a mode change cannot be expressed
    /// while disabling and is rejected; the session applies a requested mode
    /// with the enable command first.
    pub fn spatial_audio_write(
        self,
        setting: SpatialAudioWrite,
        raw_state: &[u8],
    ) -> Result<SpatialAudioCommand, ModelError> {
        if !self.model.capabilities().spatial_audio_write {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        let current = self
            .spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioWrite)?;
        if setting.enabled {
            let controls = SpatialAudio {
                enabled: true,
                mode: setting.mode,
                music_mode: current.music_mode,
            };
            return Ok(SpatialAudioCommand {
                command: SPATIAL_AUDIO_COMMAND,
                body: controls.bytes().to_vec(),
                expected: controls,
            });
        }
        if setting.mode != current.mode {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        // The disable resends the state's equalizer configuration, so the state
        // must carry the curve the legacy driver exposes.
        if self.equalizer.is_none() {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        Ok(SpatialAudioCommand {
            command: self.model.equalizer_command(),
            body: self.model.spatial_audio_disable_body(raw_state)?,
            expected: SpatialAudio {
                enabled: false,
                ..current
            },
        })
    }

    /// Builds the `10 81` enable write with an explicit music (tracking) mode.
    ///
    /// The legacy A3954 handler keeps the playback mode and sets the enable
    /// flag when only the tracking control changes, so the request is one
    /// measured spatial-audio write.
    pub fn spatial_audio_enable_with_tracking(
        self,
        tracking: SpatialAudioMusicMode,
    ) -> Result<SpatialAudioCommand, ModelError> {
        if !self.model.capabilities().spatial_audio_write {
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        let current = self
            .spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioWrite)?;
        let controls = SpatialAudio {
            enabled: true,
            mode: current.mode,
            music_mode: tracking,
        };
        Ok(SpatialAudioCommand {
            command: SPATIAL_AUDIO_COMMAND,
            body: controls.bytes().to_vec(),
            expected: controls,
        })
    }

    /// Builds the write that changes the spatial-audio tracking control.
    ///
    /// While spatial audio is on, the tracking byte is part of the measured
    /// `10 81` controls. While it is off, the legacy handler first enables
    /// spatial audio with the requested tracking and then disables it by
    /// resending the equalizer configuration, so this method only accepts a
    /// state that already reports the requested tracking and produces that
    /// disable step. A caller changing the tracking of a disabled device must
    /// send [`Self::spatial_audio_enable_with_tracking`] first.
    pub fn spatial_audio_tracking_write(
        self,
        tracking: SpatialAudioMusicMode,
        raw_state: &[u8],
    ) -> Result<SpatialAudioCommand, ModelError> {
        let current = self
            .spatial_audio
            .ok_or(ModelError::InvalidSpatialAudioWrite)?;
        if current.enabled {
            return self.spatial_audio_enable_with_tracking(tracking);
        }
        if current.music_mode != tracking {
            // The disable path carries no tracking byte, so it cannot express
            // this change; the caller must enable with the requested tracking
            // first.
            return Err(ModelError::InvalidSpatialAudioWrite);
        }
        self.spatial_audio_write(
            SpatialAudioWrite {
                enabled: false,
                mode: current.mode,
            },
            raw_state,
        )
    }

    /// Builds a button action write for the half selected by the fresh TWS status.
    ///
    /// The write replaces the half of the packed action byte that the device
    /// uses in its current TWS state and keeps the neighbouring half, matching
    /// the legacy `ActionStatus::with_current_action_id` modifier. `None`
    /// disables the button by writing [`A3954_DISABLED_ACTION`] to that half.
    pub fn button_write(
        self,
        button: A3954Button,
        action: Option<u8>,
    ) -> Result<ButtonActionWrite, ModelError> {
        if !self.model.capabilities().button_configuration_write {
            return Err(ModelError::InvalidButtonWrite);
        }
        let Some(buttons) = self.buttons else {
            return Err(ModelError::InvalidButtonWrite);
        };
        // The half to change is the one the device uses in its current TWS
        // state; an unknown TWS state cannot select it.
        let Some(connected) = self.tws_connected else {
            return Err(ModelError::InvalidButtonWrite);
        };
        if action.is_some_and(|action| !button.supports_action(action)) {
            return Err(ModelError::InvalidButtonWrite);
        }
        // The write keeps the neighbouring TWS half, so an unrecognized action
        // in this button's byte cannot be preserved; only this button is
        // refused and the rest of the configuration stays writable.
        let status = buttons
            .status(button)
            .ok_or(ModelError::InvalidButtonWrite)?;
        let action = action.unwrap_or(A3954_DISABLED_ACTION);
        let packed = if connected {
            (status.disconnected_action << 4) | action
        } else {
            (action << 4) | status.connected_action
        };
        Ok(ButtonActionWrite {
            body: [button.side(), button.button_id(), packed],
            expected: ButtonActionExpectation {
                button,
                connected,
                action,
            },
        })
    }

    /// The half of `expected`'s button byte reported by this state.
    ///
    /// The expectation names the half the write changed, so a read-back whose
    /// TWS status differs still compares the same half.
    pub fn button_action(self, expected: ButtonActionExpectation) -> Option<u8> {
        let status = self.buttons?.status(expected.button)?;
        Some(if expected.connected {
            status.connected_action
        } else {
            status.disconnected_action
        })
    }

    /// Checks that the model can reset its buttons from a fresh state.
    ///
    /// The reset has no readable post-action value; the session confirms it from
    /// the device acknowledgement.
    pub fn button_reset(self) -> Result<(), ModelError> {
        if !self.model.capabilities().button_reset || self.buttons.is_none() {
            return Err(ModelError::InvalidButtonReset);
        }
        Ok(())
    }

    /// Builds the `0B 84` dual-connections enable write.
    pub fn dual_connections_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().dual_connections_write || self.dual_connections.is_none() {
            return Err(ModelError::InvalidDualConnectionsWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds a sound leak compensation write for a device that reports the flag.
    pub fn sound_leak_compensation_write(self, enabled: bool) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().sound_leak_compensation_write
            || self.sound_leak_compensation.is_none()
        {
            return Err(ModelError::InvalidSoundLeakCompensationWrite);
        }
        Ok([u8::from(enabled)])
    }

    /// Builds a case language write for a device that reports the language.
    pub fn case_language_write(self, language: CaseLanguage) -> Result<[u8; 1], ModelError> {
        if !self.model.capabilities().case_language_write || self.case_language.is_none() {
            return Err(ModelError::InvalidCaseLanguageWrite);
        }
        Ok([language.wire()])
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

/// The two measured equalizer channels of a state response or a write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StereoEqualizer {
    /// The first measured channel.
    pub left: Option<EqualizerSetting>,
    /// The second measured channel.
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
    /// The device does not report writable case-feature toggles.
    #[error("unsupported device case feature write")]
    InvalidCaseFeaturesWrite,
    /// The device does not report writable spatial-audio controls.
    #[error("unsupported device spatial audio write")]
    InvalidSpatialAudioWrite,
    /// The device does not report a writable sound leak compensation flag.
    #[error("unsupported device sound leak compensation write")]
    InvalidSoundLeakCompensationWrite,
    /// The device does not report a writable case language.
    #[error("unsupported device case language write")]
    InvalidCaseLanguageWrite,
    /// The selected action or the reported button state does not match the
    /// measured button write format.
    #[error("unsupported device button write")]
    InvalidButtonWrite,
    /// The device does not report a resettable button configuration.
    #[error("unsupported device button reset")]
    InvalidButtonReset,
    /// The device does not report a writable dual-connections flag.
    #[error("unsupported device dual connections write")]
    InvalidDualConnectionsWrite,
    /// A peer-list page does not follow the measured container layout.
    #[error("invalid device dual connections peer page")]
    InvalidDualConnectionsPage,
    /// The device cannot address the requested peer position.
    #[error("invalid device dual connections peer")]
    InvalidDualConnectionsPeer,
    /// The legacy driver sends the peer action without a response, so the
    /// session has no measured acknowledgement contract to confirm it.
    #[error("unconfirmed device dual connections peer action")]
    UnconfirmedDualConnectionsPeer,
    /// A firmware string does not follow the reported version format.
    #[error("invalid device firmware version")]
    InvalidFirmware,
}

/// Reads both measured A3954 equalizer channels. A channel that starts with the
/// absent marker is unknown; the preset is shared by the two channels.
fn a3954_equalizer_channels(body: &[u8]) -> (Option<EqualizerSetting>, Option<EqualizerSetting>) {
    let Some(preset_id) = a3954_equalizer_preset(body) else {
        return (None, None);
    };
    (
        a3954_equalizer_channel(body, A3954_EQUALIZER_BANDS, preset_id),
        a3954_equalizer_channel(body, A3954_EQUALIZER_BANDS_SECOND, preset_id),
    )
}

fn a3954_equalizer_preset(body: &[u8]) -> Option<u16> {
    let preset_id: [u8; 2] = body.get(A3954_EQUALIZER_PRESET)?.try_into().ok()?;
    Some(u16::from_le_bytes(preset_id))
}

fn a3954_equalizer_channel(
    body: &[u8],
    range: std::ops::Range<usize>,
    preset_id: u16,
) -> Option<EqualizerSetting> {
    let bands: [u8; 10] = body.get(range)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id,
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads the A3954 auto power off value. An unrecognized flag or duration index
/// is not reported as a confirmed value.
fn a3954_auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let [enabled, duration] = body.get(A3954_AUTO_POWER_OFF)?.try_into().ok()?;
    let enabled = a3954_bool(enabled)?;
    (duration < a3028::AUTO_POWER_OFF_DURATION_COUNT).then_some(AutoPowerOff { enabled, duration })
}

/// Reads a byte the legacy parser treats as `true` only at one.
fn a3954_bool(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the twelve A3954 button action bytes.
///
/// Each byte packs the action used while both earbuds are connected into the
/// low nibble and the action used while they are separated into the high
/// nibble. A half that is neither an assignable action of that button nor the
/// disabled sentinel cannot confirm a write, so only that button is reported
/// as unknown: the legacy driver keeps the reason and availability on the
/// setting, and the other buttons stay readable and writable.
fn a3954_buttons(body: &[u8]) -> Option<ButtonConfiguration> {
    let main = body.get(A3954_BUTTONS_MAIN)?;
    let slide = body.get(A3954_BUTTONS_SLIDE)?;
    let mut statuses = [None; A3954_BUTTON_COUNT];
    for (index, button) in A3954_BUTTONS.into_iter().enumerate() {
        let byte = if index < main.len() {
            main[index]
        } else {
            slide[index - main.len()]
        };
        let connected_action = byte & 0x0F;
        let disconnected_action = byte >> 4;
        let known = |action: u8| action == A3954_DISABLED_ACTION || button.supports_action(action);
        statuses[index] =
            (known(connected_action) && known(disconnected_action)).then_some(ButtonStatus {
                connected_action,
                disconnected_action,
            });
    }
    Some(ButtonConfiguration::new(statuses))
}

/// Builds the measured A3954 equalizer write from the current state.
///
/// The write repeats the requested curve on both channels, carries the state's
/// hear-id fields with hear-id disabled so the curve takes effect, and ends with
/// the active curve interleaved with zeroes. Both earbuds must be connected for
/// the legacy driver to expose the curve, so a state that reports only one
/// earbud rejects the write before transmission.
fn a3954_equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if state.len() < A3954_STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if state[A3954_TWS_CONNECTED] != 1 {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let bands = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(A3954_EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    // The favorite music genre precedes the curve on the write.
    body.extend_from_slice(&state[A3954_HEAR_ID_GENRE]);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&[0, 0]);
    // The measured write disables hear id so the requested curve is in effect.
    body.push(0);
    body.extend_from_slice(&state[A3954_HEAR_ID_VOLUME]);
    body.extend_from_slice(&state[A3954_HEAR_ID_TIME]);
    body.push(state[A3954_HEAR_ID_TYPE]);
    body.extend_from_slice(&state[A3954_HEAR_ID_CUSTOM]);
    // The active curve repeats as interleaved gain/zero pairs after the hear-id fields.
    for _ in 0..2 {
        for band in bands {
            body.push(band);
            body.push(0);
        }
    }
    body.extend_from_slice(&[0, 0]);
    debug_assert_eq!(body.len(), A3954_EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

/// Builds the measured A3954 spatial-audio disable body from the current state.
///
/// The legacy `handle_spatial_audio` turns spatial audio off by resending the
/// current equalizer configuration unchanged (`03 87`): the state's preset and
/// genre, both measured channel curves (an absent channel stays `FF`), the
/// hear-id block with its enable flag, and the curve the enabled hear id makes
/// effective interleaved with zeroes. The common equalizer writer cannot be
/// used because it disables hear id and duplicates the requested curve.
fn a3954_spatial_audio_disable_body(state: &[u8]) -> Result<Vec<u8>, ModelError> {
    if state.len() < A3954_STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    // The legacy decoder reads the flag as `byte == 1` and normalizes an
    // unrecognized hear-id type to its default.
    let hear_id_enabled = state[A3954_HEAR_ID_ENABLED] == 1;
    let hear_id_type = match state[A3954_HEAR_ID_TYPE] {
        0 | A3954_HEAR_ID_TYPE_CUSTOM | 2 => state[A3954_HEAR_ID_TYPE],
        _ => 0,
    };
    let active: &[u8] = if hear_id_enabled {
        if hear_id_type == A3954_HEAR_ID_TYPE_CUSTOM {
            &state[A3954_HEAR_ID_CUSTOM]
        } else {
            &state[A3954_HEAR_ID_VOLUME]
        }
    } else {
        &state[A3954_EQUALIZER_BANDS.start..A3954_EQUALIZER_BANDS_SECOND.end]
    };
    let mut body = Vec::with_capacity(A3954_EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&state[A3954_EQUALIZER_PRESET]);
    body.extend_from_slice(&state[A3954_HEAR_ID_GENRE]);
    body.extend_from_slice(&state[A3954_EQUALIZER_BANDS]);
    body.extend_from_slice(&state[A3954_EQUALIZER_BANDS_SECOND]);
    body.extend_from_slice(&[0, 0]);
    body.push(u8::from(hear_id_enabled));
    body.extend_from_slice(&state[A3954_HEAR_ID_VOLUME]);
    body.extend_from_slice(&state[A3954_HEAR_ID_TIME]);
    body.push(hear_id_type);
    body.extend_from_slice(&state[A3954_HEAR_ID_CUSTOM]);
    for byte in active {
        body.push(*byte);
        body.push(0);
    }
    body.extend_from_slice(&[0, 0]);
    debug_assert_eq!(body.len(), A3954_EQUALIZER_WRITE_LENGTH);
    Ok(body)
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

    /// The state body of a complete inbound fixture frame.
    fn fixture_body(fixture: &[u8]) -> &[u8] {
        &fixture[9..fixture.len() - 1]
    }

    #[test]
    fn reads_the_measured_a3954_capture() {
        let state = ModelDriver::A3954
            .decode_state(fixture_body(include_bytes!(
                "../../../data/a3954-pilot-state.bin"
            )))
            .expect("captured A3954 state");
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(state.battery.left, Some(96));
        assert_eq!(state.battery.right, Some(98));
        assert_eq!(state.battery.case, Some(100));
        assert_eq!(
            state.firmware_left.map(|version| version.to_string()),
            Some("04.29".to_owned())
        );
        assert_eq!(
            state.firmware_right.map(|version| version.to_string()),
            Some("04.29".to_owned())
        );
        assert_eq!(
            state.firmware_case.map(|version| version.to_string()),
            Some("01.58".to_owned())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [18, 8, 0, 0, 0, 0, 0, 0, 0, 0],
            })
        );
        // The measured capture reports only the first channel; the write
        // duplicates the curve, and the read-back of a write must carry both.
        assert_eq!(state.equalizer_left, state.equalizer);
        assert_eq!(state.equalizer_right, None);
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        assert_eq!(
            state.case_features,
            Some(CaseFeatures {
                atmospheric: false,
                remote_camera: false,
                find_device: true,
                case_spatial_audio: false,
            })
        );
        assert_eq!(
            state.spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );
        assert_eq!(state.sound_leak_compensation, Some(false));
        assert_eq!(state.case_language, Some(CaseLanguage::English));
    }

    #[test]
    fn reads_the_legacy_a3954_reference_state() {
        let state = ModelDriver::A3954
            .decode_state(fixture_body(include_bytes!(
                "../../../data/a3954-legacy-state.bin"
            )))
            .expect("legacy reference state");
        assert_eq!(state.battery.left, Some(99));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, Some(100));
        assert_eq!(state.sound_mode, Some(SoundMode::Normal));
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            })
        );
        assert_eq!(state.equalizer_left, state.equalizer);
        assert_eq!(state.equalizer_right, None);
        assert!(state.equalizer_write_available());
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 0,
            })
        );
        assert_eq!(state.case_features, Some(CaseFeatures::default()));
        assert_eq!(state.sound_leak_compensation, Some(false));
        assert_eq!(state.case_language, Some(CaseLanguage::English));
    }

    #[test]
    fn a3954_equalizer_write_matches_the_legacy_reference_frame() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
        };
        let write = ModelDriver::A3954
            .equalizer_write_body(curve, body)
            .expect("legacy equalizer write");
        let expected: [u8; 114] = [
            0xfe, 0xfe, 0x00, 0x00, 0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78,
            0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78, 0x00, 0x00, 0x00, 0x91,
            0x93, 0x8b, 0x8d, 0x7a, 0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x8d, 0x7a,
            0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x91, 0x93, 0x8b, 0x82,
            0x7a, 0x85, 0x85, 0x72, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x82, 0x7a, 0x85, 0x85, 0x72,
            0x3c, 0x3c, 0xb4, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00,
            0x78, 0x00, 0x3c, 0x00, 0x78, 0x00, 0x78, 0x00, 0xb4, 0x00, 0x78, 0x00, 0x78, 0x00,
            0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x78, 0x00, 0x3c, 0x00, 0x78, 0x00, 0x78, 0x00,
            0x00, 0x00,
        ];
        assert_eq!(write, expected);
    }

    #[test]
    fn a3954_equalizer_requires_both_earbuds() {
        let mut body = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin")).to_vec();
        body[1] = 0;
        let state = ModelDriver::A3954
            .decode_state(&body)
            .expect("one-earbud state");
        assert_eq!(state.tws_connected, Some(false));
        assert_eq!(state.equalizer, None);
        assert_eq!(state.equalizer_left, None);
        assert_eq!(state.equalizer_right, None);
        assert!(!state.equalizer_write_available());
        assert_eq!(
            state.equalizer_write_expected(EqualizerSetting {
                preset_id: 0xfefe,
                volume_adjustments: [0; 10],
            }),
            Err(ModelError::InvalidEqualizerWrite)
        );
        assert_eq!(
            ModelDriver::A3954.equalizer_write_body(
                EqualizerSetting {
                    preset_id: 0xfefe,
                    volume_adjustments: [0; 10],
                },
                &body,
            ),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    #[test]
    fn a3954_equalizer_write_expects_both_channels() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let curve = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, 0, 0, 0, 0, 0, 0, -60, 0, 0],
        };
        assert_eq!(
            state.equalizer_write_expected(curve),
            Ok(StereoEqualizer {
                left: Some(curve),
                right: Some(curve),
            })
        );
    }

    #[test]
    fn a3954_writes_use_the_legacy_wire_formats() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        assert_eq!(
            state
                .case_features_write(CaseFeatures {
                    case_spatial_audio: true,
                    ..CaseFeatures::default()
                })
                .expect("case feature write"),
            [0x00, 0x00, 0x00, 0x01]
        );
        assert_eq!(
            state
                .spatial_audio_write(
                    SpatialAudioWrite {
                        enabled: true,
                        mode: SpatialAudioMode::Music,
                    },
                    body,
                )
                .expect("spatial audio enable"),
            SpatialAudioCommand {
                command: SPATIAL_AUDIO_COMMAND,
                body: vec![0x01, 0x01, 0x00],
                expected: SpatialAudio {
                    enabled: true,
                    mode: SpatialAudioMode::Music,
                    music_mode: SpatialAudioMusicMode::Fixed,
                },
            }
        );
        assert_eq!(
            state
                .sound_leak_compensation_write(true)
                .expect("sound leak compensation write"),
            [0x01]
        );
        assert_eq!(
            state
                .case_language_write(CaseLanguage::Chinese)
                .expect("case language write"),
            [0x02]
        );
        let enabled = state
            .auto_power_off_write(AutoPowerOffSetting::Enabled(3))
            .expect("auto power off write");
        assert_eq!(enabled.body(), [0x01, 0x03]);
        assert_eq!(
            enabled.expected(),
            AutoPowerOff {
                enabled: true,
                duration: 3,
            }
        );
        let disabled = state
            .auto_power_off_write(AutoPowerOffSetting::Disabled)
            .expect("auto power off disable");
        assert_eq!(disabled.body(), [0x00, 0x00]);
        assert_eq!(
            disabled.expected(),
            AutoPowerOff {
                enabled: false,
                duration: 0,
            }
        );
    }

    #[test]
    fn a3954_disabling_spatial_audio_resends_the_hear_id_and_both_curves() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let write = state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                },
                body,
            )
            .expect("legacy spatial audio disable");
        assert_eq!(write.command, EQUALIZER_COMMAND);
        assert_eq!(
            write.expected,
            SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            }
        );
        // Independent re-derivation of the legacy `set_equalizer_configuration`
        // call in `handle_spatial_audio`: the state's preset and genre, both
        // measured channel curves (an absent channel stays `FF`), the hear-id
        // block with its enable flag, and the effective curve of the enabled
        // hear id interleaved with zeroes.
        let expected: [u8; 114] = [
            0xfe, 0xfe, 0x00, 0x00, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78,
            0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x00, 0x00, 0x01, 0x91,
            0x93, 0x8b, 0x8d, 0x7a, 0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x8d, 0x7a,
            0x6f, 0x69, 0x64, 0x3c, 0x3c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x91, 0x93, 0x8b, 0x82,
            0x7a, 0x85, 0x85, 0x72, 0x3c, 0x3c, 0x91, 0x93, 0x8b, 0x82, 0x7a, 0x85, 0x85, 0x72,
            0x3c, 0x3c, 0x91, 0x00, 0x93, 0x00, 0x8b, 0x00, 0x82, 0x00, 0x7a, 0x00, 0x85, 0x00,
            0x85, 0x00, 0x72, 0x00, 0x3c, 0x00, 0x3c, 0x00, 0x91, 0x00, 0x93, 0x00, 0x8b, 0x00,
            0x82, 0x00, 0x7a, 0x00, 0x85, 0x00, 0x85, 0x00, 0x72, 0x00, 0x3c, 0x00, 0x3c, 0x00,
            0x00, 0x00,
        ];
        assert_eq!(write.body, expected);
    }

    #[test]
    fn a3954_disabling_spatial_audio_keeps_hear_id_and_different_curves() {
        let reference = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let mut body = reference.to_vec();
        let left = [0xb4, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x3c, 0x78, 0x78];
        let right = [0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0x78, 0xb4];
        body[A3954_EQUALIZER_BANDS].copy_from_slice(&left);
        body[A3954_EQUALIZER_BANDS_SECOND].copy_from_slice(&right);
        // Hear id enabled with its custom curve: the legacy resend keeps the
        // flag and both curves and makes the custom curve effective.
        assert_eq!(body[A3954_HEAR_ID_ENABLED], 1);
        assert_eq!(body[92], 1);
        let state = ModelDriver::A3954
            .decode_state(&body)
            .expect("hear-id-enabled state");
        let write = state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                },
                &body,
            )
            .expect("legacy spatial audio disable");
        assert_eq!(write.body.len(), 114);
        // The write's 26-byte prefix carries the preset, the genre, both
        // channel curves and two unknown bytes; the hear-id block then follows
        // as flag, volume, time, type and custom curve before the effective
        // curve interleaved with zeroes.
        assert_eq!(&write.body[4..14], &left);
        assert_eq!(&write.body[14..24], &right);
        assert_eq!(
            write.body[A3954_EQUALIZER_WRITE_HEAR_ID_ENABLED],
            body[A3954_HEAR_ID_ENABLED]
        );
        assert_eq!(&write.body[27..47], &body[A3954_HEAR_ID_VOLUME]);
        assert_eq!(&write.body[47..51], &body[A3954_HEAR_ID_TIME]);
        assert_eq!(write.body[51], body[A3954_HEAR_ID_TYPE]);
        assert_eq!(&write.body[52..72], &body[A3954_HEAR_ID_CUSTOM]);
        // The effective curve is the enabled custom hear-id curve, not one of
        // the two equalizer channels.
        let mut active = Vec::new();
        for byte in &body[A3954_HEAR_ID_CUSTOM] {
            active.push(*byte);
            active.push(0);
        }
        assert_eq!(&write.body[72..112], active.as_slice());
        assert_eq!(&write.body[112..], &[0, 0]);
        // The common equalizer writer resets the hear-id flag and copies one
        // curve to both channels, so it cannot produce this frame.
        assert_ne!(
            write.body,
            ModelDriver::A3954
                .equalizer_write_body(state.equalizer.expect("first curve"), &body)
                .expect("common equalizer writer")
        );
    }

    #[test]
    fn a3954_spatial_audio_disable_cannot_encode_a_mode_change() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        // The disable path resends the equalizer, which carries no spatial
        // mode; the session applies a requested mode with the enable command
        // before disabling.
        assert_eq!(
            state.spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Gaming,
                },
                body,
            ),
            Err(ModelError::InvalidSpatialAudioWrite)
        );
    }

    #[test]
    fn a3954_legacy_reference_fixture_masks_both_serials() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        // `core/data/README.md` documents the masking: the device serial is
        // sixteen ASCII zeroes and the case serial is six zero bytes.
        assert_eq!(&body[16..32], &[b'0'; 16]);
        assert_eq!(&body[38..44], &[0u8; 6]);
        assert_eq!(
            ModelDriver::A3954
                .decode_confirmed_state(body)
                .map(|state| state.model),
            Some(ModelDriver::A3954)
        );
    }

    #[test]
    fn a3954_unknown_fields_are_not_reported_as_confirmed() {
        let captured = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        let decode = |offset: usize, value: u8| {
            let mut body = captured.to_vec();
            body[offset] = value;
            ModelDriver::A3954
                .decode_state(&body)
                .expect("measured layout with one changed field")
        };

        assert_eq!(decode(A3954_CASE_FEATURES.start, 2).case_features, None);
        assert_eq!(decode(A3954_SPATIAL_AUDIO.start, 2).spatial_audio, None);
        assert_eq!(decode(A3954_SPATIAL_AUDIO.start + 2, 4).spatial_audio, None);
        // Zero is the captured encoding of the fixed mode while spatial audio
        // is off; any other unrecognized music byte is unknown.
        assert_eq!(
            decode(A3954_SPATIAL_AUDIO.start + 1, 0).spatial_audio,
            Some(SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::Fixed,
            })
        );
        assert_eq!(decode(A3954_SPATIAL_AUDIO.start + 1, 3).spatial_audio, None);
        assert_eq!(
            decode(A3954_SOUND_LEAK_COMPENSATION, 2).sound_leak_compensation,
            None
        );
        assert_eq!(decode(A3954_CASE_LANGUAGE, 3).case_language, None);
        assert_eq!(
            decode(A3954_AUTO_POWER_OFF.start + 1, 4).auto_power_off,
            None
        );
        assert_eq!(decode(A3954_DUAL_CONNECTIONS, 2).dual_connections, None);
    }

    /// The legacy reference state reports the measured action bytes
    /// `66 66 32 33 FF FF 44 44` and `00 00 11 11` with the TwsLowBits layout:
    /// the low nibble is the action while both earbuds are connected and the
    /// high nibble the action while they are separated.
    #[test]
    fn a3954_button_actions_are_read_from_the_measured_state() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let buttons = state.buttons.expect("measured button configuration");
        let expected = [
            (
                A3954Button::LeftSinglePress,
                ButtonStatus {
                    connected_action: 6,
                    disconnected_action: 6,
                },
            ),
            (
                A3954Button::RightSinglePress,
                ButtonStatus {
                    connected_action: 6,
                    disconnected_action: 6,
                },
            ),
            (
                A3954Button::LeftDoublePress,
                ButtonStatus {
                    connected_action: 2,
                    disconnected_action: 3,
                },
            ),
            (
                A3954Button::RightDoublePress,
                ButtonStatus {
                    connected_action: 3,
                    disconnected_action: 3,
                },
            ),
            (
                A3954Button::LeftTriplePress,
                ButtonStatus {
                    connected_action: 0x0F,
                    disconnected_action: 0x0F,
                },
            ),
            (
                A3954Button::RightTriplePress,
                ButtonStatus {
                    connected_action: 0x0F,
                    disconnected_action: 0x0F,
                },
            ),
            (
                A3954Button::LeftLongPress,
                ButtonStatus {
                    connected_action: 4,
                    disconnected_action: 4,
                },
            ),
            (
                A3954Button::RightLongPress,
                ButtonStatus {
                    connected_action: 4,
                    disconnected_action: 4,
                },
            ),
            (
                A3954Button::LeftSlideUp,
                ButtonStatus {
                    connected_action: 0,
                    disconnected_action: 0,
                },
            ),
            (
                A3954Button::RightSlideUp,
                ButtonStatus {
                    connected_action: 0,
                    disconnected_action: 0,
                },
            ),
            (
                A3954Button::LeftSlideDown,
                ButtonStatus {
                    connected_action: 1,
                    disconnected_action: 1,
                },
            ),
            (
                A3954Button::RightSlideDown,
                ButtonStatus {
                    connected_action: 1,
                    disconnected_action: 1,
                },
            ),
        ];
        for (button, status) in expected {
            assert_eq!(buttons.status(button), Some(status), "{}", button.code());
        }
        assert!(state.model.capabilities().button_configuration_write);
        assert!(state.model.capabilities().button_reset);
    }

    /// The legacy `SetButtonConfiguration` body is `[side, button_id,
    /// packed_action]` with the ids from the A3954 registration.
    #[test]
    fn a3954_button_write_uses_the_legacy_side_and_button_ids() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let cases = [
            (A3954Button::LeftSinglePress, [0, 2, 0x66]),
            (A3954Button::RightSinglePress, [1, 2, 0x66]),
            (A3954Button::LeftDoublePress, [0, 0, 0x32]),
            (A3954Button::RightDoublePress, [1, 0, 0x33]),
            (A3954Button::LeftTriplePress, [0, 5, 0xff]),
            (A3954Button::RightTriplePress, [1, 5, 0xff]),
            (A3954Button::LeftLongPress, [0, 1, 0x44]),
            (A3954Button::RightLongPress, [1, 1, 0x44]),
            (A3954Button::LeftSlideUp, [0, 6, 0x00]),
            (A3954Button::RightSlideUp, [1, 6, 0x00]),
            (A3954Button::LeftSlideDown, [0, 7, 0x11]),
            (A3954Button::RightSlideDown, [1, 7, 0x11]),
        ];
        for (button, expected) in cases {
            // The write selects the half the connected TWS status uses and
            // keeps the neighbouring half.
            let action = *button.actions().first().expect("legacy action table");
            let current = state
                .button_write(button, Some(action))
                .expect("measured layout");
            assert_eq!(current.body()[0..2], expected[0..2], "{}", button.code());
            assert_eq!(
                current.body()[2],
                (expected[2] & 0xF0) | action,
                "{}",
                button.code()
            );
            assert_eq!(current.expected().button(), button);
            assert!(current.expected().connected());
            // Disabling sets the selected half to the disabled sentinel.
            let disabled = state.button_write(button, None).expect("measured layout");
            assert_eq!(disabled.body()[0..2], expected[0..2]);
            assert_eq!(disabled.body()[2], (expected[2] & 0xF0) | 0x0F);
            assert_eq!(disabled.expected().action(), A3954_DISABLED_ACTION);
        }
        assert_eq!(
            state.button_write(A3954Button::LeftSinglePress, Some(A3954_DISABLED_ACTION)),
            Err(ModelError::InvalidButtonWrite)
        );
    }

    /// The write replaces the half selected by the fresh TWS status and keeps
    /// the neighbouring half, matching `ActionStatus::with_current_action_id`.
    #[test]
    fn a3954_button_write_keeps_the_neighbouring_tws_half() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let connected = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        // The measured left double press entry is `32`: connected 2, separated 3.
        let button = A3954Button::LeftDoublePress;
        assert_eq!(
            connected
                .button_write(button, Some(0))
                .expect("measured layout")
                .body(),
            [0, 0, 0x30]
        );
        assert_eq!(
            connected
                .button_write(button, None)
                .expect("measured layout")
                .body(),
            [0, 0, 0x3f]
        );

        let mut split_body = body.to_vec();
        split_body[1] = 0;
        let split = ModelDriver::A3954
            .decode_state(&split_body)
            .expect("one-earbud state");
        assert_eq!(
            split
                .button_write(button, Some(1))
                .expect("measured layout")
                .body(),
            [0, 0, 0x12]
        );
        assert_eq!(
            split
                .button_write(button, None)
                .expect("measured layout")
                .body(),
            [0, 0, 0xf2]
        );
    }

    /// The expectation records the half the write changed, so a read-back whose
    /// TWS status differs still compares that half.
    #[test]
    fn a3954_button_write_expectation_follows_the_write_time_tws_status() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let connected = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        let expected = connected
            .button_write(A3954Button::LeftSinglePress, Some(2))
            .expect("measured layout")
            .expected();
        assert!(expected.connected());
        assert_eq!(expected.action(), 2);
        assert_eq!(connected.button_action(expected), Some(6));

        // The device ignored the write and the earbuds separated: only the
        // separated half carries the requested action (`2F`).
        let mut ignored_body = body.to_vec();
        ignored_body[1] = 0;
        ignored_body[A3954_BUTTONS_MAIN.start] = 0x2f;
        let ignored = ModelDriver::A3954
            .decode_state(&ignored_body)
            .expect("measured layout");
        assert_eq!(ignored.button_action(expected), Some(A3954_DISABLED_ACTION));
        assert_ne!(ignored.button_action(expected), Some(expected.action()));

        // The changed half reports the action although the TWS status changed.
        let mut applied_body = body.to_vec();
        applied_body[1] = 0;
        applied_body[A3954_BUTTONS_MAIN.start] = 0x62;
        let applied = ModelDriver::A3954
            .decode_state(&applied_body)
            .expect("measured layout");
        assert_eq!(applied.button_action(expected), Some(2));
    }

    #[test]
    fn a3954_button_actions_are_limited_to_the_legacy_assignments() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        for button in A3954_BUTTONS {
            for action in button.actions() {
                assert!(
                    state.button_write(button, Some(*action)).is_ok(),
                    "{} action {action}",
                    button.code()
                );
            }
            for action in [7, 8, 9, 0x0e, A3954_DISABLED_ACTION, 0x10, 0xff] {
                if button.supports_action(action) {
                    continue;
                }
                assert_eq!(
                    state.button_write(button, Some(action)),
                    Err(ModelError::InvalidButtonWrite),
                    "{} action {action:#04x}",
                    button.code()
                );
            }
        }
        assert!(A3954Button::LeftSlideUp.supports_action(0));
        assert!(!A3954Button::LeftSlideUp.supports_action(1));
        assert!(A3954Button::RightSlideDown.supports_action(1));
        assert!(!A3954Button::RightSlideDown.supports_action(0));
    }

    /// An unrecognized action id makes only its own button unavailable: the
    /// legacy driver keeps the reason and availability on the setting, and the
    /// rest of the configuration stays readable and writable.
    #[test]
    fn a3954_unknown_button_action_is_unavailable_per_button() {
        let captured = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        for (offset, value, unknown, action) in [
            (
                A3954_BUTTONS_MAIN.start,
                0x09,
                A3954Button::LeftSinglePress,
                2,
            ),
            (
                A3954_BUTTONS_MAIN.start + 3,
                0x90,
                A3954Button::RightDoublePress,
                2,
            ),
            (A3954_BUTTONS_SLIDE.start, 0x22, A3954Button::LeftSlideUp, 0),
        ] {
            let mut body = captured.to_vec();
            body[offset] = value;
            let state = ModelDriver::A3954
                .decode_state(&body)
                .expect("measured layout with one changed field");
            let buttons = state
                .buttons
                .expect("the state still carries the button configuration");
            assert_eq!(buttons.status(unknown), None, "offset {offset}");
            assert!(
                buttons.status(A3954Button::LeftLongPress).is_some(),
                "offset {offset}: the other buttons stay readable"
            );
            assert_eq!(
                state.button_write(unknown, Some(action)),
                Err(ModelError::InvalidButtonWrite),
                "offset {offset}: the unknown button cannot preserve its other half"
            );
            let write = state
                .button_write(A3954Button::LeftLongPress, Some(4))
                .expect("the other buttons stay writable");
            assert_eq!(write.expected().button(), A3954Button::LeftLongPress);
            assert_eq!(
                state.button_action(write.expected()),
                Some(4),
                "offset {offset}: the other buttons stay readable for a read-back"
            );
            // The reset action addresses the whole measured block, which is
            // still present, so one unknown button does not disable it.
            assert_eq!(state.button_reset(), Ok(()));
        }
    }

    #[test]
    fn a3954_button_reset_and_dual_connections_require_the_model() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        assert_eq!(state.button_reset(), Ok(()));
        assert_eq!(state.dual_connections, Some(false));
        assert_eq!(
            state.dual_connections_write(true).expect("measured layout"),
            [1]
        );
        assert_eq!(
            state
                .dual_connections_write(false)
                .expect("measured layout"),
            [0]
        );
        assert!(state.model.capabilities().dual_connections_write);
        assert!(state.model.capabilities().dual_connections_peer_read);
        assert!(state.model.capabilities().dual_connections_peer_forget);

        let mut unknown_flag = body.to_vec();
        unknown_flag[A3954_DUAL_CONNECTIONS] = 2;
        let unknown = ModelDriver::A3954
            .decode_state(&unknown_flag)
            .expect("measured layout");
        assert_eq!(unknown.dual_connections, None);
        assert_eq!(
            unknown.dual_connections_write(true),
            Err(ModelError::InvalidDualConnectionsWrite)
        );

        let a3949 = include_bytes!("../../../data/a3949-pilot-state.bin");
        let a3949_body = fixture_body(a3949);
        let a3949_state = ModelDriver::A3949
            .decode_state(a3949_body)
            .expect("measured A3949 state");
        assert_eq!(
            a3949_state.button_reset(),
            Err(ModelError::InvalidButtonReset)
        );
        assert_eq!(
            a3949_state.dual_connections_write(true),
            Err(ModelError::InvalidDualConnectionsWrite)
        );
        assert_eq!(
            ModelDriver::A3949.decode_dual_connections_page(&[1, 1]),
            Err(ModelError::InvalidDualConnectionsPage)
        );
    }

    /// Enabling spatial audio writes the measured `10 81` controls: enable,
    /// tracking and playback mode. A tracking change while spatial audio is on
    /// is exactly that one write.
    #[test]
    fn a3954_tracking_write_uses_the_measured_spatial_audio_command() {
        let mut body =
            fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin")).to_vec();
        body[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x01, 0x02]);
        let state = ModelDriver::A3954
            .decode_state(&body)
            .expect("spatial-audio-enabled state");
        let write = state
            .spatial_audio_tracking_write(SpatialAudioMusicMode::HeadTracking, &body)
            .expect("tracking change");
        assert_eq!(write.command, SPATIAL_AUDIO_COMMAND);
        assert_eq!(write.body, vec![0x01, 0x02, 0x02]);
        assert_eq!(
            write.expected,
            SpatialAudio {
                enabled: true,
                mode: SpatialAudioMode::Movie,
                music_mode: SpatialAudioMusicMode::HeadTracking,
            }
        );
        // The explicit enable step carries the same measured frame.
        assert_eq!(
            state
                .spatial_audio_enable_with_tracking(SpatialAudioMusicMode::HeadTracking)
                .expect("enable step"),
            write
        );
    }

    /// While spatial audio is off the legacy handler first enables it with the
    /// requested tracking and then disables it by resending the equalizer. The
    /// disable resend carries no tracking byte, so the model refuses to express
    /// a tracking change from that state on its own.
    #[test]
    fn a3954_tracking_change_while_disabled_needs_the_enable_step() {
        let body = fixture_body(include_bytes!("../../../data/a3954-legacy-state.bin"));
        let state = ModelDriver::A3954
            .decode_state(body)
            .expect("legacy reference state");
        assert_eq!(
            state.spatial_audio_tracking_write(SpatialAudioMusicMode::HeadTracking, body),
            Err(ModelError::InvalidSpatialAudioWrite)
        );
        let enable = state
            .spatial_audio_enable_with_tracking(SpatialAudioMusicMode::HeadTracking)
            .expect("enable step");
        assert_eq!(enable.command, SPATIAL_AUDIO_COMMAND);
        assert_eq!(enable.body, vec![0x01, 0x02, 0x00]);
        assert_eq!(
            enable.expected,
            SpatialAudio {
                enabled: true,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::HeadTracking,
            }
        );

        // Once the enable step is confirmed, the tracking write is that single
        // measured command; the session then disables spatial audio again by
        // resending the equalizer configuration.
        let mut enabled = body.to_vec();
        enabled[A3954_SPATIAL_AUDIO].copy_from_slice(&[0x01, 0x02, 0x00]);
        let enabled_state = ModelDriver::A3954
            .decode_state(&enabled)
            .expect("head-tracking state");
        assert_eq!(
            enabled_state
                .spatial_audio_tracking_write(SpatialAudioMusicMode::HeadTracking, &enabled)
                .expect("tracking already applied"),
            enable
        );
        // The disable step of the composite transition is the ordinary spatial
        // audio disable, which keeps the tracking reported by the fresh state.
        let disable = enabled_state
            .spatial_audio_write(
                SpatialAudioWrite {
                    enabled: false,
                    mode: SpatialAudioMode::Music,
                },
                &enabled,
            )
            .expect("disable step");
        assert_eq!(disable.command, EQUALIZER_COMMAND);
        assert_eq!(
            disable.expected,
            SpatialAudio {
                enabled: false,
                mode: SpatialAudioMode::Music,
                music_mode: SpatialAudioMusicMode::HeadTracking,
            }
        );
    }

    #[test]
    fn a3954_unknown_tracking_byte_is_not_reported_as_confirmed() {
        let captured = fixture_body(include_bytes!("../../../data/a3954-pilot-state.bin"));
        for value in [3, 4] {
            let mut body = captured.to_vec();
            body[A3954_SPATIAL_AUDIO.start + 1] = value;
            let state = ModelDriver::A3954
                .decode_state(&body)
                .expect("measured layout with one changed field");
            assert_eq!(state.spatial_audio, None);
            assert_eq!(
                state.spatial_audio_tracking_write(SpatialAudioMusicMode::Fixed, &body),
                Err(ModelError::InvalidSpatialAudioWrite)
            );
            assert_eq!(
                state.spatial_audio_enable_with_tracking(SpatialAudioMusicMode::Fixed),
                Err(ModelError::InvalidSpatialAudioWrite)
            );
        }
    }
}
