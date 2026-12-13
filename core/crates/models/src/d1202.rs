//! Driver for the earbuds that share the legacy `D1202` driver.
//!
//! The layouts and every command body come from
//! `lib/src/devices/soundcore/d1202/` and its packet builders. The measured
//! bodies and their provenance are documented in `core/data/README.md`.
//!
//! Both public codes report the same four-digit model number `1202` in the
//! state serial, so the wire format names the family but not the code. The code
//! is selected from the recorded Soundcore RFCOMM service UUID, which is
//! connection metadata rather than a protocol response.

use std::ops::Range;

use crate::{
    AutoPowerOff, BatteryLevels, DISABLED_ACTION, DeviceState, EqualizerSetting, FamilyButton,
    FamilyButtonConfiguration, FamilyButtonStatus, FirmwareVersion, HostDevice, LimitHighVolume,
    ModelDriver, ModelError, RedactedSerial, SettingsSnapshot, SoundMode, SoundModeControls,
    SpatialAudioCommand, SpatialAudioMode, SpatialAudioState, SpatialAudioWrite,
    VolumeLimitRefreshRate, battery_charging, battery_percent, decode_flag,
};

/// Body length of both measured state layouts.
pub const STATE_LENGTH: usize = 152;
/// Body length parsed by the legacy state parser; the measured bodies carry
/// thirteen trailing bytes the legacy parser ignores.
const PARSED_LENGTH: usize = 139;
/// The state serial the family reports; both public codes use the same value.
pub const MODEL_NUMBER: &[u8; 4] = b"1202";
/// Body offsets of the state serial.
pub const SERIAL: Range<usize> = 16..32;
/// Body offsets of the equalizer preset id in the measured state layout.
pub const EQUALIZER_PRESET: Range<usize> = 38..40;
/// Body offsets of the first equalizer channel in the measured state layout.
pub const EQUALIZER_BANDS: Range<usize> = 40..50;
/// Body offsets of the second equalizer channel in the measured state layout.
///
/// Both measured captures report only the first channel; the second block is
/// the absent marker. The equalizer write still fills both blocks.
pub const EQUALIZER_RIGHT_BANDS: Range<usize> = 50..60;
/// Body offset of the ambient sound mode.
pub const SOUND_MODE: usize = 119;
/// Body offsets of the remaining sound-mode controls.
pub const SOUND_MODE_CONTROLS: Range<usize> = 120..127;
/// Body offsets of the resumed sound-mode controls.
pub const SOUND_MODE_FIELDS: Range<usize> = SOUND_MODE..SOUND_MODE_CONTROLS.end;
/// Body offsets of the auto power off value.
pub const AUTO_POWER_OFF: Range<usize> = 132..134;
/// Body offsets of the spatial audio setting.
pub const SPATIAL_AUDIO: Range<usize> = 137..139;
/// Body offsets of the hear-id favorite music genre.
pub const HEAR_ID_GENRE: Range<usize> = 107..109;
/// Body offset of the hear-id enabled flag, immediately before the reported
/// hear-id curve.
const HEAR_ID_ENABLED: usize = 61;
const HEAR_ID_VOLUME: Range<usize> = 62..82;
const HEAR_ID_TIME: Range<usize> = 82..86;
const HEAR_ID_TYPE: usize = 86;
const HEAR_ID_CUSTOM: Range<usize> = 87..107;
/// The hear-id type whose custom curve becomes the active curve.
const HEAR_ID_TYPE_CUSTOM: u8 = 1;
/// The hear-id type reported by the initial measurement.
const HEAR_ID_TYPE_INITIAL: u8 = 0;
/// The hear-id type whose volume curve becomes the active curve.
const HEAR_ID_TYPE_FAVORITE_MUSIC_GENRE: u8 = 2;
const TWS_HOST: usize = 0;
const TWS_CONNECTED: usize = 1;
const BATTERY_LEVELS: Range<usize> = 2..4;
const FIRMWARE_LEFT: Range<usize> = 6..11;
const FIRMWARE_RIGHT: Range<usize> = 11..16;
const CASE_BATTERY: usize = 37;
/// Body offsets of the eight one-byte button action entries.
///
/// This is the legacy `ButtonStatusCollection<8>` block: each byte packs the
/// action used while both earbuds are connected into the low nibble and the
/// action used while they are separated into the high nibble. The legacy
/// registration has no separate enabled-flag byte, so the disabled sentinel
/// `0xF` in the selected nibble is the disabled state.
pub const BUTTONS: Range<usize> = 110..118;
/// The eight press buttons in the legacy registration order.
pub const BUTTON_ORDER: [FamilyButton; 8] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
];
/// Body offset of the touch-tone flag.
pub const TOUCH_TONE: usize = 128;
/// Body offset of the low battery prompt flag.
pub const LOW_BATTERY_PROMPT: usize = 129;
/// Body offset of the LDAC flag.
pub const LDAC: usize = 130;
/// Body offset of the multipoint enabled flag.
pub const DUAL_CONNECTIONS: usize = 131;
/// Body offsets of the high-volume limit fields.
pub const LIMIT_HIGH_VOLUME: Range<usize> = 134..137;
/// Ten-step battery scale with a one-step offset.
const BATTERY_SCALE: (u8, u8) = (10, 1);
/// Length of the measured equalizer write body.
pub const EQUALIZER_WRITE_LENGTH: usize = 114;

