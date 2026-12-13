use crate::{
    AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff, BatteryLevels, DeviceState, EqualizerSetting,
    ExtendedSoundModeSetting, FamilyButton, FamilyButtonConfiguration, FamilyButtonStatus,
    FirmwareVersion, ModelDriver, ModelError, NoiseCancelingMode, RedactedSerial, SettingsSnapshot,
    battery_charging, battery_percent, decode_flag, host_device,
};

/// Body length of the measured Liberty 4 NC state.
///
/// The measured response is kept whole: the legacy parser tolerates its final
/// byte without mapping it to a field, so the confirmed layout keeps it too. A
/// response that only carries the parsed prefix is not a variant the device was
/// measured to send.
pub const STATE_LENGTH: usize = 159;
const BATTERY_SCALE: u8 = 5;
const SERIAL: std::ops::Range<usize> = 16..32;
const FIRMWARE_LEFT: std::ops::Range<usize> = 6..11;
const FIRMWARE_RIGHT: std::ops::Range<usize> = 11..16;
const CASE_BATTERY: usize = 139;
/// Body offsets of the seven extended sound-mode fields.
pub const A3947_SOUND_MODE_FIELDS: std::ops::Range<usize> = 126..133;
/// Body offsets of the eight button statuses (enabled byte, action byte).
pub const A3947_BUTTONS: std::ops::Range<usize> = 109..125;
/// The measured Liberty 4 NC gaming-mode write command.
pub const A3947_GAMING_MODE_COMMAND: [u8; 2] = [0x10, 0x85];
/// Body offset of the measured gaming-mode flag.
pub const A3947_GAMING_MODE: usize = 143;
/// Body offset of the auto power off flag and duration index.
pub const A3947_AUTO_POWER_OFF: std::ops::Range<usize> = 154..156;
/// Body offset of the sound leak compensation flag.
pub const A3947_SOUND_LEAK_COMPENSATION: usize = 141;
/// Body offset of the touch tone flag.
pub const A3947_TOUCH_TONE: usize = 144;
/// Body offset of the surround sound flag.
pub const A3947_SURROUND_SOUND: usize = 148;
/// Body offsets of the high-volume limiter enable, level and refresh rate.
pub const A3947_LIMIT_HIGH_VOLUME: std::ops::Range<usize> = 149..152;
/// Body offset of the auto play/pause flag.
pub const A3947_AUTO_PLAY_PAUSE: usize = 152;
/// Body offset of the wearing tone flag.
pub const A3947_WEARING_TONE: usize = 153;
/// Body offset of the touch lock flag.
pub const A3947_TOUCH_LOCK: usize = 156;
/// Body offset of the low battery prompt flag.
pub const A3947_LOW_BATTERY_PROMPT: usize = 157;
/// The measured Liberty 4 NC sound leak compensation command.
pub const A3947_SOUND_LEAK_COMPENSATION_COMMAND: [u8; 2] = [0x10, 0x86];
/// The measured Liberty 4 NC touch lock command.
pub const A3947_TOUCH_LOCK_COMMAND: [u8; 2] = [0x04, 0x86];
/// Body offsets of the equalizer preset id.
pub const A3947_EQUALIZER_PRESET: std::ops::Range<usize> = 37..39;
/// Body offsets of both equalizer channels.
pub const A3947_EQUALIZER_BANDS: std::ops::Range<usize> = 39..59;
/// Length of the measured equalizer write body.
const EQUALIZER_WRITE_LENGTH: usize = 93;

/// Parse order of the eight measured button entries.
///
/// The legacy registration lists the long presses before the triple presses,
/// unlike the canonical [`FamilyButton`] order the shared container uses.
const BUTTON_ORDER: [FamilyButton; 8] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
];
const BUTTON_ENTRY_LENGTH: usize = 2;

const HEAR_ID_MUSIC_GENRE: usize = 106;
const HEAR_ID_VOLUME: std::ops::Range<usize> = 61..81;
const HEAR_ID_TIME: std::ops::Range<usize> = 81..85;
const HEAR_ID_TYPE: usize = 85;
const HEAR_ID_CUSTOM: std::ops::Range<usize> = 86..106;

