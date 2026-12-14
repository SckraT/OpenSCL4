//! Shared decoding for dual-battery models that keep the serial at body offset 16.
//!
//! A3936, A3952 and A3968 share the legacy layout: TWS status, two battery
//! levels and charging flags, a dual firmware version, the serial, an equalizer
//! configuration, a 16-byte hear-id block and a six-byte sound-mode block. The
//! fields this module reads are the ones whose offsets the legacy parsers fix;
//! every offset lives in the model's [`DualLayout`].

use std::ops::Range;

use crate::{
    AUTO_POWER_OFF_DURATION_COUNT, AmbientSoundModeCycle, AmbientSoundModeCycleState, AutoPowerOff,
    BatteryLevels, DeviceState, DualButton, DualButtonConfiguration, EQUALIZER_BANDS,
    EqualizerSetting, ExtendedSoundModeSetting, FirmwareVersion, HostDevice, ModelDriver,
    ModelError, NoiseCancelingMode, SettingsSnapshot, SoundMode, SoundModeControls,
    TransparencyMode, TwsStatus, battery_charging, battery_percent, decode_flag,
};

/// Serial offset shared by the dual-battery state layouts.
pub const SERIAL: Range<usize> = 16..32;
/// Length of the six-byte sound-mode block these models write as a whole.
pub const SOUND_MODE_BLOCK: usize = 6;
/// Length of a firmware version string on the wire.
const FIRMWARE_LENGTH: usize = 5;
/// Length of the hear-id block of the shared state layout.
const HEAR_ID_BLOCK: usize = 48;
/// The two hear-id curves inside the block.
const HEAR_ID_VOLUME: Range<usize> = 1..21;
/// The hear-id measurement time inside the block.
const HEAR_ID_TIME: Range<usize> = 21..25;
/// The hear-id type byte inside the block.
const HEAR_ID_TYPE: usize = 25;
/// The two hear-id custom curves inside the block.
const HEAR_ID_CUSTOM: Range<usize> = 26..46;
/// The favourite music genre inside the block.
const HEAR_ID_GENRE: Range<usize> = 46..48;
/// Length of the equalizer write body the legacy builder produces.
const EQUALIZER_WRITE_LENGTH: usize = 92;
/// The largest band byte a present curve can carry.
const MAX_BAND_BYTE: u8 = (crate::EQUALIZER_MAX_GAIN - crate::EQUALIZER_MIN_GAIN) as u8;

/// How a dual-battery model encodes one `06 81` sound-mode sub-mode change.
///
/// The A3952 legacy driver derives its ordered migration from its own
/// `MigrationSteps` requirement tree; the A3936 and A3968 register the plain
/// modifier, which writes the whole measured block with the requested field
/// changed and keeps every other byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmodeLayout {
    /// One `06 81` frame built from the measured block.
    Single,
    /// The ordered A3952 `MigrationSteps` migration.
    A3952Migration,
}

/// Where a dual-battery model keeps each field in its state body.
pub struct DualLayout {
    /// Shortest confirmed body: the length the legacy serializer writes.
    pub state_length: usize,
    /// Bodies whose layout is confirmed, including recorded trailing data.
    pub confirmed_lengths: &'static [usize],
    /// First battery level byte; the second earbud follows it.
    pub battery: usize,
    /// Full-scale value of one battery step.
    pub battery_scale: u8,
    /// First firmware version byte; the right earbud version follows it.
    pub firmware: usize,
    /// First preset id byte of the equalizer configuration.
    pub equalizer_preset: usize,
    /// First band byte of the first equalizer channel.
    pub equalizer_bands: usize,
    /// Body offset of the age-range byte the legacy write echoes, when reported.
    pub age_range: Option<usize>,
    /// Body offset of the hear-id block the legacy write echoes.
    pub hear_id: usize,
    /// Charging-case level byte.
    pub case_battery: usize,
    /// Full-scale value of one charging-case step.
    pub case_battery_scale: u8,
    /// Offset added to a charging-case step before scaling.
    pub case_battery_offset: u8,
    /// Host-device byte; the TWS-connected flag follows it.
    pub tws_status: usize,
    /// First byte of the six-byte sound-mode block.
    pub sound_modes: usize,
    /// Ambient sound mode cycle byte.
    pub ambient_cycle: usize,
    /// Whether the cycle carries separate TWS-connected and disconnected values.
    pub tws_cycle: bool,
    /// First byte of the auto power off pair.
    pub auto_power_off: usize,
    /// First byte of the six-button status block.
    pub buttons: usize,
    /// Whether each button carries an enabled byte before its action byte.
    pub button_enabled_flags: bool,
    /// Gaming-mode flag, for a model whose state carries one.
    pub gaming_mode: Option<usize>,
    /// Value the legacy writer fixes for the sound-mode block's last byte.
    pub sound_mode_tail: Option<u8>,
    /// How the model encodes an ordered `06 81` sub-mode change.
    pub submode: SubmodeLayout,
    /// LDAC flag, for a model whose registration reports it in the state.
    pub ldac: Option<usize>,
    /// Touch-tone flag.
    pub touch_tone: Option<usize>,
    /// Wearing-detection flag.
    pub wearing_detection: Option<usize>,
    /// Wearing-tone flag, carried by the settings snapshot.
    pub wearing_tone: Option<usize>,
    /// Multipoint enabled flag.
    pub dual_connections: Option<usize>,
    /// Surround-sound flag, carried by the settings snapshot.
    pub surround_sound: Option<usize>,
}