/// The family's equalizer write command from the legacy packet builder.
pub const EQUALIZER_COMMAND: [u8; 2] = [0x03, 0x87];
/// The family's spatial audio write command from the legacy packet builder.
pub const SPATIAL_AUDIO_COMMAND: [u8; 2] = [0x10, 0x81];
/// Number of entries in the family's ten-to-sixty minute auto power off table.
pub const AUTO_POWER_OFF_DURATION_COUNT: u8 = 4;

/// Recorded Soundcore RFCOMM service UUID of the P31i (`D1202`) driver.
///
/// The value is the one recorded by the inherited device faker research
/// configuration; it shares the vendor prefix and the four-digit model number
/// with the R60i NC value below.
pub const D1202_SERVICE_ID: [u8; 16] = [
    0x0c, 0xf1, 0x2d, 0x31, 0xfa, 0xc3, 0x45, 0x53, 0xbd, 0x80, 0xd6, 0x83, 0x2e, 0x7d, 0x12, 0x02,
];
/// Recorded Soundcore RFCOMM service UUID of the R60i NC (`D1202C`) driver.
///
/// The value is recorded in the inherited device faker research configuration
/// and is confirmed by the Windows discovery log of a physical R60i NC
/// reported in upstream OpenSCQ30 issue #350.
pub const D1202C_SERVICE_ID: [u8; 16] = [
    0x0c, 0xf1, 0x2d, 0x31, 0xfa, 0xc3, 0x45, 0x53, 0xbd, 0x80, 0xd6, 0x83, 0x2e, 0x71, 0x20, 0x2c,
];

/// Selects the family code from the recorded connection metadata.
pub fn identify_service(service: &[u8; 16]) -> Option<ModelDriver> {
    if *service == D1202_SERVICE_ID {
        Some(ModelDriver::D1202)
    } else if *service == D1202C_SERVICE_ID {
        Some(ModelDriver::D1202C)
    } else {
        None
    }
}

/// Returns the recorded service UUID of a family code.
pub fn service_id(model: ModelDriver) -> Option<[u8; 16]> {
    match model {
        ModelDriver::D1202 => Some(D1202_SERVICE_ID),
        ModelDriver::D1202C => Some(D1202C_SERVICE_ID),
        _ => None,
    }
}

/// Reads the state serial shared by both public codes.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < SERIAL.end {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

/// Whether the state body is the measured full capture of either code.
pub fn has_confirmed_layout(body: &[u8]) -> bool {
    body.len() == STATE_LENGTH
}

/// Whether both public codes report this serial.
pub fn serial_is_family(serial: &RedactedSerial<'_>) -> bool {
    serial.starts_with(MODEL_NUMBER)
}

