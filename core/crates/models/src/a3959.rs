use crate::{
    AutoPowerOff, BatteryLevels, DeviceState, EQUALIZER_BANDS, EqualizerSetting, FamilyButton,
    FamilyButtonConfiguration, FamilyButtonStatus, FirmwareVersion, ModelDriver, ModelError,
    RedactedSerial, SettingsSnapshot, SoundMode, SoundModeControls, battery_percent, drc,
};

/// Body bytes documented by the A3959 state parser, including its trailing
/// padding.
pub const STATE_LENGTH: usize = 91;
/// Body offsets of the equalizer preset id in the measured layout.
pub const A3959_EQUALIZER_PRESET: std::ops::Range<usize> = 32..34;
/// Body offsets of the ten equalizer band gains in the measured layout.
pub const A3959_EQUALIZER_BANDS: std::ops::Range<usize> = 34..44;
/// Body offsets of the seven sound-mode bytes in the measured layout.
pub const A3959_SOUND_MODE_FIELDS: std::ops::Range<usize> = 64..71;
/// Body offsets of the two auto power off bytes in the measured layout.
pub const A3959_AUTO_POWER_OFF: std::ops::Range<usize> = 75..77;
/// Body offset of the gaming-mode flag in the measured layout.
pub const A3959_GAMING_MODE: usize = 78;
/// Body offsets of the eight button entries in the measured layout.
pub const A3959_BUTTONS: std::ops::Range<usize> = 55..63;
/// Body offset of the touch-tone flag in the measured layout.
pub const A3959_TOUCH_TONE: usize = 72;

/// Parse order of the button entries in the measured state.
const BUTTON_ORDER: [FamilyButton; 8] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
];

/// Number of entries in the family's ten-minute-step auto power off table.
pub const AUTO_POWER_OFF_DURATION_COUNT: u8 = 4;

/// The gaming-mode flag exists only on devices with both firmware versions at
/// or above `01.60`.
const GAMING_MODE_MIN_FIRMWARE: (u8, u8) = (1, 60);

/// Body offset of the TWS-connected flag shared by the family's state layout.
const TWS_CONNECTED: usize = 1;
const SOUND_MODE: usize = A3959_SOUND_MODE_FIELDS.start;
const MANUAL_ADAPTIVE: usize = 65;
const NOISE_CANCELING_MODE: usize = 67;
const WIND_NOISE: usize = 68;
const ADAPTIVE_SENSITIVITY: usize = 69;
const MULTI_SCENE: usize = 70;
const AUTO_POWER_OFF_ENABLED: usize = A3959_AUTO_POWER_OFF.start;
const AUTO_POWER_OFF_DURATION: usize = A3959_AUTO_POWER_OFF.start + 1;
const SERIAL: std::ops::Range<usize> = 16..32;
const FIRMWARE_LEFT: std::ops::Range<usize> = 6..11;
const FIRMWARE_RIGHT: std::ops::Range<usize> = 11..16;
const BATTERY_LEFT: usize = 2;
const BATTERY_RIGHT: usize = 3;
const BATTERY_SCALE: u8 = 10;
/// Length of the DRC equalizer write body.
const EQUALIZER_WRITE_LENGTH: usize = 2 + EQUALIZER_BANDS * 2;

/// The legacy noise-canceling automation mode of the A3959.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A3959NoiseCancelingMode {
    /// Manual strength selected by [`A3959SoundModeSetting::ManualNoiseCanceling`].
    Manual,
    /// Adaptive strength selected by the device.
    Adaptive,
    /// Multi-scene scenario selected by [`A3959SoundModeSetting::MultiScene`].
    MultiScene,
}

impl A3959NoiseCancelingMode {
    /// The wire byte of the mode.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Manual => 0,
            Self::Adaptive => 1,
            Self::MultiScene => 2,
        }
    }

    /// The stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Manual => "Manual",
            Self::Adaptive => "Adaptive",
            Self::MultiScene => "MultiScene",
        }
    }
}

/// One scenario of the legacy multi-scene noise canceling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A3959MultiScene {
    /// Transportation.
    Transportation,
    /// Outdoor.
    Outdoor,
    /// Indoor.
    Indoor,
}