/// Reads the model-specific serial from the shared dual-battery offset.
pub fn state_serial(body: &[u8]) -> Result<crate::RedactedSerial<'_>, ModelError> {
    let serial = body.get(SERIAL).ok_or(ModelError::IncompleteState)?;
    let serial: &[u8; 16] = serial.try_into().map_err(|_| ModelError::IncompleteState)?;
    crate::RedactedSerial::parse(serial)
}

/// Whether the body is one of the layouts recorded for this model.
pub fn has_confirmed_layout(body: &[u8], layout: &DualLayout) -> bool {
    layout.confirmed_lengths.contains(&body.len())
}

/// Decodes the state fields shared by every dual-battery model.
pub fn decode_state(
    model: ModelDriver,
    body: &[u8],
    layout: &DualLayout,
) -> Result<DeviceState, ModelError> {
    if body.len() < layout.state_length {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(model) {
        return Err(ModelError::UnknownModel);
    }
    let sound_modes = sound_mode_block(body, layout)?;
    let sound_mode = SoundMode::decode(sound_modes[0])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[layout.battery], layout.battery_scale, 0)?,
            right: battery_percent(body[layout.battery + 1], layout.battery_scale, 0)?,
            case: case_battery(body, layout)?,
        },
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::Dual(sound_modes)),
        equalizer: equalizer_setting(body, layout, layout.equalizer_bands),
        equalizer_left: equalizer_setting(body, layout, layout.equalizer_bands),
        equalizer_right: equalizer_setting(body, layout, layout.equalizer_bands + EQUALIZER_BANDS),
        tws_connected: body
            .get(layout.tws_status + 1)
            .and_then(|byte| decode_flag(*byte)),
        host_device: tws_status(body, layout).map(|status| status.host),
        buttons: None,
        family_buttons: None,
        touch_tone: optional_flag(body, layout.touch_tone),
        side_tone: None,
        tws_status: tws_status(body, layout),
        dual_buttons: decode_buttons(body, layout),
        ambient_sound_mode_cycle: Some(ambient_sound_mode_cycle(body, layout)),
        gaming_mode: gaming_mode(body, layout),
        auto_power_off: auto_power_off(body, layout),
        case_features: None,
        battery_charging: None,
        battery_charging_left: Some(battery_charging(body[layout.battery + 2])),
        battery_charging_right: Some(battery_charging(body[layout.battery + 3])),
        volume: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: optional_flag(body, layout.wearing_detection),
        dual_connections: optional_flag(body, layout.dual_connections),
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot {
            ldac: optional_flag(body, layout.ldac),
            wearing_tone: optional_flag(body, layout.wearing_tone),
            surround_sound: optional_flag(body, layout.surround_sound),
            ..SettingsSnapshot::default()
        },
        paired: None,
        spatial_audio: None,
        sound_leak_compensation: None,
        surround_sound: None,
        touch_lock: None,
        case_language: None,
        press_sensitivity: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[layout.firmware..][..FIRMWARE_LENGTH])?,
        firmware_right: FirmwareVersion::parse(
            &body[layout.firmware + FIRMWARE_LENGTH..][..FIRMWARE_LENGTH],
        )?,
        firmware_case: None,
    })
}