pub fn decode_state(model: ModelDriver, body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !serial_is_family(&state_serial(body)?) {
        return Err(ModelError::UnknownModel);
    }
    let host_device = match body[TWS_HOST] {
        0 => HostDevice::Left,
        1 => HostDevice::Right,
        _ => return Err(ModelError::InvalidStateValue),
    };
    let sound_mode = SoundMode::decode(body[SOUND_MODE])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    let controls: [u8; 7] = body[SOUND_MODE_CONTROLS]
        .try_into()
        .map_err(|_| ModelError::IncompleteState)?;
    let tws_connected = match body[TWS_CONNECTED] {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let equalizer_left = equalizer_setting(body, EQUALIZER_BANDS.clone());
    let equalizer_right = equalizer_setting(body, EQUALIZER_RIGHT_BANDS.clone());
    let dual_connections = match body[DUAL_CONNECTIONS] {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let ldac = decode_flag(body[LDAC]);
    let touch_tone = decode_flag(body[TOUCH_TONE]);
    let low_battery_prompt = decode_flag(body[LOW_BATTERY_PROMPT]);
    let limit_high_volume = limit_high_volume(body);
    Ok(DeviceState {
        model,
        battery: BatteryLevels {
            device: None,
            left: battery_percent(body[BATTERY_LEVELS.start], BATTERY_SCALE.0, BATTERY_SCALE.1)?,
            right: battery_percent(
                body[BATTERY_LEVELS.start + 1],
                BATTERY_SCALE.0,
                BATTERY_SCALE.1,
            )?,
            case: battery_percent(body[CASE_BATTERY], BATTERY_SCALE.0, BATTERY_SCALE.1)?,
        },
        battery_charging: None,
        battery_charging_left: Some(battery_charging(body[BATTERY_LEVELS.start + 2])),
        battery_charging_right: Some(battery_charging(body[BATTERY_LEVELS.start + 3])),
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::D1202(controls)),
        equalizer: equalizer_left.or(equalizer_right),
        equalizer_left,
        equalizer_right,
        tws_connected,
        host_device: Some(host_device),
        buttons: None,
        family_buttons: family_buttons(model, body),
        touch_tone,
        side_tone: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        gaming_mode: None,
        auto_power_off: auto_power_off(body),
        case_features: None,
        spatial_audio: spatial_audio(body),
        sound_leak_compensation: None,
        surround_sound: None,
        touch_lock: None,
        case_language: None,
        press_sensitivity: None,
        ldac,
        voice_prompt: None,
        wearing_detection: None,
        dual_connections,
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        listening_mode: None,
        default_listening_mode: None,
        noise_canceling: None,
        sleep_audio: None,
        firmware_device: None,
        firmware_left: FirmwareVersion::parse(&body[FIRMWARE_LEFT])?,
        firmware_right: FirmwareVersion::parse(&body[FIRMWARE_RIGHT])?,
        firmware_case: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot {
            ldac,
            low_battery_prompt,
            limit_high_volume,
            ..SettingsSnapshot::default()
        },
        paired: None,
    })
}

/// Reads one equalizer channel. A block that starts with the absent marker
/// reports no curve.
fn equalizer_setting(body: &[u8], bands: Range<usize>) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; 10] = body.get(bands)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads the eight one-byte button action entries.
///
/// The legacy registration uses `EnabledFlagKind::None` with a
/// `TwsLowBits` action byte, so an entry has no separate enabled flag and the
/// disabled state is the `0xF` sentinel in the selected half. A half that is
/// neither the sentinel nor an action of that button's legacy table cannot
/// confirm a write, so only that button is reported as unknown: the other
/// buttons stay readable and writable.
fn family_buttons(model: ModelDriver, body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let bytes = body.get(BUTTONS)?;
    let mut buttons = FamilyButtonConfiguration::new();
    for (button, byte) in BUTTON_ORDER.into_iter().zip(bytes) {
        let status = FamilyButtonStatus::tws_low_bits(None, *byte);
        let known = |action: u8| {
            action == DISABLED_ACTION
                || model
                    .family_button_actions(button)
                    .is_some_and(|actions| actions.contains(&action))
        };
        if known(status.connected_action) && known(status.disconnected_action) {
            buttons.set(button, status);
        }
    }
    Some(buttons)
}