impl A3959MultiScene {
    /// The wire byte of the scenario.
    pub const fn wire(self) -> u8 {
        match self {
            Self::Transportation => 0,
            Self::Outdoor => 1,
            Self::Indoor => 2,
        }
    }

    /// The stable CLI identifier.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Transportation => "Transportation",
            Self::Outdoor => "Outdoor",
            Self::Indoor => "Indoor",
        }
    }
}

/// One single-command sound-mode sub-field of the A3959.
///
/// The legacy driver changes these fields through the ordered sound-mode
/// migration. A field whose migration requirement is already met by the fresh
/// state is one `06 81` write; a field that needs a parent change first is
/// refused with [`crate::ModelError::AncSubmodeMigration`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum A3959SoundModeSetting {
    /// The noise-canceling automation mode.
    NoiseCanceling(A3959NoiseCancelingMode),
    /// The manual noise-canceling strength (1-5).
    ManualNoiseCanceling(u8),
    /// The adaptive noise-canceling sensitivity level (0-10).
    AdaptiveSensitivity(u8),
    /// The wind-noise suppression flag.
    WindNoiseSuppression(bool),
    /// The multi-scene scenario.
    MultiScene(A3959MultiScene),
}

impl A3959SoundModeSetting {
    /// The stable code, used by the typed migration error.
    pub const fn code(self) -> &'static str {
        match self {
            Self::NoiseCanceling(_) => "noise canceling mode",
            Self::ManualNoiseCanceling(_) => "manual noise canceling",
            Self::AdaptiveSensitivity(_) => "adaptive sensitivity",
            Self::WindNoiseSuppression(_) => "wind noise suppression",
            Self::MultiScene(_) => "multi-scene noise canceling",
        }
    }
}

/// The decoded seven-byte sound-mode block of the A3959.
///
/// The block is kept decoded so a single-step write can echo every field it
/// does not change. The manual and adaptive strengths are normalized to the
/// five-step legacy range, and the multi-scene byte is preserved as reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A3959SoundModes {
    /// The noise-canceling automation mode.
    pub noise_canceling_mode: A3959NoiseCancelingMode,
    /// The manual noise-canceling strength (1-5).
    pub manual_noise_canceling: u8,
    /// The adaptive noise-canceling strength (1-5).
    pub adaptive_noise_canceling: u8,
    /// Whether wind-noise suppression is enabled.
    pub wind_noise_suppression: bool,
    /// Whether the device currently detects wind noise.
    pub wind_noise_detected: bool,
    /// The adaptive sensitivity level as reported by the device.
    pub adaptive_sensitivity: u8,
    /// The multi-scene scenario, or none for the unoffered Custom value.
    pub multi_scene: Option<A3959MultiScene>,
    /// The raw multi-scene byte, echoed by writes that do not change it.
    multi_scene_raw: u8,
}

impl A3959SoundModes {
    /// Decodes the seven-byte block and rejects bytes the parser does not
    /// document; a write never starts from an unknown block.
    fn decode(body: &[u8]) -> Result<Self, ModelError> {
        let packed = body[MANUAL_ADAPTIVE];
        let noise_canceling_mode = match body[NOISE_CANCELING_MODE] {
            0 => A3959NoiseCancelingMode::Manual,
            1 => A3959NoiseCancelingMode::Adaptive,
            2 => A3959NoiseCancelingMode::MultiScene,
            _ => return Err(ModelError::UnknownSoundMode),
        };
        let multi_scene_raw = body[MULTI_SCENE];
        let multi_scene = match multi_scene_raw {
            0 => Some(A3959MultiScene::Transportation),
            1 => Some(A3959MultiScene::Outdoor),
            2 => Some(A3959MultiScene::Indoor),
            3 => None,
            _ => return Err(ModelError::UnknownSoundMode),
        };
        Ok(Self {
            noise_canceling_mode,
            // The legacy structures clamp the packed strengths to the five-step
            // range, so an unset nibble writes the lowest accepted strength.
            manual_noise_canceling: ((packed >> 4) & 0x0F).clamp(1, 5),
            adaptive_noise_canceling: (packed & 0x0F).clamp(1, 5),
            // The legacy structure keeps only the suppression and detection bits.
            wind_noise_suppression: body[WIND_NOISE] & 1 != 0,
            wind_noise_detected: body[WIND_NOISE] & 2 != 0,
            adaptive_sensitivity: body[ADAPTIVE_SENSITIVITY],
            multi_scene,
            multi_scene_raw,
        })
    }