/// Builds the six-byte sound-mode write from the latest measured block.
///
/// Only the ambient mode changes; the legacy migration planner writes the whole
/// block from the target state, and a single ambient-mode change leaves every
/// other field as the device reported it. The last byte is kept for the models
/// whose writer preserves it, and fixed for the model whose writer replaces an
/// unexposed byte.
pub fn sound_mode_write(
    mode: SoundMode,
    block: [u8; SOUND_MODE_BLOCK],
    layout: &DualLayout,
) -> Result<[u8; SOUND_MODE_BLOCK], ModelError> {
    if mode == SoundMode::AirplaneMode {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    let mut body = block;
    body[0] = mode.wire();
    if let Some(tail) = layout.sound_mode_tail {
        body[SOUND_MODE_BLOCK - 1] = tail;
    }
    Ok(body)
}

fn sound_mode_block(
    body: &[u8],
    layout: &DualLayout,
) -> Result<[u8; SOUND_MODE_BLOCK], ModelError> {
    body.get(layout.sound_modes..layout.sound_modes + SOUND_MODE_BLOCK)
        .and_then(|block| block.try_into().ok())
        .ok_or(ModelError::IncompleteState)
}

/// Reads one optional documented flag byte. An unknown value is reported as
/// unknown instead of being defaulted, so it never admits a confirmed write.
fn optional_flag(body: &[u8], offset: Option<usize>) -> Option<bool> {
    body.get(offset?).and_then(|byte| decode_flag(*byte))
}

/// Byte positions inside the shared six-byte sound-mode block.
const SUBMODE_AMBIENT: usize = 0;
/// Packs the manual level in the high nibble and the adaptive level in the low.
const SUBMODE_LEVELS: usize = 1;
const SUBMODE_TRANSPARENCY: usize = 2;
const SUBMODE_NOISE_CANCELING: usize = 3;
const SUBMODE_WIND: usize = 4;
const SUBMODE_TAIL: usize = 5;
/// Manual levels the named legacy registrations of these models offer.
const MANUAL_LEVELS: Range<u8> = 1..4;
/// Adaptive levels the named legacy registrations report.
const ADAPTIVE_LEVELS: Range<u8> = 0..3;

/// Validates the documented control bytes of a measured sound-mode block.
///
/// The A3952 migration needs every control byte it carries to be a documented
/// value: the legacy parser would silently default an unknown nibble, and the
/// ordered migration could rewrite it. An unknown value therefore refuses the
/// transition before any frame instead of being normalized.
fn check_submode_fields(block: &[u8; SOUND_MODE_BLOCK]) -> Result<(), ModelError> {
    if block[SUBMODE_AMBIENT] > 2 {
        return Err(ModelError::UnknownSoundModeField("ambient sound mode"));
    }
    if block[SUBMODE_TRANSPARENCY] > 1 {
        return Err(ModelError::UnknownSoundModeField("transparency mode"));
    }
    if block[SUBMODE_NOISE_CANCELING] > 1 {
        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
    }
    if !MANUAL_LEVELS.contains(&(block[SUBMODE_LEVELS] >> 4)) {
        return Err(ModelError::UnknownSoundModeField("manual noise canceling"));
    }
    if !ADAPTIVE_LEVELS.contains(&(block[SUBMODE_LEVELS] & 0x0f)) {
        return Err(ModelError::UnknownSoundModeField(
            "adaptive noise canceling",
        ));
    }
    Ok(())
}

/// Applies one requested sub-mode change to the measured block.
///
/// Only the requested field changes; every neighbouring byte, including the
/// wind-detection bit and the model's unexposed tail, is kept exactly.
fn single_submode_target(
    setting: ExtendedSoundModeSetting,
    block: [u8; SOUND_MODE_BLOCK],
    layout: &DualLayout,
) -> Result<[u8; SOUND_MODE_BLOCK], ModelError> {
    let mut target = block;
    match setting {
        ExtendedSoundModeSetting::Transparency(value) => {
            target[SUBMODE_TRANSPARENCY] = value.wire();
        }
        ExtendedSoundModeSetting::NoiseCanceling(
            value @ (NoiseCancelingMode::Manual | NoiseCancelingMode::Adaptive),
        ) => {
            target[SUBMODE_NOISE_CANCELING] = value.wire();
        }
        ExtendedSoundModeSetting::ManualNoiseCanceling(level) if MANUAL_LEVELS.contains(&level) => {
            target[SUBMODE_LEVELS] = (level << 4) | (block[SUBMODE_LEVELS] & 0x0f);
        }
        ExtendedSoundModeSetting::WindNoiseSuppression(enabled) => {
            target[SUBMODE_WIND] = (block[SUBMODE_WIND] & !1) | u8::from(enabled);
        }
        _ => return Err(ModelError::InvalidSoundModeWrite),
    }
    if let Some(tail) = layout.sound_mode_tail {
        target[SUBMODE_TAIL] = tail;
    }
    Ok(target)
}

/// The final control block a sub-mode change must report.
///
/// `None` means the measured block already carries the requested value, so no
/// frame is written. An A3952 block with an unknown control byte is refused
/// before the target is built.
pub fn submode_write_target(
    setting: ExtendedSoundModeSetting,
    block: [u8; SOUND_MODE_BLOCK],
    layout: &DualLayout,
) -> Result<Option<[u8; SOUND_MODE_BLOCK]>, ModelError> {
    if submode_matches(setting, block) {
        return Ok(None);
    }
    let target = match layout.submode {
        SubmodeLayout::Single => single_submode_target(setting, block, layout)?,
        SubmodeLayout::A3952Migration => a3952_submode_target(setting, block)?,
    };
    Ok((target != block).then_some(target))
}

/// The ordered `06 81` frames of one sub-mode change.
///
/// The A3936 and A3968 write the measured block once. The A3952 writes the
/// ordered path of its legacy migration tree and ends on the target block.
pub fn submode_write_steps(
    setting: ExtendedSoundModeSetting,
    block: [u8; SOUND_MODE_BLOCK],
    layout: &DualLayout,
) -> Result<Vec<[u8; SOUND_MODE_BLOCK]>, ModelError> {
    // A request the measured block already reports needs no frame and therefore
    // no migration; unknown neighbouring bytes stay untouched.
    if submode_matches(setting, block) {
        return Ok(Vec::new());
    }
    match layout.submode {
        SubmodeLayout::Single => Ok(submode_write_target(setting, block, layout)?
            .into_iter()
            .collect()),
        SubmodeLayout::A3952Migration => a3952_submode_steps(setting, block),
    }
}

/// The value reported in the requested dual-battery control field.
pub fn submode_observed(
    setting: ExtendedSoundModeSetting,
    block: [u8; SOUND_MODE_BLOCK],
) -> Option<ExtendedSoundModeSetting> {
    use ExtendedSoundModeSetting as Setting;
    match setting {
        Setting::Transparency(_) => {
            TransparencyMode::decode(block[SUBMODE_TRANSPARENCY]).map(Setting::Transparency)
        }
        Setting::NoiseCanceling(_) => {
            NoiseCancelingMode::decode(ModelDriver::A3952, block[SUBMODE_NOISE_CANCELING])
                .map(Setting::NoiseCanceling)
        }
        Setting::ManualNoiseCanceling(_) => {
            let level = block[SUBMODE_LEVELS] >> 4;
            MANUAL_LEVELS
                .contains(&level)
                .then_some(Setting::ManualNoiseCanceling(level))
        }
        Setting::WindNoiseSuppression(_) => {
            Some(Setting::WindNoiseSuppression(block[SUBMODE_WIND] & 1 != 0))
        }
        _ => None,
    }
}

fn submode_matches(setting: ExtendedSoundModeSetting, block: [u8; SOUND_MODE_BLOCK]) -> bool {
    submode_observed(setting, block) == Some(setting)
}

pub fn adaptive_level(block: [u8; SOUND_MODE_BLOCK]) -> Option<u8> {
    let level = block[SUBMODE_LEVELS] & 0x0f;
    ADAPTIVE_LEVELS.contains(&level).then_some(level)
}

pub fn wind_detected(block: [u8; SOUND_MODE_BLOCK]) -> bool {
    block[SUBMODE_WIND] & 2 != 0
}

/// The A3952 legacy `MigrationSteps` fields in declaration order.
///
/// The declaration order fixes the planner's node order and therefore the
/// frames of a tied shortest path, matching the legacy derive on the A3952
/// `SoundModes` structure.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct A3952MigrationState([u8; 7]);

impl A3952MigrationState {
    fn from_block(block: [u8; SOUND_MODE_BLOCK]) -> Result<Self, ModelError> {
        check_submode_fields(&block)?;
        Ok(Self([
            block[SUBMODE_AMBIENT],
            block[SUBMODE_TRANSPARENCY],
            block[SUBMODE_NOISE_CANCELING],
            block[SUBMODE_LEVELS] >> 4,
            block[SUBMODE_LEVELS] & 0x0f,
            block[SUBMODE_WIND],
            block[SUBMODE_TAIL],
        ]))
    }

    fn block(self) -> [u8; SOUND_MODE_BLOCK] {
        [
            self.0[0],
            (self.0[3] << 4) | self.0[4],
            self.0[1],
            self.0[2],
            self.0[5],
            self.0[6],
        ]
    }

    fn with_change(self, setting: ExtendedSoundModeSetting) -> Result<Self, ModelError> {
        let mut target = self;
        match setting {
            ExtendedSoundModeSetting::Transparency(value) => target.0[1] = value.wire(),
            ExtendedSoundModeSetting::NoiseCanceling(
                value @ (NoiseCancelingMode::Manual | NoiseCancelingMode::Adaptive),
            ) => target.0[2] = value.wire(),
            ExtendedSoundModeSetting::ManualNoiseCanceling(level)
                if MANUAL_LEVELS.contains(&level) =>
            {
                target.0[3] = level;
            }
            ExtendedSoundModeSetting::WindNoiseSuppression(enabled) => {
                target.0[5] = (self.0[5] & !1) | u8::from(enabled);
            }
            _ => return Err(ModelError::InvalidSoundModeWrite),
        }
        Ok(target)
    }
}

// Parent indexes and accepted parent values are the requirement tree of the
// legacy A3952 `MigrationSteps` derive: transparency requires the transparency
// ambient mode, the noise-canceling mode requires the noise-canceling ambient
// mode, the two strength fields require their mode, and wind suppression
// requires either of the two processed ambient modes. The unparsed trailing
// byte is a second root and never changes.
const A3952_MIGRATION_REQUIREMENTS: [Option<(usize, &[u8])>; 7] = [
    None,
    Some((0, &[1])),
    Some((0, &[0])),
    Some((2, &[0])),
    Some((2, &[1])),
    Some((0, &[0, 1])),
    None,
];
const A3952_MIGRATION_CHILDREN: [&[usize]; 7] = [&[1, 2, 5], &[], &[3, 4], &[], &[], &[], &[]];

fn a3952_reachable_nodes(
    current: &A3952MigrationState,
    target: &A3952MigrationState,
) -> Vec<(usize, u8)> {
    fn inner(
        parent: usize,
        current: &A3952MigrationState,
        target: &A3952MigrationState,
        reachable: &mut Vec<(usize, u8)>,
    ) {
        for &child in A3952_MIGRATION_CHILDREN[parent] {
            let (parent_index, required_values) =
                A3952_MIGRATION_REQUIREMENTS[child].expect("child nodes carry a requirement");
            debug_assert_eq!(parent_index, parent);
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
    for root in [0usize, 6] {
        if current.0[root] != target.0[root] {
            reachable.push((root, target.0[root]));
        }
        inner(root, current, target, &mut reachable);
    }
    reachable
}

fn a3952_successors(
    current: &A3952MigrationState,
    target: &A3952MigrationState,
) -> Vec<A3952MigrationState> {
    a3952_reachable_nodes(current, target)
        .into_iter()
        .map(|(index, value)| {
            let mut next = *current;
            next.0[index] = value;
            next
        })
        .collect()
}

fn a3952_submode_target(
    setting: ExtendedSoundModeSetting,
    block: [u8; SOUND_MODE_BLOCK],
) -> Result<[u8; SOUND_MODE_BLOCK], ModelError> {
    A3952MigrationState::from_block(block)?
        .with_change(setting)
        .map(A3952MigrationState::block)
}

fn a3952_submode_steps(
    setting: ExtendedSoundModeSetting,
    block: [u8; SOUND_MODE_BLOCK],
) -> Result<Vec<[u8; SOUND_MODE_BLOCK]>, ModelError> {
    let from = A3952MigrationState::from_block(block)?;
    let to = from.with_change(setting)?;
    if from == to {
        return Ok(Vec::new());
    }
    let mut path = pathfinding::directed::bfs::bfs_bidirectional(
        &from,
        &to,
        |current| a3952_successors(current, &to),
        |current| a3952_successors(current, &from),
    )
    .ok_or(ModelError::InvalidSoundModeWrite)?;
    path.remove(0);
    Ok(path.into_iter().map(A3952MigrationState::block).collect())
}

/// Whether a fresh block reports the expected writable controls.
///
/// The wind-detection bit of the shared six-byte block is read-only and can
/// change between the pre-read and the read-back, so it is not compared; every
/// other byte, including the neighbouring bytes a single-frame write preserves,
/// must match exactly. The A3952 expected block goes through the same matcher,
/// so its preserved detection bit is masked too.
pub fn submode_controls_match(
    mut observed: [u8; SOUND_MODE_BLOCK],
    mut expected: [u8; SOUND_MODE_BLOCK],
) -> bool {
    const WIND_DETECTED: u8 = 0b10;
    observed[SUBMODE_WIND] &= !WIND_DETECTED;
    expected[SUBMODE_WIND] &= !WIND_DETECTED;
    observed == expected
}

/// Builds the equalizer write with the command the legacy builder selects.
///
/// The builder picks `03 87` (curve plus the state's hear-id block) when the
/// state supports hear id, or `03 86` when the age-range byte is the absent
/// marker and the model does not force hear-id support. The `03 86` body starts
/// at the requested curve and fills every hear-id field with the absent marker.
/// Both variants end with the driver-compensated active curve.
pub fn equalizer_write(
    setting: EqualizerSetting,
    body: &[u8],
    layout: &DualLayout,
    force_hear_id: bool,
) -> Result<crate::EqualizerWrite, ModelError> {
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if body.len() < layout.state_length {
        return Err(ModelError::IncompleteState);
    }
    // The legacy setting handler only writes the equalizer while both earbuds are
    // connected, and an unrecognized TWS byte is not a confirmed state.
    let tws = tws_status(body, layout).ok_or(ModelError::InvalidEqualizerWrite)?;
    if tws.connected != Some(true) {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let age_range = match layout.age_range {
        Some(offset) => *body.get(offset).ok_or(ModelError::IncompleteState)?,
        // The A3968 state parser does not read an age range; the legacy state
        // keeps its default, which supports hear id.
        None => 0,
    };
    let supports_hear_id = force_hear_id || age_range != u8::MAX;
    let hear_id = body
        .get(layout.hear_id..layout.hear_id + HEAR_ID_BLOCK)
        .ok_or(ModelError::IncompleteState)?;
    let bands: [u8; EQUALIZER_BANDS] = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let drc: [u8; EQUALIZER_BANDS] =
        apply_drc(setting.volume_adjustments).map(EqualizerSetting::band_byte);
    if !supports_hear_id {
        // The legacy `03 86` body: no genre, the absent marker in every hear-id
        // field, and the requested curve before the compensated block.
        let mut write = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
        write.extend_from_slice(&setting.preset_id.to_le_bytes());
        write.extend_from_slice(&bands);
        write.extend_from_slice(&bands);
        write.push(u8::MAX);
        write.push(u8::MAX);
        write.push(0);
        write.extend_from_slice(&[u8::MAX; EQUALIZER_BANDS * 2]);
        write.extend_from_slice(&[0; 4]);
        write.push(hear_id[HEAR_ID_TYPE]);
        write.extend_from_slice(&[u8::MAX; EQUALIZER_BANDS * 2]);
        write.extend_from_slice(&drc);
        write.extend_from_slice(&drc);
        debug_assert_eq!(write.len(), EQUALIZER_WRITE_LENGTH - 2);
        return Ok(crate::EqualizerWrite::new(
            crate::EQUALIZER_WITHOUT_HEAR_ID_COMMAND,
            write,
        ));
    }
    let mut write = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    write.extend_from_slice(&setting.preset_id.to_le_bytes());
    write.extend_from_slice(&hear_id[HEAR_ID_GENRE]);
    write.extend_from_slice(&bands);
    write.extend_from_slice(&bands);
    // The family state carries no gender field; the legacy state keeps its default.
    write.push(0);
    write.push(age_range);
    write.push(0);
    write.extend_from_slice(&hear_id_channel(&hear_id[HEAR_ID_VOLUME], 0));
    write.extend_from_slice(&hear_id_channel(&hear_id[HEAR_ID_VOLUME], 1));
    write.extend_from_slice(&hear_id[HEAR_ID_TIME]);
    write.push(hear_id[HEAR_ID_TYPE]);
    write.extend_from_slice(&hear_id_channel(&hear_id[HEAR_ID_CUSTOM], 0));
    write.extend_from_slice(&hear_id_channel(&hear_id[HEAR_ID_CUSTOM], 1));
    write.extend_from_slice(&drc);
    write.extend_from_slice(&drc);
    debug_assert_eq!(write.len(), EQUALIZER_WRITE_LENGTH);
    Ok(crate::EqualizerWrite::new(crate::EQUALIZER_COMMAND, write))
}

/// Re-encodes one hear-id curve the way the legacy serializer does.
///
/// A channel whose first byte is the absent marker is written as ten absent
/// bytes; a present channel is decoded and clamped to the writable range, so an
/// out-of-range band byte becomes the largest representable one.
fn hear_id_channel(block: &[u8], channel: usize) -> [u8; EQUALIZER_BANDS] {
    let start = channel * EQUALIZER_BANDS;
    let raw: [u8; EQUALIZER_BANDS] = block[start..start + EQUALIZER_BANDS]
        .try_into()
        .expect("the hear-id block holds two curves");
    if raw[0] == u8::MAX {
        [u8::MAX; EQUALIZER_BANDS]
    } else {
        raw.map(|byte| byte.min(MAX_BAND_BYTE))
    }
}

/// The legacy dynamic-range-compression curve appended to the equalizer write.
///
/// It is the reference formula from the legacy `VolumeAdjustments::apply_drc`;
/// the last two bands revert to the legacy defaults.
fn apply_drc(gains: [i16; EQUALIZER_BANDS]) -> [i16; EQUALIZER_BANDS] {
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
    const BAND_DEFAULTS: [i16; EQUALIZER_BANDS] = [0, 0, 0, 0, 0, 0, 0, 0, 0, -120];

    let adjustments = gains.map(|gain| f64::from(gain) / 10.0);
    let lows_subtraction = adjustments[2] * 0.81 * SMALLER_COEFFICIENT;
    let highs_subtraction = adjustments[5] * 0.81 * SMALLER_COEFFICIENT;
    let mut result = BAND_DEFAULTS;
    for (band, coefficients) in BAND_COEFFICIENTS.iter().enumerate() {
        let sum = adjustments
            .iter()
            .take(8)
            .enumerate()
            .fold(0.0, |acc, (index, adjustment)| {
                if (band == 1 || band == 3) && index == 2 {
                    acc - lows_subtraction
                } else if (band == 4 || band == 6) && index == 5 {
                    acc - highs_subtraction
                } else {
                    acc + adjustment * coefficients[index]
                }
            });
        result[band] = (sum / 10.0 * 10.0).round() as i16;
    }
    result.map(|gain| gain.clamp(crate::EQUALIZER_MIN_GAIN, crate::EQUALIZER_MAX_GAIN))
}

/// Reads one channel's curve. A band block that starts with the absent marker
/// reports no curve.
fn equalizer_setting(
    body: &[u8],
    layout: &DualLayout,
    bands_offset: usize,
) -> Option<EqualizerSetting> {
    let preset: [u8; 2] = body
        .get(layout.equalizer_preset..layout.equalizer_preset + 2)?
        .try_into()
        .ok()?;
    let bands: [u8; EQUALIZER_BANDS] = body
        .get(bands_offset..bands_offset + EQUALIZER_BANDS)?
        .try_into()
        .ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

fn case_battery(body: &[u8], layout: &DualLayout) -> Result<Option<u8>, ModelError> {
    let raw = *body
        .get(layout.case_battery)
        .ok_or(ModelError::IncompleteState)?;
    battery_percent(raw, layout.case_battery_scale, layout.case_battery_offset)
}

/// Reads the auto power off pair. An unrecognized flag or a duration index
/// outside the model's table is not reported as a confirmed value.
fn auto_power_off(body: &[u8], layout: &DualLayout) -> Option<AutoPowerOff> {
    let enabled = match *body.get(layout.auto_power_off)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let duration = *body.get(layout.auto_power_off + 1)?;
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

fn gaming_mode(body: &[u8], layout: &DualLayout) -> Option<bool> {
    match *body.get(layout.gaming_mode?)? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn tws_status(body: &[u8], layout: &DualLayout) -> Option<TwsStatus> {
    // An unrecognized host or connected byte is reported as unknown instead of
    // being defaulted, so a TWS-dependent write is not confirmed from it.
    let host = *body.get(layout.tws_status)?;
    let connected = *body.get(layout.tws_status + 1)?;
    Some(TwsStatus {
        host: match host {
            0 => HostDevice::Left,
            1 => HostDevice::Right,
            _ => return None,
        },
        connected: match connected {
            0 => Some(false),
            1 => Some(true),
            _ => return None,
        },
    })
}

/// Decodes the six-button TWS-aware block in [`DualButton::ALL`] order.
fn decode_buttons(body: &[u8], layout: &DualLayout) -> Option<DualButtonConfiguration> {
    let width = if layout.button_enabled_flags { 2 } else { 1 };
    let block = body.get(layout.buttons..layout.buttons + DualButton::ALL.len() * width)?;
    let mut bytes = [0; 12];
    bytes[..block.len()].copy_from_slice(block);
    Some(DualButtonConfiguration::new(
        bytes,
        layout.button_enabled_flags,
    ))
}

fn ambient_sound_mode_cycle(body: &[u8], layout: &DualLayout) -> AmbientSoundModeCycleState {
    let byte = body[layout.ambient_cycle];
    if layout.tws_cycle {
        // The legacy TWS cycle keeps the connected modes in the low nibble.
        AmbientSoundModeCycleState::Tws {
            enabled: AmbientSoundModeCycle::decode(byte & 0x0f),
            disconnected: AmbientSoundModeCycle::decode(byte >> 4),
        }
    } else {
        AmbientSoundModeCycleState::Shared(AmbientSoundModeCycle::decode(byte))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EQUALIZER_MAX_GAIN, EQUALIZER_MIN_GAIN};

    const LAYOUT: DualLayout = DualLayout {
        state_length: 40,
        confirmed_lengths: &[40],
        battery: 2,
        battery_scale: 5,
        tws_status: 0,
        firmware: 6,
        equalizer_preset: 32,
        equalizer_bands: 34,
        age_range: Some(54),
        hear_id: 55,
        case_battery: 37,
        case_battery_scale: 5,
        case_battery_offset: 0,
        sound_modes: 0,
        ambient_cycle: 1,
        tws_cycle: false,
        auto_power_off: 38,
        buttons: 2,
        button_enabled_flags: true,
        gaming_mode: None,
        sound_mode_tail: None,
        submode: SubmodeLayout::Single,
        ldac: None,
        touch_tone: None,
        wearing_detection: None,
        wearing_tone: None,
        dual_connections: None,
        surround_sound: None,
    };

    #[test]
    fn reads_the_cycle_bits_from_the_low_three_bits() {
        assert_eq!(
            AmbientSoundModeCycle::decode(0b101),
            AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: false,
                normal: true,
            }
        );
        assert_eq!(
            AmbientSoundModeCycle::decode(0),
            AmbientSoundModeCycle {
                noise_canceling: false,
                transparency: false,
                normal: false,
            }
        );
    }

    #[test]
    fn the_sport_model_keeps_a_fixed_sound_mode_tail() {
        let layout = DualLayout {
            sound_mode_tail: Some(0xff),
            ..LAYOUT
        };
        assert_eq!(
            sound_mode_write(
                SoundMode::Transparency,
                [0x02, 0x30, 0, 0, 1, 0x36],
                &layout
            ),
            Ok([0x01, 0x30, 0, 0, 1, 0xff])
        );
        assert_eq!(
            sound_mode_write(
                SoundMode::AirplaneMode,
                [0x02, 0x30, 0, 0, 1, 0x36],
                &layout
            ),
            Err(ModelError::InvalidSoundModeWrite)
        );
    }

    #[test]
    fn the_space_model_keeps_every_other_sound_mode_byte() {
        assert_eq!(
            sound_mode_write(SoundMode::NoiseCanceling, [0x02, 0x30, 0, 0, 1, 3], &LAYOUT),
            Ok([0x00, 0x30, 0, 0, 1, 3])
        );
    }

    /// The A3952 legacy `MigrationSteps` requirement tree, used by the ordered
    /// migration tests. It mirrors the derive on the A3952 `SoundModes`.
    const A3952_LAYOUT: DualLayout = DualLayout {
        submode: SubmodeLayout::A3952Migration,
        ..LAYOUT
    };

    #[test]
    fn single_submode_write_changes_only_the_requested_field() {
        // The block carries an unknown adaptive nibble (`F`) and an unexposed
        // tail byte (`AA`); every unrequested byte must be echoed exactly.
        let block = [0x02, 0x3f, 0x00, 0x01, 0x02, 0xaa];
        for (setting, expected) in [
            (
                ExtendedSoundModeSetting::Transparency(crate::TransparencyMode::VocalMode),
                [0x02, 0x3f, 0x01, 0x01, 0x02, 0xaa],
            ),
            (
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Manual),
                [0x02, 0x3f, 0x00, 0x00, 0x02, 0xaa],
            ),
            (
                ExtendedSoundModeSetting::ManualNoiseCanceling(1),
                [0x02, 0x1f, 0x00, 0x01, 0x02, 0xaa],
            ),
            (
                ExtendedSoundModeSetting::WindNoiseSuppression(true),
                [0x02, 0x3f, 0x00, 0x01, 0x03, 0xaa],
            ),
        ] {
            assert_eq!(
                submode_write_target(setting, block, &LAYOUT),
                Ok(Some(expected)),
                "{setting:?}"
            );
        }
        // A redundant request writes nothing.
        assert_eq!(
            submode_write_target(
                ExtendedSoundModeSetting::Transparency(crate::TransparencyMode::FullyTransparent),
                [0x02, 0x30, 0x00, 0x01, 0x00, 0x00],
                &LAYOUT
            ),
            Ok(None)
        );
    }

    #[test]
    fn single_submode_write_keeps_or_fixes_the_tail_by_model() {
        let sport = DualLayout {
            sound_mode_tail: Some(0xff),
            ..LAYOUT
        };
        let target = submode_write_target(
            ExtendedSoundModeSetting::ManualNoiseCanceling(2),
            [0x00, 0x32, 0x01, 0x00, 0x00, 0x12],
            &sport,
        )
        .expect("documented change")
        .expect("the request changes a field");
        // The legacy writer of the A3968 replaces the unexposed tail with FF.
        assert_eq!(target, [0x00, 0x22, 0x01, 0x00, 0x00, 0xff]);
    }

    #[test]
    fn a3952_migration_refuses_unknown_control_bytes() {
        let blocks = [
            ([0x07, 0x30, 0, 0, 1, 1], "ambient sound mode"),
            ([0, 0x30, 5, 0, 1, 1], "transparency mode"),
            ([0, 0x30, 0, 3, 1, 1], "noise canceling mode"),
            ([0, 0x00, 0, 0, 1, 1], "manual noise canceling"),
            ([0, 0x34, 0, 0, 1, 1], "adaptive noise canceling"),
        ];
        for (block, field) in blocks {
            assert_eq!(
                submode_write_steps(
                    ExtendedSoundModeSetting::ManualNoiseCanceling(1),
                    block,
                    &A3952_LAYOUT
                ),
                Err(ModelError::UnknownSoundModeField(field)),
                "{field}"
            );
        }
    }

    #[test]
    fn a3952_migration_writes_the_legacy_ordered_steps() {
        // The recorded A3952 block is [Normal, manual 3 / adaptive 0,
        // FullyTransparent, Manual, wind detected, unknown 1]. The expected
        // frames follow the requirement tree: transparency requires the
        // transparency ambient mode, so the ordered path enters it, changes the
        // field and returns to the measured ambient mode.
        let block = [0x02, 0x30, 0x00, 0x00, 0x01, 0x01];
        assert_eq!(
            submode_write_steps(
                ExtendedSoundModeSetting::Transparency(crate::TransparencyMode::VocalMode),
                block,
                &A3952_LAYOUT
            ),
            Ok(vec![
                [0x01, 0x30, 0x00, 0x00, 0x01, 0x01],
                [0x01, 0x30, 0x01, 0x00, 0x01, 0x01],
                [0x02, 0x30, 0x01, 0x00, 0x01, 0x01],
            ])
        );
        assert_eq!(
            submode_write_target(
                ExtendedSoundModeSetting::Transparency(crate::TransparencyMode::VocalMode),
                block,
                &A3952_LAYOUT
            ),
            Ok(Some([0x02, 0x30, 0x01, 0x00, 0x01, 0x01]))
        );
        // A field whose parent chain is not met from the normal ambient mode is
        // reached through the required noise-canceling mode and then restored.
        assert_eq!(
            submode_write_steps(
                ExtendedSoundModeSetting::ManualNoiseCanceling(1),
                block,
                &A3952_LAYOUT
            ),
            Ok(vec![
                [0x00, 0x30, 0x00, 0x00, 0x01, 0x01],
                [0x00, 0x10, 0x00, 0x00, 0x01, 0x01],
                [0x02, 0x10, 0x00, 0x00, 0x01, 0x01],
            ])
        );
        // Wind suppression requires one of the processed ambient modes.
        assert_eq!(
            submode_write_steps(
                ExtendedSoundModeSetting::WindNoiseSuppression(true),
                [0x02, 0x30, 0x00, 0x00, 0x00, 0x01],
                &A3952_LAYOUT
            ),
            Ok(vec![
                [0x01, 0x30, 0x00, 0x00, 0x00, 0x01],
                [0x01, 0x30, 0x00, 0x00, 0x01, 0x01],
                [0x02, 0x30, 0x00, 0x00, 0x01, 0x01],
            ])
        );
    }

    #[test]
    fn submode_matching_reads_only_documented_values() {
        let block = [0x00, 0x32, 0x01, 0x00, 0x02, 0xff];
        assert!(submode_matches(
            ExtendedSoundModeSetting::Transparency(crate::TransparencyMode::VocalMode),
            block
        ));
        assert!(submode_matches(
            ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Manual),
            block
        ));
        assert!(submode_matches(
            ExtendedSoundModeSetting::ManualNoiseCanceling(3),
            block
        ));
        assert!(submode_matches(
            ExtendedSoundModeSetting::WindNoiseSuppression(false),
            block
        ));
        assert!(!submode_matches(
            ExtendedSoundModeSetting::ManualNoiseCanceling(4),
            block
        ));
        assert!(!submode_matches(
            ExtendedSoundModeSetting::Transportation(crate::TransportationMode::Plane),
            block
        ));
    }

    /// The shared rounding vector in tenths of a decibel.
    const ROUNDING_VECTOR: [i16; EQUALIZER_BANDS] = [56, -50, -33, 37, -112, -4, 126, -14, 0, -120];
    /// Independent expectations of the divide-then-scale rounding step.
    const ROUNDED_VECTOR: [i16; EQUALIZER_BANDS] = [9, -8, -5, 14, -18, -1, 21, -9, 0, -120];

    #[test]
    fn rounding_vector_uses_the_divide_then_scale_step() {
        // Band 6 accumulates to 20.499999999999996. Dividing by ten and
        // multiplying by ten turns it into 20.5, which rounds to 21. A direct
        // round would give 20; this records arithmetic, not a device fault.
        let rounded = apply_drc(ROUNDING_VECTOR);
        assert_eq!(rounded, ROUNDED_VECTOR);
        assert_eq!(rounded[6], 21);
    }

    #[test]
    fn zero_curve_keeps_the_two_hidden_band_defaults() {
        assert_eq!(
            apply_drc([0; EQUALIZER_BANDS]),
            [0, 0, 0, 0, 0, 0, 0, 0, 0, -120]
        );
    }

    #[test]
    fn shared_range_bounds_are_preserved() {
        assert_eq!(
            apply_drc([EQUALIZER_MIN_GAIN; EQUALIZER_BANDS]),
            [-10, -6, -7, -7, -7, -7, -7, -13, 0, -120]
        );
        assert_eq!(
            apply_drc([EQUALIZER_MAX_GAIN; EQUALIZER_BANDS]),
            [11, 7, 8, 8, 8, 8, 8, 14, 0, -120]
        );
    }

    #[test]
    fn hidden_band_inputs_are_replaced_with_the_defaults() {
        let mut curve = ROUNDING_VECTOR;
        curve[8] = 100;
        curve[9] = 100;
        assert_eq!(apply_drc(curve), ROUNDED_VECTOR);
    }

    #[test]
    fn results_are_clamped_to_the_shared_range() {
        assert_eq!(
            apply_drc([i16::MAX; EQUALIZER_BANDS]),
            [134, 134, 134, 134, 134, 134, 134, 134, 0, -120]
        );
        assert_eq!(
            apply_drc([i16::MIN; EQUALIZER_BANDS]),
            [-120, -120, -120, -120, -120, -120, -120, -120, 0, -120]
        );
    }
}