/// Reads the spatial audio setting.
///
/// An unrecognized enable flag or mode leaves the whole setting unknown. The
/// legacy structure clamps an unrecognized field to its default, but a clamped
/// value would make an unknown field confirm a request for the default. The
/// family has no stage variant, so the shared control reports it as absent.
fn spatial_audio(body: &[u8]) -> Option<SpatialAudioState> {
    let enabled = match body[SPATIAL_AUDIO.start] {
        0 => false,
        1 => true,
        _ => return None,
    };
    Some(SpatialAudioState {
        enabled,
        mode: spatial_audio_mode(body[SPATIAL_AUDIO.start + 1])?,
        music_mode: None,
    })
}

/// Reads the family's measured spatial-audio mode byte.
fn spatial_audio_mode(byte: u8) -> Option<SpatialAudioMode> {
    match byte {
        0 => Some(SpatialAudioMode::Music),
        2 => Some(SpatialAudioMode::Movie),
        3 => Some(SpatialAudioMode::Gaming),
        _ => None,
    }
}

/// The family's measured spatial-audio mode byte.
fn spatial_audio_mode_wire(mode: SpatialAudioMode) -> Option<u8> {
    match mode {
        SpatialAudioMode::Music => Some(0),
        SpatialAudioMode::Movie => Some(2),
        SpatialAudioMode::Gaming => Some(3),
        SpatialAudioMode::Podcast => None,
    }
}

/// Reads the high-volume limit. An unrecognized enable byte or refresh rate
/// leaves the whole setting unknown, so an unknown field cannot confirm a
/// request for a known one.
fn limit_high_volume(body: &[u8]) -> Option<LimitHighVolume> {
    let [enabled, db_limit, refresh_rate] = body.get(LIMIT_HIGH_VOLUME)?.try_into().ok()?;
    Some(LimitHighVolume {
        enabled: decode_flag(enabled)?,
        db_limit,
        refresh_rate: VolumeLimitRefreshRate::decode(refresh_rate)?,
    })
}

/// Reads auto power off only when both the flag and the duration index are
/// recognized. An unparsed field is not reported as a confirmed value.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let enabled = match *body.get(AUTO_POWER_OFF.start)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let duration = *body.get(AUTO_POWER_OFF.start + 1)?;
    if duration >= AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// Builds the eight-byte sound-mode write from the fresh state's controls.
