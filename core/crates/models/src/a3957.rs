//! A3957 (Liberty 5) driver taken from the legacy `devices/soundcore/a3957` driver.
//!
//! Body offsets are the legacy parser's positions in the `01 01` state body.

use crate::{
    BatteryLevels, DeviceState, EqualizerSetting, FirmwareVersion, ModelDriver, ModelError,
    RedactedSerial, SettingsSnapshot, SoundMode, SoundModeControls, auto_power_off_fields,
    battery_charging, battery_percent, canonical_band_bytes, decode_flag, host_device,
};

/// Body length of the measured A3957 pilot state.
pub const STATE_LENGTH: usize = 154;
/// Body offset of the ambient sound mode cycle bit flags.
pub const A3957_AMBIENT_SOUND_MODE_CYCLE: usize = 118;
/// Body offsets of the sound-mode controls in the measured layout.
pub const A3957_SOUND_MODE_FIELDS: std::ops::Range<usize> = 119..126;
/// Body offset of the wearing-tone flag.
pub const A3957_WEARING_TONE: usize = 127;
/// Body offset of the low-battery prompt flag.
pub const A3957_LOW_BATTERY_PROMPT: usize = 128;
/// Body offset of the LDAC flag.
pub const A3957_LDAC: usize = 129;
/// Body offset of the dual-connections flag.
pub const A3957_DUAL_CONNECTIONS: usize = 130;
/// Body offsets of the auto power off flag and duration index.
pub const A3957_AUTO_POWER_OFF: std::ops::Range<usize> = 131..133;
/// Body offsets of the high-volume limiter enable, level and refresh rate.
pub const A3957_LIMIT_HIGH_VOLUME: std::ops::Range<usize> = 133..136;
/// Body offset of the sound leak compensation flag.
pub const A3957_SOUND_LEAK_COMPENSATION: usize = 143;
/// Body offset of the wearing-detection flag.
pub const A3957_WEARING_DETECTION: usize = 144;
/// Body offset of the touch-tone flag.
pub const A3957_TOUCH_TONE: usize = 145;
/// Body offset of the measured gaming-mode flag.
pub const A3957_GAMING_MODE: usize = 146;
/// Body offsets of the equalizer preset id in the measured layout.
pub const A3957_EQUALIZER_PRESET: std::ops::Range<usize> = 38..40;
/// Body offsets of the first equalizer channel in the measured layout.
pub const A3957_EQUALIZER_BANDS: std::ops::Range<usize> = 40..50;
/// Body offsets of the second equalizer channel in the measured layout.
pub const A3957_EQUALIZER_RIGHT_BANDS: std::ops::Range<usize> = 50..60;
/// Number of equalizer bands the driver exposes from the ten-band curve.
pub const VISIBLE_EQUALIZER_BANDS: usize = 8;

const SOUND_MODE: usize = A3957_SOUND_MODE_FIELDS.start;
const BATTERY_SCALE: u8 = 10;
/// The measured battery scale counts from one, so raw level zero is one tenth.
const BATTERY_OFFSET: u8 = 1;
const CASE_BATTERY: usize = 37;
/// Body offsets of the two hear-id adjustment channels.
const HEAR_ID_VOLUME: std::ops::Range<usize> = 62..82;
/// Body offsets of the big-endian hear-id timestamp.
const HEAR_ID_TIME: std::ops::Range<usize> = 82..86;
/// Body offset of the hear-id type.
const HEAR_ID_TYPE: usize = 86;
/// Body offsets of the two hear-id custom adjustment channels.
const HEAR_ID_CUSTOM: std::ops::Range<usize> = 87..107;
/// Body offsets of the two-byte favorite music genre.
const HEAR_ID_GENRE: std::ops::Range<usize> = 107..109;
/// Length of the documented `03 87` equalizer body.
const EQUALIZER_WRITE_LENGTH: usize = 114;

