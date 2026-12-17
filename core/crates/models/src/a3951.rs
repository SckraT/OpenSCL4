//! Soundcore Liberty Air 2 Pro (A3951).
//!
//! The state carries two battery levels, a two-channel eight-band equalizer
//! configuration, the custom hear-id block, the button configuration, the sound
//! modes, the side tone, wearing detection and the touch tone. The driver reads
//! the LDAC state with a separate `01 7F` request and writes the LDAC flag with
//! `01 FF`, confirming it with the dedicated `01 7F` read and a fresh `01 01`
//! snapshot. The legacy registration also writes the touch-tone (`01 83`) and
//! wearing-detection (`01 81`) flags, which a fresh state read confirms from
//! body offsets 83 and 82.

use crate::{
    AmbientNoiseCancelingMode, DeviceState, EqualizerSetting, EqualizerWrite, ModelDriver,
    ModelError, SoundMode, SoundModeControls, TransparencyMode, decode_flag, separate_identity,
};

/// Body length of the derived A3951 state without optional fields.
///
/// The fixed fields end with the touch-tone flag; the optional hear-id preset
/// index and the new battery levels follow it.
pub const STATE_LENGTH: usize = 84;
/// Body length with the optional hear-id preset.
pub const STATE_LENGTH_WITH_HEAR_ID_PRESET: usize = 86;
/// Body length with the optional hear-id preset and new battery levels.
pub const STATE_LENGTH_WITH_NEW_BATTERY: usize = 88;
/// Body offset of the side tone flag.
///
/// The legacy driver parses the byte but registers no side-tone setting, so the
/// new core publishes it read-only.
pub const SIDE_TONE: usize = 81;
/// Body offset of the wearing-detection flag.
pub const WEARING_DETECTION: usize = 82;
/// Body offset of the touch-tone flag.
pub const TOUCH_TONE: usize = 83;

/// The transparency sub-modes the A3951 legacy registration offers: fully
/// transparent (`0`) and vocal mode (`1`).
pub const TRANSPARENCY_MODES: [u8; 2] = [0, 1];
/// The noise-canceling sub-modes the A3951 legacy registration offers:
/// transport (`0`), outdoor (`1`), indoor (`2`) and custom (`3`).
pub const NOISE_CANCELING_MODES: [u8; 4] = [0, 1, 2, 3];
/// The typed transparency sub-modes in the legacy registration order.
pub const AMBIENT_TRANSPARENCY_MODES: &[TransparencyMode] = &[
    TransparencyMode::FullyTransparent,
    TransparencyMode::VocalMode,
];
/// The typed noise-canceling sub-modes in the legacy `AvailableSoundModes`
/// order: Transport, Indoor, Outdoor and the A3951-only Custom mode.
pub const AMBIENT_NOISE_CANCELING_MODES: &[AmbientNoiseCancelingMode] = &[
    AmbientNoiseCancelingMode::Transport,
    AmbientNoiseCancelingMode::Indoor,
    AmbientNoiseCancelingMode::Outdoor,
    AmbientNoiseCancelingMode::Custom,
];
/// Highest custom noise-canceling level; `255` is the absent marker.
pub const CUSTOM_NOISE_CANCELING_MAX: u8 = 10;

/// The typed sound-mode fields of a confirmed A3951 state.
///
/// `custom_noise_canceling` is `None` for the wire absence marker `0xFF` and
/// `Some(0)` for a real zero level. Keeping the distinction in the typed state
/// prevents unrelated writes from replacing the marker with a zero level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A3951SoundModes {
    /// Reported ambient sound mode.
    pub ambient_sound_mode: SoundMode,
    /// Reported noise-canceling sub-mode.
    pub noise_canceling_mode: AmbientNoiseCancelingMode,
    /// Reported transparency sub-mode.
    pub transparency_mode: TransparencyMode,
    /// Reported custom noise-canceling level (`0..=10`), or `None` for `0xFF`.
    pub custom_noise_canceling: Option<u8>,
}

/// Decodes the four sound-mode bytes into the A3951 typed state.
///
/// The decoder's legacy clamp already limits non-marker levels to `0..=10`;
/// this function still rejects an out-of-range byte instead of defaulting it.
pub fn typed_sound_modes(
    ambient_sound_mode: SoundMode,
    controls: [u8; 4],
) -> Option<A3951SoundModes> {
    let [ambient, noise_canceling, transparency, custom] = controls;
    if ambient != ambient_sound_mode.wire() {
        return None;
    }
    let custom_noise_canceling = match custom {
        0..=CUSTOM_NOISE_CANCELING_MAX => Some(custom),
        u8::MAX => None,
        _ => return None,
    };
    Some(A3951SoundModes {
        ambient_sound_mode,
        noise_canceling_mode: AmbientNoiseCancelingMode::decode(noise_canceling)?,
        transparency_mode: TransparencyMode::decode(transparency)?,
        custom_noise_canceling,
    })
}

fn validate_sound_mode_block(block: [u8; 4]) -> bool {
    let [ambient, noise_canceling, transparency, custom] = block;
    matches!(ambient, 0..=2)
        && noise_canceling <= 3
        && transparency <= 1
        && (custom <= CUSTOM_NOISE_CANCELING_MAX || custom == u8::MAX)
}