pub fn ambient_sound_mode_write(mode: SoundMode, controls: [u8; 7]) -> Result<[u8; 8], ModelError> {
    if mode == SoundMode::AirplaneMode {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    let mut body = [0; 8];
    body[0] = mode.wire();
    body[1..].copy_from_slice(&controls);
    Ok(body)
}

/// The value the measured seven-byte block reports for one managed field.
///
/// The legacy structures decode the manual noise-canceling strength through
/// their 1..=5 clamp and the adaptive strength as a named enum, so an adaptive
/// byte outside the three documented values reports the enum's default, exactly
/// as the legacy parser does. The booleans require the two documented bytes.
pub fn managed_value(controls: [u8; 7], field: crate::ManagedSoundModeField) -> Option<u8> {
    use crate::ManagedSoundModeField as Field;
    match field {
        Field::ManualNoiseCanceling => Some((controls[0] >> 4).clamp(1, 5)),
        // The legacy `AdaptiveNoiseCancelingNamedStrength::from_byte` maps an
        // unrecognized byte to its default, `Weak`.
        Field::AdaptiveNoiseCancelingLevel => Some(match controls[0] & 0x0f {
            known @ 0..=2 => known,
            _ => 0,
        }),
        Field::TransparencyMode => (controls[1] <= 1).then_some(controls[1]),
        Field::NoiseCancelingMode => (controls[2] <= 2).then_some(controls[2]),
        Field::WindNoiseSuppression => Some(controls[3] & 1),
        Field::MultiSceneNoiseCanceling => (controls[5] <= 2).then_some(controls[5]),
        Field::RealTimeAdaptiveNoiseCanceling => (controls[6] <= 1).then_some(controls[6]),
        Field::ManualTransparency => None,
    }
}

/// Builds the family's sound-mode body with one managed field changed.
///
/// Every other byte of the seven-byte block is echoed from the confirmed state;
/// the wind byte keeps its detection bit. A field the block does not report, or
/// a value outside the family's documented values, is a typed refusal before any
/// frame.
pub fn managed_write(
    mode: SoundMode,
    controls: [u8; 7],
    field: crate::ManagedSoundModeField,
    value: u8,
) -> Result<[u8; 8], ModelError> {
    use crate::ManagedSoundModeField as Field;
    let mut controls = controls;
    match field {
        Field::ManualNoiseCanceling if (1..=5).contains(&value) => {
            controls[0] = (value << 4) | (controls[0] & 0x0f);
        }
        Field::TransparencyMode if value <= 1 => controls[1] = value,
        Field::NoiseCancelingMode if value <= 2 => controls[2] = value,
        Field::WindNoiseSuppression if value <= 1 => {
            controls[3] = (controls[3] & !1) | value;
        }
        Field::MultiSceneNoiseCanceling if value <= 2 => controls[5] = value,
        Field::RealTimeAdaptiveNoiseCanceling if value <= 1 => controls[6] = value,
        _ => return Err(ModelError::InvalidSoundModeWrite),
    }
    ambient_sound_mode_write(mode, controls)
}

/// Builds the measured equalizer write from a fresh state response.
///
/// The write carries both channels, re-encodes the state's hear-id fields the
/// way the legacy builder does, and ends with the interleaved active curve the
/// legacy builder emits. The ordinary curve write disables hear-id so the
/// requested curve is in effect; the spatial-audio disable path keeps the
/// reported hear-id state instead.
pub fn equalizer_write_body(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<Vec<u8>, ModelError> {
    equalizer_write_body_with_hear_id(setting, state, false)
}

/// Builds the `03 87` body and chooses the hear-id values it carries.
///
/// `preserve_hear_id` keeps the enable flag reported by the state and reports
/// the hear-id curve as the active curve, matching the legacy state modifier's
/// spatial-audio disable path. Otherwise the flag is cleared and the requested
/// curve is active, matching the ordinary legacy equalizer write.
fn equalizer_write_body_with_hear_id(
    setting: EqualizerSetting,
    state: &[u8],
    preserve_hear_id: bool,
) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let hear_id = HearId::decode(state).ok_or(ModelError::IncompleteState)?;
    let hear_id_enabled = preserve_hear_id && hear_id.is_enabled;
    let bands = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut active: [u8; 2 * crate::EQUALIZER_BANDS] = [0; 2 * crate::EQUALIZER_BANDS];
    if hear_id_enabled {
        let channels = if hear_id.hear_id_type == HEAR_ID_TYPE_CUSTOM {
            &hear_id.custom
        } else {
            &hear_id.volume
        };
        for (index, channel) in channels.iter().enumerate() {
            active[index * crate::EQUALIZER_BANDS..(index + 1) * crate::EQUALIZER_BANDS]
                .copy_from_slice(&hear_id_channel_block(channel));
        }
    } else {
        active[..crate::EQUALIZER_BANDS].copy_from_slice(&bands);
        active[crate::EQUALIZER_BANDS..].copy_from_slice(&bands);
    }
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    body.extend_from_slice(&hear_id.genre.to_le_bytes());
    body.extend_from_slice(&bands);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&[0, 0]);
    body.push(u8::from(hear_id_enabled));
    body.extend(hear_id.volume_bytes());
    body.extend_from_slice(&hear_id.time.to_be_bytes());
    body.push(hear_id.hear_id_type);
    body.extend(hear_id.custom_bytes());
    for band in active {
        body.extend_from_slice(&[band, 0]);
    }
    body.extend_from_slice(&[0, 0]);
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

/// The hear-id block of the measured state layout, decoded the way the legacy
/// parser reads it.
///
/// The legacy `03 87` builder re-encodes these values instead of copying the
/// state bytes. A channel block that starts with `FF` is absent and re-encodes
/// as ten `FF` bytes, a present channel is re-encoded through the legacy band
/// clamp, and an unrecognized hear-id type reads as `Initial`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct HearId {
    is_enabled: bool,
    volume: [Option<[u8; crate::EQUALIZER_BANDS]>; 2],
    time: u32,
    hear_id_type: u8,
    custom: [Option<[u8; crate::EQUALIZER_BANDS]>; 2],
    genre: u16,
}