    /// Encodes the block with a requested ambient mode.
    ///
    /// The legacy structure repeats the ambient mode around the preserved
    /// controls, so the two mode bytes always agree.
    pub(crate) fn block(self, ambient: SoundMode) -> Result<[u8; 7], ModelError> {
        if ambient == SoundMode::AirplaneMode {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        Ok([
            ambient.wire(),
            (self.manual_noise_canceling << 4) | self.adaptive_noise_canceling,
            ambient.wire(),
            self.noise_canceling_mode.wire(),
            u8::from(self.wind_noise_suppression) | (u8::from(self.wind_noise_detected) << 1),
            self.adaptive_sensitivity,
            self.multi_scene_raw,
        ])
    }

    /// Applies one sub-field change that the fresh state can reach in one step.
    pub(crate) fn with_change(
        self,
        setting: A3959SoundModeSetting,
        ambient: SoundMode,
    ) -> Result<[u8; 7], ModelError> {
        let mut next = self;
        match setting {
            A3959SoundModeSetting::NoiseCanceling(mode) => {
                if ambient != SoundMode::NoiseCanceling {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                next.noise_canceling_mode = mode;
            }
            A3959SoundModeSetting::ManualNoiseCanceling(level) => {
                if !(1..=5).contains(&level) {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                if ambient != SoundMode::NoiseCanceling
                    || self.noise_canceling_mode != A3959NoiseCancelingMode::Manual
                {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                next.manual_noise_canceling = level;
            }
            A3959SoundModeSetting::AdaptiveSensitivity(level) => {
                if level > 10 {
                    return Err(ModelError::InvalidSoundModeWrite);
                }
                next.adaptive_sensitivity = level;
            }
            A3959SoundModeSetting::WindNoiseSuppression(enabled) => {
                if !matches!(ambient, SoundMode::NoiseCanceling | SoundMode::Transparency) {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                next.wind_noise_suppression = enabled;
            }
            A3959SoundModeSetting::MultiScene(scene) => {
                if ambient != SoundMode::NoiseCanceling
                    || self.noise_canceling_mode != A3959NoiseCancelingMode::MultiScene
                {
                    return Err(ModelError::AncSubmodeMigration(setting.code()));
                }
                next.multi_scene = Some(scene);
                next.multi_scene_raw = scene.wire();
            }
        }
        next.block(ambient)
    }

    /// Whether a fresh block reports the requested sub-field value.
    pub(crate) fn matches(self, setting: A3959SoundModeSetting) -> bool {
        match setting {
            A3959SoundModeSetting::NoiseCanceling(mode) => self.noise_canceling_mode == mode,
            A3959SoundModeSetting::ManualNoiseCanceling(level) => {
                self.manual_noise_canceling == level
            }
            A3959SoundModeSetting::AdaptiveSensitivity(level) => self.adaptive_sensitivity == level,
            A3959SoundModeSetting::WindNoiseSuppression(enabled) => {
                self.wind_noise_suppression == enabled
            }
            A3959SoundModeSetting::MultiScene(scene) => self.multi_scene == Some(scene),
        }
    }

    /// The value a fresh block reports for the requested sub-field.
    pub(crate) fn observed(self, setting: A3959SoundModeSetting) -> Option<A3959SoundModeSetting> {
        match setting {
            A3959SoundModeSetting::NoiseCanceling(_) => Some(
                A3959SoundModeSetting::NoiseCanceling(self.noise_canceling_mode),
            ),
            A3959SoundModeSetting::ManualNoiseCanceling(_) => Some(
                A3959SoundModeSetting::ManualNoiseCanceling(self.manual_noise_canceling),
            ),
            A3959SoundModeSetting::AdaptiveSensitivity(_) => Some(
                A3959SoundModeSetting::AdaptiveSensitivity(self.adaptive_sensitivity),
            ),
            A3959SoundModeSetting::WindNoiseSuppression(_) => Some(
                A3959SoundModeSetting::WindNoiseSuppression(self.wind_noise_suppression),
            ),
            A3959SoundModeSetting::MultiScene(_) => {
                self.multi_scene.map(A3959SoundModeSetting::MultiScene)
            }
        }
    }
}

/// Reads the model-specific serial from the state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the body carries the bytes the A3959 parser documents.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::A3959) {
        return Err(ModelError::UnknownModel);
    }
    let sound_mode = SoundMode::decode(body[SOUND_MODE])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    // The legacy structure clamps the packed manual and adaptive strengths to
    // the five-step range and reports an unrecognized mode as its default, so
    // an unrecognized mode byte is not a confirmed state for a write.
    let sound_modes = A3959SoundModes::decode(body)?;
    let firmware_left = FirmwareVersion::parse(&body[FIRMWARE_LEFT])?;
    let firmware_right = FirmwareVersion::parse(&body[FIRMWARE_RIGHT])?;
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3959,
        battery_charging: None,
        volume: None,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[BATTERY_LEFT], BATTERY_SCALE, 0)?,
            right: battery_percent(body[BATTERY_RIGHT], BATTERY_SCALE, 0)?,
            case: None,
        },
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::A3959(sound_modes)),
        equalizer: equalizer_setting(body),
        equalizer_left: equalizer_setting(body),
        equalizer_right: None,
        tws_connected: Some(body[TWS_CONNECTED] == 1),
        host_device: None,
        family_buttons: buttons(body),
        buttons: None,
        touch_tone: touch_tone(body),
        side_tone: None,
        wearing_detection: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        ldac: None,
        voice_prompt: None,
        dual_connections: None,
        gaming_mode: gaming_mode(body, firmware_left, firmware_right),
        auto_power_off: auto_power_off(body),
        case_features: None,
        spatial_audio: None,
        sound_leak_compensation: None,
        case_language: None,
        press_sensitivity: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        firmware_device: None,
        firmware_left,
        firmware_right,
        firmware_case: None,
        settings: SettingsSnapshot::default(),
        paired: None,
    })
}

