//! Crate-private decoding helpers for the model drivers.

use std::fmt;

use crate::{
    A3947_SOUND_MODE_FIELDS, A3954_AUTO_POWER_OFF, A3954_BUTTON_ACTIONS, A3954_BUTTONS,
    A3954_BUTTONS_MAIN, A3954_BUTTONS_SLIDE, A3954_EQUALIZER_BANDS, A3954_EQUALIZER_BANDS_SECOND,
    A3954_EQUALIZER_PRESET, A3954_EQUALIZER_WRITE_LENGTH, A3954_HEAR_ID_CUSTOM,
    A3954_HEAR_ID_ENABLED, A3954_HEAR_ID_GENRE, A3954_HEAR_ID_TIME, A3954_HEAR_ID_TYPE,
    A3954_HEAR_ID_TYPE_CUSTOM, A3954_HEAR_ID_VOLUME, A3954_LIMIT_HIGH_VOLUME,
    A3954_SLIDE_DOWN_ACTIONS, A3954_SLIDE_UP_ACTIONS, A3954_SPATIAL_AUDIO, A3954_STATE_LENGTH,
    A3954_TWS_CONNECTED, A3955_SOUND_MODE_FIELDS, AutoPowerOff, COMMON_BUTTON_ACTIONS,
    DISABLED_ACTION, EqualizerSetting, ExtendedSoundModes, FamilyButton, FamilyButtonConfiguration,
    FamilyButtonStatus, HostDevice, LimitHighVolume, ModelDriver, ModelError,
    MultiSceneNoiseCanceling, NoiseCancelingMode, SPATIAL_AUDIO_COMMAND, SoundMode,
    SpatialAudioCommand, SpatialAudioMode, SpatialAudioMusicMode, SpatialAudioState,
    TransparencyMode, TransportationMode, VolumeLimitRefreshRate, a3028, a3954_constants,
};

/// Decodes the seven extended sound-mode fields and their ambient mode.
///
/// A byte outside the documented set decodes as `None` where the field is
/// readable, never as a known default: such a value does not confirm a write and
/// cannot satisfy a sub-mode migration requirement. The raw block is retained so
/// a single-step write can echo the fields it does not change. An unrecognized
/// ambient byte leaves the whole state unusable, matching the existing decoder.
pub fn decode_extended_sound_modes(
    model: ModelDriver,
    body: &[u8],
) -> Result<(SoundMode, ExtendedSoundModes), ModelError> {
    let fields = match model {
        ModelDriver::A3947 => A3947_SOUND_MODE_FIELDS,
        ModelDriver::A3955 => A3955_SOUND_MODE_FIELDS,
        _ => return Err(ModelError::UnknownModel),
    };
    let block: [u8; 7] = body
        .get(fields)
        .and_then(|controls| controls.try_into().ok())
        .ok_or(ModelError::IncompleteState)?;
    let mode = match block[0] {
        0 => SoundMode::NoiseCanceling,
        1 => SoundMode::Transparency,
        2 => SoundMode::Normal,
        _ => return Err(ModelError::UnknownSoundMode),
    };
    let (manual_noise_canceling, adaptive_noise_canceling) = match model {
        ModelDriver::A3947 => (
            Some(block[1] >> 4).filter(|level| *level <= 5),
            Some(block[1] & 0x0f).filter(|level| *level <= 5),
        ),
        ModelDriver::A3955 => (
            Some(block[1] >> 4).filter(|level| (1..=5).contains(level)),
            Some(block[1] & 0x0f).filter(|level| (1..=3).contains(level)),
        ),
        _ => (None, None),
    };
    let (environment_detection, transportation_mode, multi_scene, adaptive_sensitivity_level) =
        match model {
            ModelDriver::A3947 => (
                match block[5] {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                },
                TransportationMode::decode(block[6]),
                None,
                None,
            ),
            ModelDriver::A3955 => (
                None,
                None,
                MultiSceneNoiseCanceling::decode(block[6]),
                Some(block[5]),
            ),
            _ => (None, None, None, None),
        };
    Ok((
        mode,
        ExtendedSoundModes {
            block,
            manual_noise_canceling,
            adaptive_noise_canceling,
            transparency_mode: TransparencyMode::decode(block[2]),
            noise_canceling_mode: NoiseCancelingMode::decode(model, block[3]),
            wind_noise_suppression: Some(block[4] & 1 != 0),
            wind_noise_detected: Some(block[4] & 2 != 0),
            environment_detection,
            transportation_mode,
            multi_scene_noise_canceling: multi_scene,
            adaptive_sensitivity_level,
        },
    ))
}

/// Reads both measured A3954 equalizer channels. A channel that starts with the
/// absent marker is unknown; the preset is shared by the two channels.
pub fn a3954_equalizer_channels(
    body: &[u8],
) -> (Option<EqualizerSetting>, Option<EqualizerSetting>) {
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
pub fn a3954_auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let [enabled, duration] = body.get(A3954_AUTO_POWER_OFF)?.try_into().ok()?;
    let enabled = optional_bool(enabled)?;
    (duration < a3028::AUTO_POWER_OFF_DURATION_COUNT).then_some(AutoPowerOff { enabled, duration })
}