/// Reads the model-specific serial from the measured state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Decodes the measured Liberty 4 NC state.
pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::A3947) {
        return Err(ModelError::UnknownModel);
    }
    let (equalizer_left, equalizer_right) = equalizer_settings(body);
    let (sound_mode, extended_sound_modes) =
        super::decode_extended_sound_modes(ModelDriver::A3947, body)?;
    Ok(DeviceState {
        model: ModelDriver::A3947,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[2], BATTERY_SCALE, 0)?,
            right: battery_percent(body[3], BATTERY_SCALE, 0)?,
            case: battery_percent(body[CASE_BATTERY], BATTERY_SCALE, 0)?,
        },
        battery_charging: None,
        battery_charging_left: Some(battery_charging(body[4])),
        battery_charging_right: Some(battery_charging(body[5])),
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: None,
        equalizer: equalizer_left.or(equalizer_right),
        equalizer_left,
        equalizer_right,
        // An unrecognized status byte is not a confirmed disconnected link.
        tws_connected: match body[1] {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        host_device: host_device(body),
        buttons: None,
        family_buttons: buttons(body),
        touch_tone: decode_flag(body[A3947_TOUCH_TONE]),
        side_tone: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        gaming_mode: match body[A3947_GAMING_MODE] {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        auto_power_off: auto_power_off(body),
        case_features: None,
        spatial_audio: None,
        sound_leak_compensation: decode_flag(body[A3947_SOUND_LEAK_COMPENSATION]),
        surround_sound: decode_flag(body[A3947_SURROUND_SOUND]),
        touch_lock: decode_flag(body[A3947_TOUCH_LOCK]),
        case_language: None,
        press_sensitivity: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: None,
        dual_connections: None,
        extended_sound_modes: Some(extended_sound_modes),
        anc_personalized_to_ear_canal: None,
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[FIRMWARE_LEFT])?,
        firmware_right: FirmwareVersion::parse(&body[FIRMWARE_RIGHT])?,
        firmware_case: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot {
            limit_high_volume: limit_high_volume(body),
            auto_play_pause: decode_flag(body[A3947_AUTO_PLAY_PAUSE]),
            wearing_tone: decode_flag(body[A3947_WEARING_TONE]),
            low_battery_prompt: decode_flag(body[A3947_LOW_BATTERY_PROMPT]),
            ..SettingsSnapshot::default()
        },
        paired: None,
    })
}

/// Reads the high-volume limiter only when every documented byte is recognized.
///
/// An unrecognized enable flag or refresh rate reports no confirmed value, so it
/// can neither prove a write nor admit one.
fn limit_high_volume(body: &[u8]) -> Option<crate::LimitHighVolume> {
    let [enabled, db_limit, refresh_rate]: [u8; 3] =
        body.get(A3947_LIMIT_HIGH_VOLUME)?.try_into().ok()?;
    Some(crate::LimitHighVolume {
        enabled: decode_flag(enabled)?,
        db_limit,
        refresh_rate: crate::VolumeLimitRefreshRate::decode(refresh_rate)?,
    })
}

/// Reads the eight measured button entries in the legacy parse order.
///
/// The legacy registration packs the connected and disconnected enabled flags
/// into the first byte of each entry, so the write state the setting handler
/// compares is kept.
fn buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let entries: [u8; 8 * BUTTON_ENTRY_LENGTH] = body.get(A3947_BUTTONS)?.try_into().ok()?;
    let mut configuration = FamilyButtonConfiguration::new();
    for (index, button) in BUTTON_ORDER.iter().enumerate() {
        configuration.set(
            *button,
            FamilyButtonStatus::tws_low_bits_with_flags(
                entries[index * BUTTON_ENTRY_LENGTH],
                entries[index * BUTTON_ENTRY_LENGTH + 1],
            ),
        );
    }
    Some(configuration)
}

/// Reads both equalizer channels. A band block that starts with the absent
/// marker reports no curve for that channel.
fn equalizer_settings(body: &[u8]) -> (Option<EqualizerSetting>, Option<EqualizerSetting>) {
    let Some(preset) = body
        .get(A3947_EQUALIZER_PRESET)
        .and_then(|preset| <[u8; 2]>::try_from(preset).ok())
    else {
        return (None, None);
    };
    let Some(blocks) = body.get(A3947_EQUALIZER_BANDS) else {
        return (None, None);
    };
    (
        equalizer_channel(preset, blocks.get(..crate::EQUALIZER_BANDS)),
        equalizer_channel(preset, blocks.get(crate::EQUALIZER_BANDS..)),
    )
}