/// Reads the eight button entries in their measured parse order.
///
/// The layout carries one TWS low-bits action byte per button and no enabled
/// flag, matching the legacy registration that ignores the flag.
fn buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let entries: [u8; 8] = body.get(A3959_BUTTONS)?.try_into().ok()?;
    let mut configuration = FamilyButtonConfiguration::new();
    for (button, action) in BUTTON_ORDER.iter().zip(entries) {
        configuration.set(*button, FamilyButtonStatus::tws_low_bits(None, action));
    }
    Some(configuration)
}

/// Reads the touch-tone flag; an unrecognized byte is not a confirmed value.
fn touch_tone(body: &[u8]) -> Option<bool> {
    match body.get(A3959_TOUCH_TONE)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the single-channel curve. A band block that starts with the absent
/// marker reports no curve.
fn equalizer_setting(body: &[u8]) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3959_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; EQUALIZER_BANDS] = body.get(A3959_EQUALIZER_BANDS)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads the gaming-mode flag only when both earbuds' firmware supports it and
/// the reported byte is a recognized boolean.
fn gaming_mode(
    body: &[u8],
    firmware_left: Option<FirmwareVersion>,
    firmware_right: Option<FirmwareVersion>,
) -> Option<bool> {
    let oldest = match (firmware_left, firmware_right) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (Some(firmware), None) | (None, Some(firmware)) => Some(firmware),
        (None, None) => None,
    }?;
    if !oldest.at_least(GAMING_MODE_MIN_FIRMWARE.0, GAMING_MODE_MIN_FIRMWARE.1) {
        return None;
    }
    match body[A3959_GAMING_MODE] {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads auto power off only when both bytes are recognized. An unparsed field
/// is not reported as a confirmed value.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let enabled = match body[AUTO_POWER_OFF_ENABLED] {
        0 => false,
        1 => true,
        _ => return None,
    };
    let duration = body[AUTO_POWER_OFF_DURATION];
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// Builds the legacy `02 83` equalizer write: the preset, the requested curve,
/// and the DRC copy of the same curve.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if state.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    // The legacy TWS module ignores equalizer changes while the earbuds are not
    // connected to each other, so the session refuses the write instead.
    if state[TWS_CONNECTED] != 1 {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let curve: [u8; EQUALIZER_BANDS] = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    body.extend_from_slice(&curve);
    body.extend(
        drc::apply_drc(setting.volume_adjustments)
            .iter()
            .map(|gain| EqualizerSetting::band_byte(*gain)),
    );
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}
