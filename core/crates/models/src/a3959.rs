use crate::{
    AmbientSoundModeCycle, AmbientSoundModeCycleState, AutoPowerOff, BatteryLevels, DeviceState,
    EQUALIZER_BANDS, EqualizerSetting, FamilyButton, FamilyButtonConfiguration, FamilyButtonStatus,
    FirmwareVersion, ModelDriver, ModelError, RedactedSerial, SettingsSnapshot, SoundMode,
    SoundModeControls, battery_charging, battery_percent, drc, host_device,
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
/// Body offset of the surround sound flag in the measured layout.
pub const A3959_SURROUND_SOUND: usize = 74;
/// Body offset of the dual-connections enabled flag in the measured layout.
pub const A3959_DUAL_CONNECTIONS: usize = 73;
/// Body offset of the low battery prompt flag in the measured layout.
pub const A3959_LOW_BATTERY_PROMPT: usize = 77;
/// Body offsets of the eight button entries in the measured layout.
pub const A3959_BUTTONS: std::ops::Range<usize> = 55..63;
/// Body offset of the ambient sound mode cycle flag byte.
///
/// The legacy `AmbientSoundModeCycle` structure keeps noise canceling,
/// transparency and normal in bits 0, 1 and 2. The measured P30i byte also sets
/// the reserved upper bits, which are outside the transferred setting.
pub const A3959_AMBIENT_SOUND_MODE_CYCLE: usize = 63;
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
pub const SERIAL: std::ops::Range<usize> = 16..32;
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
/// The public fields are the readable values; `raw` is the measured block.
/// Every write re-encodes that block and changes only the requested field, so a
/// control byte the legacy parser normalizes is preserved instead of being
/// rewritten. The duplicated ambient byte is written from the same field, as
/// the legacy serializer does.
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
    /// The measured block, echoed by writes that do not change a byte.
    raw: [u8; 7],
}