impl HearId {
    /// Reads the hear-id block from the measured state layout.
    fn decode(state: &[u8]) -> Option<Self> {
        let channel = |start: usize| -> Option<Option<[u8; crate::EQUALIZER_BANDS]>> {
            let block: [u8; crate::EQUALIZER_BANDS] = state
                .get(start..start + crate::EQUALIZER_BANDS)?
                .try_into()
                .ok()?;
            Some(if block[0] == u8::MAX {
                None
            } else {
                Some(block.map(legacy_hear_id_byte))
            })
        };
        Some(Self {
            is_enabled: *state.get(HEAR_ID_ENABLED)? == 1,
            volume: [
                channel(HEAR_ID_VOLUME.start)?,
                channel(HEAR_ID_VOLUME.start + crate::EQUALIZER_BANDS)?,
            ],
            time: u32::from_be_bytes(state.get(HEAR_ID_TIME.clone())?.try_into().ok()?),
            hear_id_type: decode_hear_id_type(*state.get(HEAR_ID_TYPE)?),
            custom: [
                channel(HEAR_ID_CUSTOM.start)?,
                channel(HEAR_ID_CUSTOM.start + crate::EQUALIZER_BANDS)?,
            ],
            genre: u16::from_le_bytes(state.get(HEAR_ID_GENRE.clone())?.try_into().ok()?),
        })
    }

    /// The volume channels as the legacy builder writes them.
    fn volume_bytes(&self) -> impl Iterator<Item = u8> + '_ {
        self.volume.iter().flat_map(hear_id_channel_block)
    }

    /// The custom channels as the legacy builder writes them.
    fn custom_bytes(&self) -> impl Iterator<Item = u8> + '_ {
        self.custom.iter().flat_map(hear_id_channel_block)
    }
}

/// One hear-id channel as the legacy builder writes it: a channel that starts
/// with the absent marker is re-encoded as a block of the marker.
fn hear_id_channel_block(
    channel: &Option<[u8; crate::EQUALIZER_BANDS]>,
) -> [u8; crate::EQUALIZER_BANDS] {
    (*channel).unwrap_or([u8::MAX; crate::EQUALIZER_BANDS])
}

/// Reads the hear-id type the way the legacy parser does: an unrecognized value
/// reports `Initial`.
fn decode_hear_id_type(byte: u8) -> u8 {
    match byte {
        HEAR_ID_TYPE_CUSTOM | HEAR_ID_TYPE_FAVORITE_MUSIC_GENRE => byte,
        _ => HEAR_ID_TYPE_INITIAL,
    }
}

/// Re-encodes one present hear-id band byte the way the legacy parser does.
///
/// The legacy `VolumeAdjustments` decode stores every byte as an adjustment and
/// clamps it to the measured range, so a present block re-encodes a byte above
/// the maximum as the clamped value.
fn legacy_hear_id_byte(byte: u8) -> u8 {
    EqualizerSetting::band_byte(
        EqualizerSetting::band_gain(byte)
            .clamp(crate::EQUALIZER_MIN_GAIN, crate::EQUALIZER_MAX_GAIN),
    )
}