/// Reads one channel's band block. A block that starts with the absent marker
/// reports no curve.
fn equalizer_channel(preset: [u8; 2], block: Option<&[u8]>) -> Option<EqualizerSetting> {
    let bands: [u8; crate::EQUALIZER_BANDS] = block?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads auto power off only when both the flag and the duration index are
/// recognized.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let enabled = match body[A3947_AUTO_POWER_OFF.start] {
        0 => false,
        1 => true,
        _ => return None,
    };
    let duration = body[A3947_AUTO_POWER_OFF.start + 1];
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// Builds the measured equalizer write body.
///
/// The write carries both channels with the requested curve, keeps the hear-id
/// block of the fresh state with hear-id disabled so the curve is in effect, and
/// repeats the requested curve after the DRC transform as the active curve.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if state.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if state[1] != 1 {
        // The legacy TWS equalizer module is unavailable while the earbuds are
        // not both connected.
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let bands = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let active_curve =
        crate::apply_drc(setting.volume_adjustments).map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    // The legacy structure keeps the one-byte music genre followed by a zero.
    body.extend_from_slice(&[state[HEAR_ID_MUSIC_GENRE], 0]);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&[0, 0]);
    // The measured write disables hear id so the requested curve takes effect.
    body.push(0);
    body.extend_from_slice(&state[HEAR_ID_VOLUME]);
    body.extend_from_slice(&state[HEAR_ID_TIME]);
    body.push(state[HEAR_ID_TYPE]);
    body.extend_from_slice(&state[HEAR_ID_CUSTOM]);
    body.extend_from_slice(&active_curve);
    body.extend_from_slice(&active_curve);
    body.push(0);
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

/// The sound-mode fields in the legacy `SoundModes` declaration order.
///
/// The order is the Liberty 4 NC declaration order, not the Liberty 5 one: the
/// planner's successor order decides the frames of a tied shortest path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MigrationState([u8; 8]);

impl MigrationState {
    const AMBIENT: usize = 0;
    const TRANSPARENCY: usize = 1;
    const NOISE_CANCELING: usize = 2;
    const TRANSPORTATION: usize = 3;
    const MANUAL: usize = 4;
    const ADAPTIVE: usize = 5;
    const ENVIRONMENT_DETECTION: usize = 6;
    const WIND: usize = 7;

    /// Decodes the measured seven-byte block into the legacy field order.
    fn from_controls(controls: [u8; 7]) -> Self {
        Self([
            controls[0],
            controls[2],
            controls[3],
            controls[6],
            controls[1] >> 4,
            controls[1] & 0x0f,
            controls[5],
            controls[4],
        ])
    }

    fn controls(self) -> [u8; 7] {
        [
            self.0[Self::AMBIENT],
            (self.0[Self::MANUAL] << 4) | self.0[Self::ADAPTIVE],
            self.0[Self::TRANSPARENCY],
            self.0[Self::NOISE_CANCELING],
            self.0[Self::WIND],
            self.0[Self::ENVIRONMENT_DETECTION],
            self.0[Self::TRANSPORTATION],
        ]
    }

    /// Applies the requested field change, refusing values the legacy driver
    /// cannot select.
    fn with_change(self, setting: ExtendedSoundModeSetting) -> Result<Self, ModelError> {
        let (index, value) = self
            .change(setting)
            .ok_or(ModelError::InvalidSoundModeWrite)?;
        let mut target = self;
        target.0[index] = value;
        Ok(target)
    }

    fn change(self, setting: ExtendedSoundModeSetting) -> Option<(usize, u8)> {
        Some(match setting {
            ExtendedSoundModeSetting::Transparency(value) => (Self::TRANSPARENCY, value.wire()),
            ExtendedSoundModeSetting::NoiseCanceling(
                value @ (NoiseCancelingMode::Manual
                | NoiseCancelingMode::Adaptive
                | NoiseCancelingMode::Transportation),
            ) => (Self::NOISE_CANCELING, value.wire()),
            ExtendedSoundModeSetting::ManualNoiseCanceling(level @ 1..=5) => (Self::MANUAL, level),
            ExtendedSoundModeSetting::Transportation(value) => (Self::TRANSPORTATION, value.wire()),
            ExtendedSoundModeSetting::WindNoiseSuppression(enabled) => {
                (Self::WIND, (self.0[Self::WIND] & !1) | u8::from(enabled))
            }
            ExtendedSoundModeSetting::EnvironmentDetection(enabled) => {
                (Self::ENVIRONMENT_DETECTION, u8::from(enabled))
            }
            _ => return None,
        })
    }