impl A3959SoundModes {
    /// Decodes the seven-byte block and rejects bytes the parser does not
    /// document; a write never starts from an unknown block.
    fn decode(body: &[u8]) -> Result<Self, ModelError> {
        let raw = [
            body[SOUND_MODE],
            body[MANUAL_ADAPTIVE],
            body[SOUND_MODE],
            body[NOISE_CANCELING_MODE],
            body[WIND_NOISE],
            body[ADAPTIVE_SENSITIVITY],
            body[MULTI_SCENE],
        ];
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
            manual_noise_canceling: ((packed >> 4) & 0x0F).clamp(1, 5),
            adaptive_noise_canceling: (packed & 0x0F).clamp(1, 5),
            wind_noise_suppression: body[WIND_NOISE] & 1 != 0,
            wind_noise_detected: body[WIND_NOISE] & 2 != 0,
            adaptive_sensitivity: body[ADAPTIVE_SENSITIVITY],
            multi_scene,
            raw,
        })
    }

    /// The measured seven-byte block, kept for byte-for-byte writes.
    pub(crate) const fn raw(self) -> [u8; 7] {
        self.raw
    }

    /// Encodes the measured block with a requested ambient mode.
    ///
    /// The legacy structure repeats the ambient mode around the preserved
    /// controls, so the two mode bytes always agree.
    pub(crate) fn block(self, ambient: SoundMode) -> Result<[u8; 7], ModelError> {
        if ambient == SoundMode::AirplaneMode {
            return Err(ModelError::InvalidSoundModeWrite);
        }
        let mut block = self.raw;
        block[0] = ambient.wire();
        block[2] = ambient.wire();
        Ok(block)
    }

    /// Returns the complete block the requested migration must finally report.
    pub(crate) fn write_target(
        self,
        setting: A3959SoundModeSetting,
    ) -> Result<[u8; 7], ModelError> {
        MigrationState::from_raw(self.raw)
            .with_change(setting)
            .map(MigrationState::controls)
    }

    /// Builds the ordered `06 81` steps for one A3959 sub-field change.
    pub(crate) fn write_steps(
        self,
        setting: A3959SoundModeSetting,
    ) -> Result<Vec<[u8; 7]>, ModelError> {
        migration_steps(setting, self.raw)
    }

    /// Whether a fresh block reports the requested sub-field value.
    pub(crate) fn matches(self, setting: A3959SoundModeSetting) -> bool {
        MigrationState::from_raw(self.raw).matches(setting)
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

/// The A3959 sound-mode fields in the legacy `SoundModes` declaration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MigrationState([u8; 7]);

impl MigrationState {
    const AMBIENT: usize = 0;
    const NOISE_CANCELING: usize = 1;
    const ADAPTIVE: usize = 2;
    const MANUAL: usize = 3;
    const MULTI_SCENE: usize = 4;
    const WIND: usize = 5;
    const ADAPTIVE_SENSITIVITY: usize = 6;

    fn from_raw(raw: [u8; 7]) -> Self {
        Self([
            raw[0],
            raw[3],
            raw[1] & 0x0f,
            raw[1] >> 4,
            raw[6],
            raw[4],
            raw[5],
        ])
    }

    fn controls(self) -> [u8; 7] {
        [
            self.0[Self::AMBIENT],
            (self.0[Self::MANUAL] << 4) | self.0[Self::ADAPTIVE],
            self.0[Self::AMBIENT],
            self.0[Self::NOISE_CANCELING],
            self.0[Self::WIND],
            self.0[Self::ADAPTIVE_SENSITIVITY],
            self.0[Self::MULTI_SCENE],
        ]
    }

    fn with_change(self, setting: A3959SoundModeSetting) -> Result<Self, ModelError> {
        let (index, value) = self
            .change(setting)
            .ok_or(ModelError::InvalidSoundModeWrite)?;
        let mut target = self;
        target.0[index] = value;
        Ok(target)
    }

    fn change(self, setting: A3959SoundModeSetting) -> Option<(usize, u8)> {
        Some(match setting {
            A3959SoundModeSetting::NoiseCanceling(mode) => (Self::NOISE_CANCELING, mode.wire()),
            A3959SoundModeSetting::ManualNoiseCanceling(level) if (1..=5).contains(&level) => {
                (Self::MANUAL, level)
            }
            A3959SoundModeSetting::AdaptiveSensitivity(level) if level <= 10 => {
                (Self::ADAPTIVE_SENSITIVITY, level)
            }
            A3959SoundModeSetting::WindNoiseSuppression(enabled) => {
                (Self::WIND, (self.0[Self::WIND] & !1) | u8::from(enabled))
            }
            A3959SoundModeSetting::MultiScene(scene) => (Self::MULTI_SCENE, scene.wire()),
            _ => return None,
        })
    }

    /// Whether the legacy parser documents this value for the field.
    const fn documented(index: usize, value: u8) -> bool {
        match index {
            Self::AMBIENT | Self::NOISE_CANCELING => value <= 2,
            Self::ADAPTIVE | Self::MANUAL => value >= 1 && value <= 5,
            Self::MULTI_SCENE => value <= 3,
            Self::WIND | Self::ADAPTIVE_SENSITIVITY => true,
            _ => false,
        }
    }

    fn matches(self, setting: A3959SoundModeSetting) -> bool {
        match setting {
            A3959SoundModeSetting::NoiseCanceling(mode) => {
                self.0[Self::NOISE_CANCELING] == mode.wire()
            }
            A3959SoundModeSetting::ManualNoiseCanceling(level) => {
                (1..=5).contains(&level) && self.0[Self::MANUAL] == level
            }
            A3959SoundModeSetting::AdaptiveSensitivity(level) => {
                self.0[Self::ADAPTIVE_SENSITIVITY] == level
            }
            A3959SoundModeSetting::WindNoiseSuppression(enabled) => {
                (self.0[Self::WIND] & 1 != 0) == enabled
            }
            A3959SoundModeSetting::MultiScene(scene) => self.0[Self::MULTI_SCENE] == scene.wire(),
        }
    }
}

// Parent index and accepted parent values mirror the legacy `MigrationSteps`
// attributes of the A3959 `SoundModes` structure.
const MIGRATION_REQUIREMENTS: [Option<(usize, &[u8])>; 7] = [
    None,
    Some((MigrationState::AMBIENT, &[0])),
    Some((MigrationState::NOISE_CANCELING, &[1])),
    Some((MigrationState::NOISE_CANCELING, &[0])),
    Some((MigrationState::NOISE_CANCELING, &[2])),
    Some((MigrationState::AMBIENT, &[0, 1])),
    None,
];
const MIGRATION_CHILDREN: [&[usize]; 7] = [
    &[MigrationState::NOISE_CANCELING, MigrationState::WIND],
    &[
        MigrationState::ADAPTIVE,
        MigrationState::MANUAL,
        MigrationState::MULTI_SCENE,
    ],
    &[],
    &[],
    &[],
    &[],
    &[],
];

/// Number of fields in the legacy `SoundModes` declaration order.
const MIGRATION_FIELD_COUNT: usize = 7;
/// Fields the write preserves byte for byte and never rewrites.
const FIELD_PRESERVED: &[usize] = &[MigrationState::WIND, MigrationState::ADAPTIVE_SENSITIVITY];

/// Returns the same reachable states as the legacy migration tree.
fn interesting_reachable_nodes(
    current: &MigrationState,
    target: &MigrationState,
) -> Vec<(usize, u8)> {
    fn inner(
        parent: usize,
        current: &MigrationState,
        target: &MigrationState,
        reachable: &mut Vec<(usize, u8)>,
    ) {
        for &child in MIGRATION_CHILDREN[parent] {
            let Some((parent_index, required_values)) = MIGRATION_REQUIREMENTS[child] else {
                continue;
            };
            if required_values.contains(&current.0[parent_index]) {
                if current.0[child] != target.0[child] {
                    reachable.push((child, target.0[child]));
                }
                inner(child, current, target, reachable);
            } else {
                for &required in required_values {
                    if !reachable
                        .iter()
                        .any(|&(index, value)| index == parent_index && value == required)
                    {
                        reachable.push((parent_index, required));
                    }
                }
            }
        }
    }

    let mut reachable = Vec::new();
    for (index, requirement) in MIGRATION_REQUIREMENTS.iter().enumerate() {
        if requirement.is_some() {
            continue;
        }
        if current.0[index] != target.0[index] {
            reachable.push((index, target.0[index]));
        }
        inner(index, current, target, &mut reachable);
    }
    reachable
}

fn migration_successors(current: &MigrationState, target: &MigrationState) -> Vec<MigrationState> {
    interesting_reachable_nodes(current, target)
        .into_iter()
        .map(|(index, value)| {
            let mut next = *current;
            next.0[index] = value;
            next
        })
        .collect()
}

fn migration_steps(
    setting: A3959SoundModeSetting,
    raw: [u8; 7],
) -> Result<Vec<[u8; 7]>, ModelError> {
    let from = MigrationState::from_raw(raw);
    let to = from.with_change(setting)?;
    if from == to {
        return Ok(Vec::new());
    }
    let requested = from
        .change(setting)
        .map(|(index, _)| index)
        .ok_or(ModelError::InvalidSoundModeWrite)?;
    let mut path = pathfinding::directed::bfs::bfs_bidirectional(
        &from,
        &to,
        |current| migration_successors(current, &to),
        |current| migration_successors(current, &from),
    )
    .ok_or(ModelError::InvalidSoundModeWrite)?;
    path.remove(0);
    for (previous, next) in std::iter::once(from)
        .chain(path.iter().copied())
        .collect::<Vec<_>>()
        .windows(2)
        .map(|pair| (pair[0], pair[1]))
    {
        for index in 0..MIGRATION_FIELD_COUNT {
            if previous.0[index] == next.0[index] {
                continue;
            }
            if index == requested || FIELD_PRESERVED.contains(&index) {
                continue;
            }
            if !MigrationState::documented(index, previous.0[index])
                || !MigrationState::documented(index, next.0[index])
            {
                return Err(ModelError::UnknownSoundModeField(field_code(index)));
            }
        }
    }
    Ok(path.into_iter().map(MigrationState::controls).collect())
}

/// The legacy field name used by the typed refusal.
const fn field_code(index: usize) -> &'static str {
    match index {
        MigrationState::AMBIENT => "ambient sound mode",
        MigrationState::NOISE_CANCELING => "noise canceling mode",
        MigrationState::ADAPTIVE => "adaptive noise canceling",
        MigrationState::MANUAL => "manual noise canceling",
        MigrationState::MULTI_SCENE => "multi-scene noise canceling",
        MigrationState::WIND => "wind noise",
        _ => "adaptive sensitivity",
    }
}