/// Builds the spatial-audio requests for a fresh state response.
///
/// Enabling uses the family's `10 81` command. Disabling follows the legacy
/// state modifier and the official app: it sends the current equalizer
/// configuration with the spatial setting cleared rather than a `10 81` with
/// the enable flag unset. The legacy path keeps the reported hear-id fields,
/// including an enabled HearID, and forces the two invisible equalizer bands to
/// their fixed values, so the same body is built here. The equalizer reset
/// carries no mode, so the legacy path first applies a changed mode with the
/// enabling frame; the second frame is rebuilt by the session from the state
/// that confirms the first one. The family has no stage variant, so a request
/// that names one is refused instead of ignored.
pub fn spatial_audio_commands(
    write: SpatialAudioWrite,
    state: &DeviceState,
    raw_state: &[u8],
) -> Result<Vec<SpatialAudioCommand>, ModelError> {
    let current = state
        .spatial_audio
        .ok_or(ModelError::InvalidSpatialAudioWrite)?;
    if write.music_mode.is_some() {
        return Err(ModelError::InvalidSpatialAudioWrite);
    }
    let mode = write.mode.unwrap_or(current.mode);
    if write.enabled {
        return Ok(vec![spatial_audio_enable_command(mode)?]);
    }
    let mut equalizer = state
        .equalizer
        .ok_or(ModelError::InvalidSpatialAudioWrite)?;
    // The legacy state modifier forces the two invisible bands before sending
    // the equalizer configuration that disables spatial audio.
    equalizer.volume_adjustments[8] = 0;
    equalizer.volume_adjustments[9] = crate::EQUALIZER_MIN_GAIN;
    let disable = SpatialAudioCommand::new(
        EQUALIZER_COMMAND,
        equalizer_write_body_with_hear_id(equalizer, raw_state, true)?,
        SpatialAudioState {
            enabled: false,
            mode,
            music_mode: None,
        },
    );
    if mode == current.mode {
        return Ok(vec![disable]);
    }
    // The second frame is a placeholder built from this state: the session
    // rebuilds it from the state response that confirms the enabling frame.
    Ok(vec![spatial_audio_enable_command(mode)?, disable])
}