/// Reads the A3954 high-volume limiter without treating unknown flags as false.
pub fn a3954_limit_high_volume(body: &[u8]) -> Option<LimitHighVolume> {
    let [enabled, db_limit, refresh_rate] = body.get(A3954_LIMIT_HIGH_VOLUME)?.try_into().ok()?;
    Some(LimitHighVolume {
        enabled: optional_bool(enabled)?,
        db_limit,
        refresh_rate: VolumeLimitRefreshRate::decode(refresh_rate)?,
    })
}

/// The mode byte of the measured A3954 spatial-audio controls.
pub const fn a3954_spatial_audio_mode_wire(mode: SpatialAudioMode) -> u8 {
    match mode {
        SpatialAudioMode::Music => 0,
        SpatialAudioMode::Podcast => 1,
        SpatialAudioMode::Movie => 2,
        SpatialAudioMode::Gaming => 3,
    }
}

const fn a3954_spatial_audio_mode(byte: u8) -> Option<SpatialAudioMode> {
    match byte {
        0 => Some(SpatialAudioMode::Music),
        1 => Some(SpatialAudioMode::Podcast),
        2 => Some(SpatialAudioMode::Movie),
        3 => Some(SpatialAudioMode::Gaming),
        _ => None,
    }
}

/// The A3954 music (stage) byte. The captured state reports zero while spatial
/// audio is off; the legacy parser normalizes that byte to its default `Fixed`,
/// so zero is a known encoding of the fixed mode.
const fn a3954_spatial_audio_music_mode(byte: u8) -> Option<SpatialAudioMusicMode> {
    match byte {
        0 | 1 => Some(SpatialAudioMusicMode::Fixed),
        2 => Some(SpatialAudioMusicMode::HeadTracking),
        _ => None,
    }
}

/// Reads the three A3954 spatial-audio controls when every field is measured.
pub fn a3954_spatial_audio(body: &[u8]) -> Option<SpatialAudioState> {
    let bytes: [u8; 3] = body.get(A3954_SPATIAL_AUDIO)?.try_into().ok()?;
    Some(SpatialAudioState {
        enabled: optional_bool(bytes[0])?,
        mode: a3954_spatial_audio_mode(bytes[2])?,
        music_mode: Some(a3954_spatial_audio_music_mode(bytes[1])?),
    })
}

/// Encodes the `10 81` enable body from the requested measured controls.
pub fn a3954_spatial_audio_enable_command(controls: SpatialAudioState) -> SpatialAudioCommand {
    SpatialAudioCommand::new(
        SPATIAL_AUDIO_COMMAND,
        vec![
            u8::from(controls.enabled),
            controls.music_mode.map_or(0, SpatialAudioMusicMode::wire),
            a3954_spatial_audio_mode_wire(controls.mode),
        ],
        controls,
    )
}

const LIBERTY_PRESS_BUTTONS: [FamilyButton; 8] = [
    FamilyButton::LeftSinglePress,
    FamilyButton::RightSinglePress,
    FamilyButton::LeftDoublePress,
    FamilyButton::RightDoublePress,
    FamilyButton::LeftTriplePress,
    FamilyButton::RightTriplePress,
    FamilyButton::LeftLongPress,
    FamilyButton::RightLongPress,
];

/// Reads Liberty 4's six configurable `[enabled, action]` entries.
///
/// Single and double press occupy body 104..112, four non-configurable
/// long-press bytes follow, and triple press occupies body 116..120. The
/// registration ignores the enabled flags for availability but preserves them
/// in the decoded status. Unknown actions hide only their own gesture.
pub fn a3953_buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let bytes = body.get(104..120)?;
    let mut buttons = FamilyButtonConfiguration::new();
    for (index, button) in LIBERTY_PRESS_BUTTONS[..6].iter().copied().enumerate() {
        let offset = if index < 4 { index * 2 } else { index * 2 + 4 };
        let status = FamilyButtonStatus::tws_low_bits_with_flags(bytes[offset], bytes[offset + 1]);
        if [status.connected_action, status.disconnected_action]
            .into_iter()
            .all(|action| action == DISABLED_ACTION || COMMON_BUTTON_ACTIONS.contains(&action))
        {
            buttons.set(button, status);
        }
    }
    Some(buttons)
}

/// Reads Liberty 5's eight one-byte action entries at body 110..118.
///
/// This layout has no enabled bytes. Each byte packs the connected action into
/// the low nibble and preserves the separated action in the high nibble.
pub fn a3957_buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let bytes = body.get(110..118)?;
    let mut buttons = FamilyButtonConfiguration::new();
    for (button, byte) in LIBERTY_PRESS_BUTTONS.into_iter().zip(bytes) {
        let status = FamilyButtonStatus::tws_low_bits(None, *byte);
        if [status.connected_action, status.disconnected_action]
            .into_iter()
            .all(|action| action == DISABLED_ACTION || COMMON_BUTTON_ACTIONS.contains(&action))
        {
            buttons.set(button, status);
        }
    }
    Some(buttons)
}