/// Whether a fresh block reports the migration's final writable controls.
///
/// The wind detection bit is read-only and can change between the pre-read and
/// the read-back, so it is not compared.
pub fn writable_controls_match(mut observed: [u8; 7], mut expected: [u8; 7]) -> bool {
    const WIND_DETECTED: u8 = 0b10;
    observed[4] &= !WIND_DETECTED;
    expected[4] &= !WIND_DETECTED;
    observed == expected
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

/// Reads the ambient sound mode cycle from the measured layout.
///
/// The legacy structure defines the setting with three independent flag bits;
/// its reserved upper bits are outside the transferred setting, so they do not
/// change the decoded cycle.
fn ambient_sound_mode_cycle(body: &[u8]) -> Option<AmbientSoundModeCycleState> {
    let byte = *body.get(A3959_AMBIENT_SOUND_MODE_CYCLE)?;
    Some(AmbientSoundModeCycleState::Shared(
        AmbientSoundModeCycle::decode(byte),
    ))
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
        model: ModelDriver::A3959,
        battery_charging_left: Some(battery_charging(body[4])),
        battery_charging_right: Some(battery_charging(body[5])),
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
        tws_connected: Some(body[TWS_CONNECTED] == 1),
        host_device: host_device(body),
        family_buttons: buttons(body),
        touch_tone: touch_tone(body, A3959_TOUCH_TONE),
        ambient_sound_mode_cycle: ambient_sound_mode_cycle(body),
        dual_connections: touch_tone(body, A3959_DUAL_CONNECTIONS),
        gaming_mode: gaming_mode(body, firmware_left, firmware_right),
        auto_power_off: auto_power_off(body),
        surround_sound: touch_tone(body, A3959_SURROUND_SOUND),
        firmware_left,
        firmware_right,
        settings: SettingsSnapshot {
            low_battery_prompt: touch_tone(body, A3959_LOW_BATTERY_PROMPT),
            ..SettingsSnapshot::default()
        },
        ..DeviceState::empty(ModelDriver::A3959)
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

/// Reads a documented on/off flag byte; an unrecognized byte is not a
/// confirmed value.
fn touch_tone(body: &[u8], offset: usize) -> Option<bool> {
    match body.get(offset)? {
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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_steps_refuse_an_undocumented_control_block_before_any_step() {
        // `manual` is changed while the unknown noise-canceling parent is a
        // prerequisite the plan would rewrite. The scheduler refuses instead of
        // normalizing the parent byte into a documented value.
        assert_eq!(
            migration_steps(
                A3959SoundModeSetting::ManualNoiseCanceling(2),
                [0x00, 0x55, 0x00, 0x09, 0x01, 0xff, 0x01],
            ),
            Err(ModelError::UnknownSoundModeField("noise canceling mode"))
        );
        // The ambient root is validated the same way when the plan has to
        // rewrite it to reach a sub-mode.
        assert_eq!(
            migration_steps(
                A3959SoundModeSetting::ManualNoiseCanceling(2),
                [0x03, 0x55, 0x00, 0x00, 0x01, 0xff, 0x01],
            ),
            Err(ModelError::UnknownSoundModeField("ambient sound mode"))
        );
    }
}