/// Builds the legacy ordered `06 81` bodies for an A3951 noise-canceling
/// sub-mode change.
pub fn noise_canceling_write_steps(
    block: [u8; 4],
    target: AmbientNoiseCancelingMode,
) -> Result<Vec<[u8; 4]>, ModelError> {
    if !validate_sound_mode_block(block) {
        return Err(ModelError::InvalidNoiseCancelingModeWrite);
    }
    let [ambient, noise_canceling, transparency, custom] = block;
    if noise_canceling == target.wire() {
        return Ok(Vec::new());
    }
    let body = |ambient: u8, noise_canceling: u8| [ambient, noise_canceling, transparency, custom];
    if ambient == SoundMode::NoiseCanceling.wire() {
        return Ok(vec![body(ambient, target.wire())]);
    }
    Ok(vec![
        body(SoundMode::NoiseCanceling.wire(), noise_canceling),
        body(SoundMode::NoiseCanceling.wire(), target.wire()),
        body(ambient, target.wire()),
    ])
}

/// Builds the single `06 81` body for an A3951 transparency sub-mode change.
pub fn transparency_write_steps(
    block: [u8; 4],
    target: TransparencyMode,
) -> Result<Vec<[u8; 4]>, ModelError> {
    if !validate_sound_mode_block(block) {
        return Err(ModelError::InvalidTransparencyModeWrite);
    }
    let [ambient, noise_canceling, transparency, custom] = block;
    if transparency == target.wire() {
        return Ok(Vec::new());
    }
    Ok(vec![[ambient, noise_canceling, target.wire(), custom]])
}

/// Builds the single `06 81` body for an A3951 custom noise-canceling level.
///
/// The user level is `0..=10`. A current `0xFF` is an absence marker: setting
/// zero from that state is a real write and must not be treated as a no-op.
pub fn custom_noise_canceling_write_steps(
    block: [u8; 4],
    target: u8,
) -> Result<Vec<[u8; 4]>, ModelError> {
    if target > CUSTOM_NOISE_CANCELING_MAX || !validate_sound_mode_block(block) {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    let [ambient, noise_canceling, transparency, custom] = block;
    if custom == target {
        return Ok(Vec::new());
    }
    Ok(vec![[ambient, noise_canceling, transparency, target]])
}

pub fn has_confirmed_layout(body: &[u8]) -> bool {
    matches!(
        body.len(),
        STATE_LENGTH | STATE_LENGTH_WITH_HEAR_ID_PRESET | STATE_LENGTH_WITH_NEW_BATTERY
    )
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if !has_confirmed_layout(body) {
        return Err(ModelError::IncompleteState);
    }
    let (left, right) = separate_identity::decode_equalizer_channels(body);
    let (sound_mode, controls) = decode_sound_modes(body)?;
    let mut state = separate_identity::shared_state(
        ModelDriver::A3951,
        body,
        Some(sound_mode),
        Some(SoundModeControls::SeparateIdentity(controls)),
        left,
        right,
        separate_identity::decode_value_buttons(body, separate_identity::A3930_A3951_BUTTONS),
    )?;
    // The side tone is read-only (the legacy driver registers no setting) while
    // the two flags below are the write-confirmation source of `01 81`/`01 83`.
    state.side_tone = decode_flag(body[SIDE_TONE]);
    state.wearing_detection = decode_flag(body[WEARING_DETECTION]);
    state.touch_tone = decode_flag(body[TOUCH_TONE]);
    Ok(state)
}

/// Reads the sound modes through the A3951 registration's own sub-mode values.
///
/// The state's second sound-mode byte is the noise-canceling sub-mode and the
/// third is the transparency sub-mode. The A3951 registration offers
/// transport/outdoor/indoor/custom and fully-transparent/vocal; a byte outside
/// those sets is never mapped to a known value, so it does not confirm a write
/// or a snapshot.
pub fn decode_sound_modes(body: &[u8]) -> Result<(SoundMode, [u8; 4]), ModelError> {
    let raw_custom = *body
        .get(separate_identity::SOUND_MODES.end - 1)
        .ok_or(ModelError::IncompleteState)?;
    if raw_custom != u8::MAX && raw_custom > CUSTOM_NOISE_CANCELING_MAX {
        return Err(ModelError::UnknownSoundMode);
    }
    let (mode, controls) = separate_identity::decode_sound_modes(body)?;
    let [_, noise_canceling, transparency, _] = controls;
    if !NOISE_CANCELING_MODES.contains(&noise_canceling)
        || !TRANSPARENCY_MODES.contains(&transparency)
    {
        return Err(ModelError::UnknownSoundMode);
    }
    Ok((mode, controls))
}

/// Builds the A3951 `06 81` sound-mode write from a fresh state.
///
/// The legacy `set_sound_modes` builder repeats the noise-canceling,
/// transparency and custom fields of the state and changes only the ambient
/// mode, so a write never alters a sub-mode the registration exposes. The
/// echoed sub-modes are validated against the A3951's own values; another
/// model's extended sub-mode encoding is not accepted here.
pub fn sound_mode_write(mode: SoundMode, controls: [u8; 4]) -> Result<Vec<u8>, ModelError> {
    if !supports_ambient_mode(mode) {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    let [_, noise_canceling, transparency, custom] = controls;
    if !NOISE_CANCELING_MODES.contains(&noise_canceling)
        || !TRANSPARENCY_MODES.contains(&transparency)
        || (custom != u8::MAX && custom > CUSTOM_NOISE_CANCELING_MAX)
    {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    Ok(vec![mode.wire(), noise_canceling, transparency, custom])
}

/// Builds the custom hear-id equalizer write from a fresh state response.
pub fn equalizer_write(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<EqualizerWrite, ModelError> {
    if !has_confirmed_layout(state) {
        return Err(ModelError::IncompleteState);
    }
    separate_identity::custom_hear_id_equalizer_write(setting, state)
}

/// The A3951 offers all three ambient modes.
pub const fn supports_ambient_mode(mode: SoundMode) -> bool {
    matches!(
        mode,
        SoundMode::NoiseCanceling | SoundMode::Transparency | SoundMode::Normal
    )
}