/// The family's `10 81` enabling frame for one mode.
fn spatial_audio_enable_command(mode: SpatialAudioMode) -> Result<SpatialAudioCommand, ModelError> {
    let mode_byte = spatial_audio_mode_wire(mode).ok_or(ModelError::InvalidSpatialAudioWrite)?;
    Ok(SpatialAudioCommand::new(
        SPATIAL_AUDIO_COMMAND,
        vec![1, 0, mode_byte],
        SpatialAudioState {
            enabled: true,
            mode,
            music_mode: None,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measured P31i state body from `core/data/d1202-pilot-state.bin`.
    const P31I: &[u8] = include_bytes!("../../../data/d1202-pilot-state.bin");
    /// The measured R60i NC state body from `core/data/d1202c-pilot-state.bin`.
    const R60I: &[u8] = include_bytes!("../../../data/d1202c-pilot-state.bin");

    fn body(fixture: &[u8]) -> &[u8] {
        &fixture[9..fixture.len() - 1]
    }

    #[test]
    fn both_measured_bodies_carry_the_same_model_number() {
        for fixture in [P31I, R60I] {
            let serial = state_serial(body(fixture)).expect("family serial");
            assert!(serial_is_family(&serial));
            assert!(serial.starts_with(MODEL_NUMBER));
        }
    }

    #[test]
    fn equalizer_write_matches_the_legacy_builder_example() {
        // The measured P31i state reports the absent hear-id marker: the builder
        // re-encodes the absent channels as `FF` blocks and the unknown type as
        // `Initial`.
        let state = body(P31I);
        let setting = EqualizerSetting {
            preset_id: 1,
            volume_adjustments: [40, 10, 20, 20, 40, 40, 40, 20, 0, -120],
        };
        let mut expected = vec![0x01, 0x00, 0x00, 0x00];
        let bands = [160, 130, 140, 140, 160, 160, 160, 140, 120, 0];
        expected.extend_from_slice(&bands);
        expected.extend_from_slice(&bands);
        expected.extend_from_slice(&[0, 0, 0]);
        expected.extend_from_slice(&[u8::MAX; 2 * crate::EQUALIZER_BANDS]);
        expected.extend_from_slice(&state[HEAR_ID_TIME]);
        expected.push(HEAR_ID_TYPE_INITIAL);
        expected.extend_from_slice(&[u8::MAX; 2 * crate::EQUALIZER_BANDS]);
        for band in bands {
            expected.extend_from_slice(&[band, 0]);
        }
        for band in bands {
            expected.extend_from_slice(&[band, 0]);
        }
        expected.extend_from_slice(&[0, 0]);
        assert_eq!(expected.len(), EQUALIZER_WRITE_LENGTH);
        assert_eq!(
            equalizer_write_body(setting, state).expect("measured write"),
            expected
        );
    }

    #[test]
    fn equalizer_write_rejects_unrepresentable_gains() {
        let setting = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [135, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        assert_eq!(
            equalizer_write_body(setting, body(P31I)),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    #[test]
    fn absent_hear_id_channels_reencode_as_ten_byte_ff_blocks() {
        // The R60i capture reports absent hear-id channels as `FF` blocks with a
        // zero tail; the legacy builder re-encodes them as ten-byte `FF` blocks.
        let mut state = body(P31I).to_vec();
        for start in [
            HEAR_ID_VOLUME.start,
            HEAR_ID_VOLUME.start + crate::EQUALIZER_BANDS,
            HEAR_ID_CUSTOM.start,
            HEAR_ID_CUSTOM.start + crate::EQUALIZER_BANDS,
        ] {
            state[start..start + crate::EQUALIZER_BANDS].fill(u8::MAX);
            state[start + crate::EQUALIZER_BANDS - 1] = 0;
        }
        let setting = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        let body = equalizer_write_body(setting, &state).expect("measured write");
        assert_eq!(
            body[27..47],
            [u8::MAX; 2 * crate::EQUALIZER_BANDS],
            "the absent volume channels must re-encode as FF blocks"
        );
        assert_eq!(
            body[52..72],
            [u8::MAX; 2 * crate::EQUALIZER_BANDS],
            "the absent custom channels must re-encode as FF blocks"
        );
    }

    #[test]
    fn unknown_hear_id_types_reencode_as_initial() {
        let setting = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        for (type_byte, expected) in [
            (0xFF, HEAR_ID_TYPE_INITIAL),
            (0xFE, HEAR_ID_TYPE_INITIAL),
            (HEAR_ID_TYPE_CUSTOM, HEAR_ID_TYPE_CUSTOM),
            (
                HEAR_ID_TYPE_FAVORITE_MUSIC_GENRE,
                HEAR_ID_TYPE_FAVORITE_MUSIC_GENRE,
            ),
        ] {
            let mut state = body(P31I).to_vec();
            state[HEAR_ID_TYPE] = type_byte;
            let body = equalizer_write_body(setting, &state).expect("measured write");
            assert_eq!(body[51], expected, "hear-id type byte {type_byte:#04X}");
        }
    }

    #[test]
    fn present_hear_id_channels_reencode_through_the_legacy_band_clamp() {
        // The legacy decode stores every present band byte as an adjustment and
        // clamps it to the measured range, so a byte above the maximum
        // re-encodes as the clamped value instead of staying `FF`.
        let mut state = body(P31I).to_vec();
        state[HEAR_ID_VOLUME.start..HEAR_ID_VOLUME.start + crate::EQUALIZER_BANDS]
            .copy_from_slice(&[120, u8::MAX, 120, 120, 120, 120, 120, 120, 120, 120]);
        let setting = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        let body = equalizer_write_body(setting, &state).expect("measured write");
        assert_eq!(body[27], 120);
        assert_eq!(body[28], 254, "the legacy clamp re-encodes FF as 254");
    }
}