    /// Whether the legacy parser documents this value for the field.
    ///
    /// The wind byte keeps only its two low bits; a write preserves the other
    /// bits of a field it does not change. A field the plan changes but whose
    /// current byte is undocumented would therefore be rewritten, which is a
    /// typed refusal instead.
    const fn documented(index: usize, value: u8) -> bool {
        match index {
            Self::AMBIENT | Self::NOISE_CANCELING | Self::TRANSPORTATION => value <= 2,
            Self::TRANSPARENCY | Self::ENVIRONMENT_DETECTION => value <= 1,
            Self::MANUAL | Self::ADAPTIVE => value <= 5,
            // Only the suppression bit changes; the other bits are preserved.
            Self::WIND => true,
            _ => false,
        }
    }
}

// Parent index and accepted parent values mirror the legacy `MigrationSteps`
// attributes of the A3947 `SoundModes` structure. Children keep declaration
// order, which fixes the successor order of a tied shortest path.
const MIGRATION_REQUIREMENTS: [Option<(usize, &[u8])>; 8] = [
    None,
    Some((MigrationState::AMBIENT, &[1])),
    Some((MigrationState::AMBIENT, &[0])),
    Some((MigrationState::NOISE_CANCELING, &[2])),
    Some((MigrationState::NOISE_CANCELING, &[0])),
    Some((MigrationState::NOISE_CANCELING, &[1])),
    Some((MigrationState::NOISE_CANCELING, &[1])),
    Some((MigrationState::AMBIENT, &[0, 1])),
];
const MIGRATION_CHILDREN: [&[usize]; 8] = [
    &[
        MigrationState::TRANSPARENCY,
        MigrationState::NOISE_CANCELING,
        MigrationState::WIND,
    ],
    &[],
    &[
        MigrationState::TRANSPORTATION,
        MigrationState::MANUAL,
        MigrationState::ADAPTIVE,
        MigrationState::ENVIRONMENT_DETECTION,
    ],
    &[],
    &[],
    &[],
    &[],
    &[],
];

/// Number of fields in the legacy `SoundModes` declaration order.
const MIGRATION_FIELD_COUNT: usize = 8;
/// Fields the write preserves byte for byte and never rewrites.
const FIELD_PRESERVED: &[usize] = &[MigrationState::WIND];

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

/// Returns the complete control block the migration must finally report.
///
/// The one-step write is the target of the plan; the ordered steps add the
/// parent changes the legacy driver needs.
pub fn submode_write_target(
    setting: ExtendedSoundModeSetting,
    controls: [u8; 7],
) -> Result<[u8; 7], ModelError> {
    MigrationState::from_controls(controls)
        .with_change(setting)
        .map(MigrationState::controls)
}

/// Builds the ordered `06 81` steps for one Liberty 4 NC sub-mode change.
///
/// Every field the plan changes has to be a documented value: rewriting an
/// unknown control byte into a default is what the legacy serializer does, and
/// this port refuses instead of transmitting such a frame.
pub fn submode_write_steps(
    setting: ExtendedSoundModeSetting,
    controls: [u8; 7],
) -> Result<Vec<[u8; 7]>, ModelError> {
    let from = MigrationState::from_controls(controls);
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
        MigrationState::TRANSPARENCY => "transparency mode",
        MigrationState::NOISE_CANCELING => "noise canceling mode",
        MigrationState::TRANSPORTATION => "transportation mode",
        MigrationState::MANUAL => "manual noise canceling",
        MigrationState::ADAPTIVE => "adaptive noise canceling",
        MigrationState::ENVIRONMENT_DETECTION => "environment detection",
        _ => "wind noise",
    }
}

/// Whether a fresh control block reports the requested sub-mode.
pub fn submode_matches(setting: ExtendedSoundModeSetting, controls: [u8; 7]) -> bool {
    let state = MigrationState::from_controls(controls);
    match setting {
        ExtendedSoundModeSetting::Transparency(value) => {
            state.0[MigrationState::TRANSPARENCY] == value.wire()
        }
        ExtendedSoundModeSetting::NoiseCanceling(value) => {
            state.0[MigrationState::NOISE_CANCELING] == value.wire()
        }
        ExtendedSoundModeSetting::ManualNoiseCanceling(level) => {
            (1..=5).contains(&level) && state.0[MigrationState::MANUAL] == level
        }
        ExtendedSoundModeSetting::Transportation(value) => {
            state.0[MigrationState::TRANSPORTATION] == value.wire()
        }
        ExtendedSoundModeSetting::WindNoiseSuppression(enabled) => {
            (state.0[MigrationState::WIND] & 1 != 0) == enabled
        }
        ExtendedSoundModeSetting::EnvironmentDetection(enabled) => {
            state.0[MigrationState::ENVIRONMENT_DETECTION] == u8::from(enabled)
        }
        _ => false,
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