/// Reads the model-specific serial from the measured state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if !has_confirmed_layout(body) {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[16..32])
}

/// Whether the body has the one state layout measured for this model.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if !state_serial(body)?.identifies(ModelDriver::A3957) {
        return Err(ModelError::UnknownModel);
    }
    let sound_mode = SoundMode::decode(body[SOUND_MODE])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    let (equalizer_left, equalizer_right) = equalizer_channels(body);
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3957,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[2], BATTERY_SCALE, BATTERY_OFFSET)?,
            right: battery_percent(body[3], BATTERY_SCALE, BATTERY_OFFSET)?,
            case: battery_percent(body[CASE_BATTERY], BATTERY_SCALE, BATTERY_OFFSET)?,
        },
        battery_charging: None,
        battery_charging_left: Some(battery_charging(body[4])),
        battery_charging_right: Some(battery_charging(body[5])),
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::A3957(
            body[A3957_SOUND_MODE_FIELDS.clone()]
                .try_into()
                .map_err(|_| ModelError::IncompleteState)?,
        )),
        equalizer: equalizer_left,
        equalizer_left,
        equalizer_right,
        tws_connected: decode_flag(body[1]),
        host_device: host_device(body),
        buttons: None,
        family_buttons: crate::a3957_buttons(body),
        touch_tone: decode_flag(body[A3957_TOUCH_TONE]),
        side_tone: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        gaming_mode: gaming_mode(body),
        auto_power_off: auto_power_off_fields(&body[A3957_AUTO_POWER_OFF]),
        case_features: None,
        spatial_audio: None,
        sound_leak_compensation: decode_flag(body[A3957_SOUND_LEAK_COMPENSATION]),
        surround_sound: None,
        touch_lock: None,
        case_language: None,
        press_sensitivity: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        ldac: None,
        voice_prompt: None,
        wearing_detection: decode_flag(body[A3957_WEARING_DETECTION]),
        dual_connections: decode_flag(body[A3957_DUAL_CONNECTIONS]),
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[6..11])?,
        firmware_right: FirmwareVersion::parse(&body[11..16])?,
        firmware_case: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot {
            ambient_sound_mode_cycle: Some(crate::AmbientSoundModeCycle::decode(
                body[A3957_AMBIENT_SOUND_MODE_CYCLE],
            )),
            ldac: decode_flag(body[A3957_LDAC]),
            wearing_tone: decode_flag(body[A3957_WEARING_TONE]),
            low_battery_prompt: decode_flag(body[A3957_LOW_BATTERY_PROMPT]),
            limit_high_volume: body.get(A3957_LIMIT_HIGH_VOLUME).and_then(|bytes| {
                let [enabled, db_limit, refresh_rate]: [u8; 3] = bytes.try_into().ok()?;
                Some(crate::LimitHighVolume {
                    enabled: decode_flag(enabled)?,
                    db_limit,
                    refresh_rate: crate::VolumeLimitRefreshRate::decode(refresh_rate)?,
                })
            }),
            ..SettingsSnapshot::default()
        },
        paired: None,
    })
}

/// Reads the gaming-mode flag only for the two documented values.
fn gaming_mode(body: &[u8]) -> Option<bool> {
    match body.get(A3957_GAMING_MODE) {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    }
}

/// Reads both equalizer channels of the measured stereo curve.
fn equalizer_channels(body: &[u8]) -> (Option<EqualizerSetting>, Option<EqualizerSetting>) {
    let Some(preset_id) = body
        .get(A3957_EQUALIZER_PRESET)
        .and_then(|bytes| <[u8; 2]>::try_from(bytes).ok())
    else {
        return (None, None);
    };
    (
        equalizer_channel(body, preset_id, &A3957_EQUALIZER_BANDS),
        equalizer_channel(body, preset_id, &A3957_EQUALIZER_RIGHT_BANDS),
    )
}