/// The action ids the A3954 registration offers for one button.
pub fn a3954_button_actions(button: FamilyButton) -> &'static [u8] {
    match button {
        FamilyButton::LeftSlideUp | FamilyButton::RightSlideUp => A3954_SLIDE_UP_ACTIONS,
        FamilyButton::LeftSlideDown | FamilyButton::RightSlideDown => A3954_SLIDE_DOWN_ACTIONS,
        _ => A3954_BUTTON_ACTIONS,
    }
}

/// Reads the twelve A3954 button action bytes.
///
/// Each byte packs the action used while both earbuds are connected into the
/// low nibble and the action used while they are separated into the high
/// nibble. A half that is neither an assignable action of that button nor the
/// disabled sentinel cannot confirm a write, so only that button is reported
/// as unknown: the other buttons stay readable and writable.
pub fn a3954_buttons(body: &[u8]) -> Option<FamilyButtonConfiguration> {
    let main = body.get(A3954_BUTTONS_MAIN)?;
    let slide = body.get(A3954_BUTTONS_SLIDE)?;
    let mut buttons = FamilyButtonConfiguration::new();
    for (index, button) in A3954_BUTTONS.into_iter().enumerate() {
        let byte = if index < main.len() {
            main[index]
        } else {
            slide[index - main.len()]
        };
        let status = FamilyButtonStatus::tws_low_bits(None, byte);
        let known = |action: u8| {
            action == DISABLED_ACTION || a3954_button_actions(button).contains(&action)
        };
        if known(status.connected_action) && known(status.disconnected_action) {
            buttons.set(button, status);
        }
    }
    Some(buttons)
}

/// Builds the measured A3954 equalizer write from the current state.
///
/// The write repeats the requested curve on both channels, carries the state's
/// hear-id fields with hear-id disabled so the curve takes effect, and ends with
/// the active curve interleaved with zeroes. Both earbuds must be connected for
/// the legacy driver to expose the curve, so a state that reports only one
/// earbud rejects the write before transmission.
pub fn a3954_equalizer_write_body(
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
pub fn a3954_spatial_audio_disable_body(state: &[u8]) -> Result<Vec<u8>, ModelError> {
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

pub fn a3954_state_serial_is_recognized(body: &[u8]) -> bool {
    let Some(serial) = body.get(a3954_constants::A3954_STATE_SERIAL) else {
        return false;
    };
    // The published capture keeps the serial as ASCII zeroes.
    serial.iter().all(|byte| *byte == b'0')
        || RedactedSerial::parse(serial).is_ok_and(|serial| serial.identifies(ModelDriver::A3954))
}

pub struct RedactedSerial<'a>(&'a [u8; 16]);

impl<'a> RedactedSerial<'a> {
    pub(crate) fn parse(bytes: &'a [u8]) -> Result<Self, ModelError> {
        let bytes: &[u8; 16] = bytes.try_into().map_err(|_| ModelError::InvalidIdentity)?;
        if !bytes.iter().all(u8::is_ascii_alphanumeric) {
            return Err(ModelError::InvalidIdentity);
        }
        Ok(Self(bytes))
    }

    pub(crate) fn identifies(&self, model: ModelDriver) -> bool {
        let code = model.code().as_bytes();
        self.0.starts_with(code) || self.0.starts_with(&code[1..])
    }

    /// Whether the serial starts with an ASCII prefix.
    pub(crate) fn starts_with(&self, prefix: &[u8]) -> bool {
        self.0.starts_with(prefix)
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

/// Reads one measured flag byte only when it is one of the measured values.
///
/// The legacy parsers treat every non-one byte as `false`; an unrecognized value
/// is not a confirmed setting for a write, so it stays unknown instead.
pub fn optional_bool(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads a battery charging byte the way the legacy `IsBatteryCharging` parser
/// does: only the value one is charging, and every other value is not charging.
///
/// The legacy setting handler publishes this flag as information, never as a
/// write, so the measured mapping is the reported value rather than an unknown
/// byte: a device that reports a non-one charging byte reports "not charging".
pub const fn battery_charging(byte: u8) -> bool {
    byte == 1
}

/// Reads the leading TWS host-device byte the legacy `HostDevice` parser decodes.
///
/// A byte outside the two measured sides stays unknown instead of naming a host
/// the device did not report; the legacy parser would reject the whole state,
/// while the modular core keeps the rest of the confirmed state readable.
pub fn host_device(body: &[u8]) -> Option<HostDevice> {
    match body.first().copied() {
        Some(0) => Some(HostDevice::Left),
        Some(1) => Some(HostDevice::Right),
        _ => None,
    }
}

pub fn battery_percent(raw: u8, scale: u8, offset: u8) -> Result<Option<u8>, ModelError> {
    if raw == u8::MAX {
        return Ok(None);
    }
    let step = raw.checked_add(offset).ok_or(ModelError::InvalidBattery)?;
    if step > scale {
        return Err(ModelError::InvalidBattery);
    }
    Ok(Some((u16::from(step) * 100 / u16::from(scale)) as u8))
}