/// Reads the eight exposed bands of one channel of the ten-band curve. A
/// channel that starts with the absent marker reports no curve.
fn equalizer_channel(
    body: &[u8],
    preset_id: [u8; 2],
    offsets: &std::ops::Range<usize>,
) -> Option<EqualizerSetting> {
    let bands: [u8; VISIBLE_EQUALIZER_BANDS] = body
        .get(offsets.clone())?
        .get(..VISIBLE_EQUALIZER_BANDS)?
        .try_into()
        .ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    let mut volume_adjustments = [0; crate::EQUALIZER_BANDS];
    for (gain, byte) in volume_adjustments.iter_mut().zip(bands) {
        *gain = EqualizerSetting::band_gain(byte);
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments,
    })
}

/// Builds the legacy `06 81` step for an ambient-mode transition.
///
/// The seven-byte body echoes the confirmed measured controls and only the
/// ambient byte changes. The legacy migration planner treats this as a root
/// transition, so one step reaches the target.
///
/// A control byte the legacy structures cannot re-encode unchanged is refused
/// instead of being replaced by its documented default: writing the default
/// would silently change a setting the caller did not ask to change.
pub fn ambient_sound_mode_write(mode: SoundMode, controls: [u8; 7]) -> Result<[u8; 7], ModelError> {
    if mode == SoundMode::AirplaneMode {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    let mut body = validated_controls(controls)?;
    body[0] = mode.wire();
    Ok(body)
}

/// Validates the measured seven-byte sound-mode control block of a write.
///
/// The legacy structures decode each field into its documented set before
/// serializing it again. An out-of-range byte would therefore be written back
/// as a different, known value; the write is refused instead so neighbouring
/// settings keep their measured bytes.
fn validated_controls(controls: [u8; 7]) -> Result<[u8; 7], ModelError> {
    let [
        ambient,
        manual_adaptive,
        transparency,
        noise_canceling,
        wind,
        // The adaptive sensitivity byte is raw: the legacy structures carry it
        // without interpreting it, so every value is echoed unchanged.
        _sensitivity,
        transportation,
    ] = controls;
    if ambient > 2 {
        return Err(ModelError::UnknownSoundModeField("ambient sound mode"));
    }
    if !(1..=5).contains(&(manual_adaptive >> 4)) {
        return Err(ModelError::UnknownSoundModeField(
            "manual noise canceling strength",
        ));
    }
    if manual_adaptive & 0x0f > 2 {
        return Err(ModelError::UnknownSoundModeField(
            "adaptive noise canceling strength",
        ));
    }
    if transparency > 1 {
        return Err(ModelError::UnknownSoundModeField("transparency mode"));
    }
    if noise_canceling > 2 {
        return Err(ModelError::UnknownSoundModeField("noise canceling mode"));
    }
    if wind > 0b11 {
        return Err(ModelError::UnknownSoundModeField("wind noise"));
    }
    if !matches!(transportation, 0 | 3) {
        return Err(ModelError::UnknownSoundModeField("transportation mode"));
    }
    Ok(controls)
}

/// The legacy migration fields in declaration order.
///
/// The wire block packs manual and adaptive strength into one byte and stores
/// transportation last. Keeping the legacy field order here also preserves the
/// planner's successor order, which determines the frames of a tied shortest
/// path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MigrationState([u8; 8]);

impl MigrationState {
    /// Reads the measured control block the migration starts from.
    ///
    /// The migration echoes every field it does not change, so a block with an
    /// unknown byte is refused before any step is planned.
    fn from_controls(controls: [u8; 7]) -> Result<Self, ModelError> {
        let [
            ambient,
            strength,
            transparency,
            noise_canceling,
            wind,
            sensitivity,
            transportation,
        ] = validated_controls(controls)?;
        Ok(Self([
            ambient,
            transparency,
            noise_canceling,
            strength & 0x0f,
            strength >> 4,
            transportation,
            wind,
            sensitivity,
        ]))
    }

    fn controls(self) -> [u8; 7] {
        [
            self.0[0],
            (self.0[4] << 4) | self.0[3],
            self.0[1],
            self.0[2],
            self.0[6],
            self.0[7],
            self.0[5],
        ]
    }

    fn with_change(self, setting: crate::ExtendedSoundModeSetting) -> Result<Self, ModelError> {
        let (index, value) =
            submode_change(setting, self.0[6]).ok_or(ModelError::InvalidSoundModeWrite)?;
        let mut target = self;
        target.0[index] = value;
        Ok(target)
    }
}

const WIND_DETECTED: u8 = 0b10;

/// Describes the updated migration field for each selectable Liberty 5 sub-mode.
const fn submode_change(setting: crate::ExtendedSoundModeSetting, wind: u8) -> Option<(usize, u8)> {
    use crate::{ExtendedSoundModeSetting, NoiseCancelingMode, TransportationMode};

    Some(match setting {
        ExtendedSoundModeSetting::Transparency(value) => (1, value.wire()),
        ExtendedSoundModeSetting::NoiseCanceling(
            value @ (NoiseCancelingMode::Manual | NoiseCancelingMode::Transportation),
        ) => (2, value.wire()),
        ExtendedSoundModeSetting::ManualNoiseCanceling(level @ 1..=5) => (4, level),
        ExtendedSoundModeSetting::Transportation(
            value @ (TransportationMode::Plane | TransportationMode::Car),
        ) => (5, value.wire()),
        ExtendedSoundModeSetting::WindNoiseSuppression(enabled) => {
            (6, (wind & WIND_DETECTED) | enabled as u8)
        }
        _ => return None,
    })
}

/// Whether the legacy driver allows selecting this Liberty 5 sub-mode.
pub const fn supports_submode(setting: crate::ExtendedSoundModeSetting) -> bool {
    submode_change(setting, 0).is_some()
}

/// The detector bit is read-only and can change between the pre-read and read-back.
pub fn writable_controls_match(mut observed: [u8; 7], mut expected: [u8; 7]) -> bool {
    observed[4] &= !WIND_DETECTED;
    expected[4] &= !WIND_DETECTED;
    observed == expected
}

// Parent indexes and accepted parent values mirror MigrationSteps on the legacy
// SoundModes structure. Children retain declaration order.
const MIGRATION_REQUIREMENTS: [Option<(usize, &[u8])>; 8] = [
    None,
    Some((0, &[1])),
    Some((0, &[0])),
    Some((2, &[1])),
    Some((2, &[0])),
    Some((2, &[2])),
    Some((0, &[0, 1])),
    Some((2, &[1])),
];
const MIGRATION_CHILDREN: [&[usize]; 8] = [&[1, 2, 6], &[], &[3, 4, 5, 7], &[], &[], &[], &[], &[]];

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
    if current.0[0] != target.0[0] {
        reachable.push((0, target.0[0]));
    }
    inner(0, current, target, &mut reachable);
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
pub fn submode_write_target(
    setting: crate::ExtendedSoundModeSetting,
    controls: [u8; 7],
) -> Result<[u8; 7], ModelError> {
    MigrationState::from_controls(controls)?
        .with_change(setting)
        .map(MigrationState::controls)
}

/// Builds the ordered `06 81` steps for one Liberty 5 sub-mode change.
pub fn submode_write_steps(
    setting: crate::ExtendedSoundModeSetting,
    controls: [u8; 7],
) -> Result<Vec<[u8; 7]>, ModelError> {
    let from = MigrationState::from_controls(controls)?;
    let to = from.with_change(setting)?;
    if from == to {
        return Ok(Vec::new());
    }
    let mut path = pathfinding::directed::bfs::bfs_bidirectional(
        &from,
        &to,
        |current| migration_successors(current, &to),
        |current| migration_successors(current, &from),
    )
    .ok_or(ModelError::InvalidSoundModeWrite)?;
    path.remove(0);
    Ok(path.into_iter().map(MigrationState::controls).collect())
}

/// The value reported in the requested Liberty 5 control field.
pub fn submode_observed(
    setting: crate::ExtendedSoundModeSetting,
    controls: [u8; 7],
) -> Option<crate::ExtendedSoundModeSetting> {
    use crate::{
        ExtendedSoundModeSetting as Setting, NoiseCancelingMode, TransparencyMode,
        TransportationMode,
    };

    match setting {
        Setting::Transparency(_) => {
            TransparencyMode::decode(controls[2]).map(Setting::Transparency)
        }
        Setting::NoiseCanceling(_) => {
            NoiseCancelingMode::decode(ModelDriver::A3957, controls[3]).map(Setting::NoiseCanceling)
        }
        Setting::ManualNoiseCanceling(_) => {
            let level = controls[1] >> 4;
            (1..=5)
                .contains(&level)
                .then_some(Setting::ManualNoiseCanceling(level))
        }
        Setting::Transportation(_) => match controls[6] {
            0 => Some(Setting::Transportation(TransportationMode::Plane)),
            3 => Some(Setting::Transportation(TransportationMode::Car)),
            _ => None,
        },
        Setting::WindNoiseSuppression(_) => {
            Some(Setting::WindNoiseSuppression(controls[4] & 1 != 0))
        }
        _ => None,
    }
}

pub fn wind_detected(controls: [u8; 7]) -> bool {
    controls[4] & WIND_DETECTED != 0
}

/// Builds the documented `03 87` equalizer write from a fresh state response.
///
/// The body carries the requested curve, the state's hear-id block with hear id
/// disabled, and the driver-compensated active curve.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable()
        || setting.volume_adjustments[VISIBLE_EQUALIZER_BANDS..]
            .iter()
            .any(|gain| *gain != 0)
    {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if !has_confirmed_layout(state) {
        return Err(ModelError::IncompleteState);
    }
    let bands = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    body.extend_from_slice(&state[HEAR_ID_GENRE]);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&[0, 0]);
    // The driver never enables hear id on a write.
    body.push(0);
    for channel in state[HEAR_ID_VOLUME].chunks(10) {
        body.extend_from_slice(&hear_id_channel_bytes(channel, false));
    }
    body.extend_from_slice(&state[HEAR_ID_TIME]);
    body.push(match state[HEAR_ID_TYPE] {
        0..=2 => state[HEAR_ID_TYPE],
        _ => 0,
    });
    for channel in state[HEAR_ID_CUSTOM].chunks(10) {
        body.extend_from_slice(&hear_id_channel_bytes(channel, false));
    }
    // Both channels carry the same requested curve; the driver interleaves it
    // with zero bytes for the compensated block.
    for _ in 0..2 {
        for band in bands {
            body.extend_from_slice(&[band, 0]);
        }
    }
    body.extend_from_slice(&[0, 0]);
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

/// Re-encodes one hear-id channel, keeping the driver's absent-channel marker.
fn hear_id_channel_bytes(
    channel: &[u8],
    zero_last_byte_when_absent: bool,
) -> [u8; crate::EQUALIZER_BANDS] {
    if channel.first() == Some(&u8::MAX) {
        let mut bytes = [u8::MAX; crate::EQUALIZER_BANDS];
        if zero_last_byte_when_absent {
            bytes[crate::EQUALIZER_BANDS - 1] = 0;
        }
        bytes
    } else {
        canonical_band_bytes(channel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measured `01 01` body from the legacy driver's
    /// `with_liberty5_packet_from_issue_226` test, with the serial replaced by a
    /// synthetic model-prefixed value.
    const STATE: &[u8] = include_bytes!("../../../data/a3957-pilot-state.bin");

    fn state_body(fixture: &[u8]) -> &[u8] {
        &fixture[9..fixture.len() - 1]
    }

    #[test]
    fn reads_the_measured_state_with_its_charging_formats() {
        let state = decode_state(state_body(STATE)).expect("measured A3957 state");
        assert_eq!(state.model, ModelDriver::A3957);
        // The measured scale is ten levels counted from one.
        assert_eq!(state.battery.left, Some(90));
        assert_eq!(state.battery.right, Some(90));
        assert_eq!(state.battery.case, Some(30));
        assert_eq!(
            state.firmware_left.map(|v| v.to_string()),
            Some("03.90".into())
        );
        assert_eq!(
            state.firmware_right.map(|v| v.to_string()),
            Some("03.90".into())
        );
        assert_eq!(state.sound_mode, Some(SoundMode::NoiseCanceling));
        assert_eq!(state.gaming_mode, Some(false));
        assert_eq!(state.tws_connected, Some(true));
        assert_eq!(
            state.settings.ambient_sound_mode_cycle,
            Some(crate::AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: false,
            })
        );
        assert_eq!(
            state.auto_power_off,
            Some(crate::AutoPowerOff {
                enabled: true,
                duration: 2,
            })
        );
        assert_eq!(state.wearing_detection, Some(true));
        assert_eq!(state.dual_connections, Some(true));
        assert_eq!(state.settings.low_battery_prompt, Some(true));
        assert_eq!(state.settings.wearing_tone, Some(true));
        // The capture reports the first channel and leaves the second absent.
        let expected = Some(EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; crate::EQUALIZER_BANDS],
        });
        assert_eq!(state.equalizer, expected);
        assert_eq!(state.equalizer_left, expected);
        assert_eq!(state.equalizer_right, None);
    }

    #[test]
    fn charging_formats_use_the_ten_level_offset() {
        let mut body = state_body(STATE).to_vec();
        body[2] = 0;
        body[3] = 9;
        body[37] = u8::MAX;
        let state = decode_state(&body).expect("documented charging values");
        assert_eq!(state.battery.left, Some(10));
        assert_eq!(state.battery.right, Some(100));
        assert_eq!(state.battery.case, None);

        // One level above the ten-level scale before the offset is not a
        // documented level, so the state must not be accepted for writes.
        body[2] = 10;
        body[37] = 2;
        assert_eq!(decode_state(&body), Err(ModelError::InvalidBattery));
    }

    #[test]
    fn ambient_write_is_the_legacy_single_step() {
        let controls: [u8; 7] = state_body(STATE)[A3957_SOUND_MODE_FIELDS.clone()]
            .try_into()
            .unwrap();
        assert_eq!(controls, [0, 0x50, 0, 0, 0, 0, 0]);
        assert_eq!(
            ambient_sound_mode_write(SoundMode::Transparency, controls),
            Ok([1, 0x50, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            ambient_sound_mode_write(SoundMode::Normal, controls),
            Ok([2, 0x50, 0, 0, 0, 0, 0])
        );
        assert_eq!(
            ambient_sound_mode_write(SoundMode::AirplaneMode, controls),
            Err(ModelError::InvalidSoundModeWrite)
        );
        // Every other measured control is echoed exactly as it was read.
        assert_eq!(
            ambient_sound_mode_write(SoundMode::Transparency, [0, 0x52, 1, 2, 1, 3, 3]),
            Ok([1, 0x52, 1, 2, 1, 3, 3])
        );
        // An unknown control byte is not rewritten as its documented default:
        // the write is refused before any frame can change a setting.
        for (controls, field) in [
            ([3, 0x50, 0, 0, 0, 0, 0], "ambient sound mode"),
            ([0, 0x07, 0, 0, 0, 0, 0], "manual noise canceling strength"),
            (
                [0, 0x53, 0, 0, 0, 0, 0],
                "adaptive noise canceling strength",
            ),
            ([0, 0x50, 2, 0, 0, 0, 0], "transparency mode"),
            ([0, 0x50, 0, 3, 0, 0, 0], "noise canceling mode"),
            ([0, 0x50, 0, 0, 4, 0, 0], "wind noise"),
            ([0, 0x50, 0, 0, 0, 0, 1], "transportation mode"),
        ] {
            assert_eq!(
                ambient_sound_mode_write(SoundMode::Transparency, controls),
                Err(ModelError::UnknownSoundModeField(field)),
                "{controls:?}"
            );
        }
    }

    #[test]
    fn submode_migration_echoes_measured_controls_and_refuses_unknown_ones() {
        use crate::{ExtendedSoundModeSetting, NoiseCancelingMode, TransportationMode};

        let manual_controls = [0, 0x50, 1, 0, 2, 4, 0];
        // The current noise-canceling mode already admits a manual strength, so
        // one step reaches it and every other measured byte stays untouched.
        assert_eq!(
            submode_write_steps(
                ExtendedSoundModeSetting::ManualNoiseCanceling(3),
                manual_controls
            ),
            Ok(vec![[0, 0x30, 1, 0, 2, 4, 0]])
        );
        let transportation_controls = [0, 0x50, 1, 2, 2, 4, 0];
        assert_eq!(
            submode_write_steps(
                ExtendedSoundModeSetting::Transportation(TransportationMode::Car),
                transportation_controls
            ),
            Ok(vec![[0, 0x50, 1, 2, 2, 4, 3]])
        );
        assert_eq!(
            submode_write_target(
                ExtendedSoundModeSetting::Transportation(TransportationMode::Car),
                transportation_controls
            ),
            Ok([0, 0x50, 1, 2, 2, 4, 3])
        );
        // An unknown neighbour byte refuses the whole transition before any
        // step is planned, so the migration cannot rewrite it as a known value.
        assert_eq!(
            submode_write_steps(
                ExtendedSoundModeSetting::ManualNoiseCanceling(3),
                [0, 0x50, 1, 3, 2, 4, 0]
            ),
            Err(ModelError::UnknownSoundModeField("noise canceling mode"))
        );
        assert_eq!(
            submode_write_target(
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Manual),
                [0, 0x00, 1, 0, 2, 4, 0]
            ),
            Err(ModelError::UnknownSoundModeField(
                "manual noise canceling strength"
            ))
        );
        // The wind detector bit is read-only but documented and stays allowed.
        assert_eq!(
            submode_write_steps(
                ExtendedSoundModeSetting::ManualNoiseCanceling(3),
                [0, 0x50, 1, 0, 3, 4, 0]
            ),
            Ok(vec![[0, 0x30, 1, 0, 3, 4, 0]])
        );
    }

    #[test]
    fn reads_the_documented_sound_settings() {
        // The legacy test asserts these values from the same capture: ambient
        // noise canceling, manual strength 5, manual noise canceling, wind
        // suppression off and transportation plane.
        let state = decode_state(state_body(STATE)).expect("measured A3957 state");
        let Some(crate::SoundModeControls::A3957(controls)) = state.sound_mode_controls else {
            panic!("the measured state carries its seven sound-mode bytes");
        };
        assert_eq!(controls[0], 0);
        assert_eq!(controls[1] >> 4, 5);
        assert_eq!(controls[3], 0);
        assert_eq!(controls[4] & 1, 0);
        assert_eq!(controls[6], 0);
    }

    #[test]
    fn rejects_a_state_with_another_serial_prefix() {
        let mut body = state_body(STATE).to_vec();
        body[16..32].copy_from_slice(b"3953TEST00000000");
        assert_eq!(decode_state(&body), Err(ModelError::UnknownModel));
    }

    #[test]
    fn undocumented_gaming_flags_are_unavailable() {
        let mut body = state_body(STATE).to_vec();
        body[A3957_GAMING_MODE] = 2;
        assert_eq!(decode_state(&body).unwrap().gaming_mode, None);
        body[A3957_GAMING_MODE] = 1;
        assert_eq!(decode_state(&body).unwrap().gaming_mode, Some(true));
    }

    #[test]
    fn unknown_additional_setting_bytes_stay_unavailable() {
        let mut body = state_body(STATE).to_vec();
        body[A3957_TOUCH_TONE] = 2;
        body[A3957_SOUND_LEAK_COMPENSATION] = 2;
        body[A3957_LIMIT_HIGH_VOLUME.start] = 2;
        let state = decode_state(&body).expect("the remaining state stays readable");
        assert_eq!(state.touch_tone, None);
        assert_eq!(state.sound_leak_compensation, None);
        assert_eq!(state.settings.limit_high_volume, None);
        assert_eq!(
            state.touch_tone_write(false),
            Err(ModelError::InvalidTouchToneWrite)
        );
        assert_eq!(
            state.sound_leak_compensation_write(true),
            Err(ModelError::InvalidSoundLeakCompensationWrite)
        );
        body[A3957_LIMIT_HIGH_VOLUME.start] = 0;
        body[A3957_LIMIT_HIGH_VOLUME.end - 1] = 3;
        assert_eq!(
            decode_state(&body).unwrap().settings.limit_high_volume,
            None
        );
    }

    #[test]
    fn equalizer_write_echoes_the_captured_hear_id_block() {
        let state = state_body(STATE);
        let setting = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [60, -60, 60, -60, 60, -60, 60, -60, 0, 0],
        };
        let body = equalizer_write_body(setting, state).expect("documented equalizer write");
        assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
        assert_eq!(body[0..2], [0xfe, 0xfe]);
        // The captured genre, then the requested curve for the first ten bands.
        assert_eq!(body[2..4], [0, 0]);
        assert_eq!(
            body[4..24],
            [
                180, 60, 180, 60, 180, 60, 180, 60, 120, 120, 180, 60, 180, 60, 180, 60, 180, 60,
                120, 120,
            ]
        );
        assert_eq!(body[24..27], [0, 0, 0]);
        // The captured hear-id channels, timestamp and type follow unchanged.
        assert_eq!(body[27..37], canonical_band_bytes(&state[62..72]));
        assert_eq!(body[37..47], canonical_band_bytes(&state[72..82]));
        assert_eq!(body[47..51], state[82..86]);
        assert_eq!(body[51], state[86]);
        assert_eq!(body[52..62], canonical_band_bytes(&state[87..97]));
        assert_eq!(body[62..72], canonical_band_bytes(&state[97..107]));
        // The active curve repeats for both channels, interleaved with zeros.
        let interleaved = [
            180, 0, 60, 0, 180, 0, 60, 0, 180, 0, 60, 0, 180, 0, 60, 0, 120, 0, 120, 0,
        ];
        assert_eq!(body[72..92], interleaved);
        assert_eq!(body[92..112], interleaved);
        assert_eq!(body[112..], [0, 0]);
    }

    #[test]
    fn equalizer_write_rejects_unexposed_bands_and_short_states() {
        let state = state_body(STATE);
        let mut unexposed = [0i16; crate::EQUALIZER_BANDS];
        unexposed[VISIBLE_EQUALIZER_BANDS] = 1;
        assert_eq!(
            equalizer_write_body(
                EqualizerSetting {
                    preset_id: 0,
                    volume_adjustments: unexposed,
                },
                state,
            ),
            Err(ModelError::InvalidEqualizerWrite)
        );
        assert_eq!(
            equalizer_write_body(
                EqualizerSetting {
                    preset_id: 0,
                    volume_adjustments: [0; crate::EQUALIZER_BANDS],
                },
                &state[..STATE_LENGTH - 1],
            ),
            Err(ModelError::IncompleteState)
        );
    }
}
