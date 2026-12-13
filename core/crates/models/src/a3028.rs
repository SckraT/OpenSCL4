use crate::{
    AmbientNoiseCancelingMode, AutoPowerOff, BatteryLevels, DeviceState, EqualizerSetting,
    FirmwareVersion, ModelDriver, ModelError, RedactedSerial, SettingsSnapshot, SoundMode,
    SoundModeControls, battery_charging, battery_percent,
};

/// Body length of the measured A3028/A3029 state without extra fields.
pub const STATE_LENGTH: usize = 60;
/// Body length of the same state with the documented extra fields.
///
/// The seven-byte `ExtraFields` block is the layout the legacy parser decodes;
/// the committed GitHub issue 141 capture carries exactly this block.
pub const STATE_LENGTH_WITH_EXTRA_FIELDS: usize = 67;
/// Body length of the flathub issue 34 capture.
///
/// That capture carries a ten-byte tail after the serial instead of the
/// documented seven-byte `ExtraFields` block. The legacy parser drops the tail
/// as unread bytes (`A3028StateUpdatePacket::take` does not require a complete
/// body), so the capture proves the base state but not the auto power off
/// fields; this decoder accepts the length and reports no auto power off value.
pub const STATE_LENGTH_FROM_FLATHUB_ISSUE_34: usize = 70;
/// The family's eight-band equalizer write command.
pub const A3028_EQUALIZER_COMMAND: [u8; 2] = [0x02, 0x81];
/// Body offsets of the sound mode and its controls in the measured layout.
pub const A3028_SOUND_MODE_FIELDS: std::ops::Range<usize> = 35..39;
/// Body offsets of the equalizer preset id in the measured layout.
pub const A3028_EQUALIZER_PRESET: std::ops::Range<usize> = 2..4;
/// Body offsets of the eight equalizer band gains in the measured layout.
pub const A3028_EQUALIZER_BANDS: std::ops::Range<usize> = 4..12;
/// Body offsets of the auto power off value inside the optional extra fields.
pub const A3028_AUTO_POWER_OFF: std::ops::Range<usize> = 63..65;

const SOUND_MODE: usize = A3028_SOUND_MODE_FIELDS.start;
const SOUND_MODE_CONTROLS: std::ops::Range<usize> = 36..39;
const FIRMWARE: std::ops::Range<usize> = 39..44;
const SERIAL: std::ops::Range<usize> = 44..60;
const BATTERY_SCALE: u8 = 5;
/// Number of equalizer bands carried by the family's curve.
pub const EQUALIZER_BAND_COUNT: usize = 8;
/// Number of entries in the shared half-hour auto power off table.
pub const AUTO_POWER_OFF_DURATION_COUNT: u8 = 4;

/// Reads the model-specific serial from the measured state layout.
pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < STATE_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

pub fn has_confirmed_layout(body: &[u8]) -> bool {
    matches!(
        body.len(),
        STATE_LENGTH | STATE_LENGTH_WITH_EXTRA_FIELDS | STATE_LENGTH_FROM_FLATHUB_ISSUE_34
    )
}

pub fn decode_state(model: ModelDriver, body: &[u8]) -> Result<DeviceState, ModelError> {
    if !has_confirmed_layout(body) {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(model) {
        return Err(ModelError::UnknownModel);
    }
    let sound_mode = SoundMode::decode(body[SOUND_MODE])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    let [noise_canceling, transparency, custom] = body
        .get(SOUND_MODE_CONTROLS)
        .and_then(|controls| controls.try_into().ok())
        .ok_or(ModelError::IncompleteState)?;
    // Legacy `SoundModes::take` accepts the documented ANC and transparency
    // values and clamps the unexposed custom value.
    let controls = crate::ambient_sound_mode_controls(noise_canceling, transparency, custom)?;
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model,
        battery: BatteryLevels {
            device: battery_percent(body[0], BATTERY_SCALE, 0)?,
            left: None,
            right: None,
            case: None,
        },
        battery_charging: Some(battery_charging(body[1])),
        battery_charging_left: None,
        battery_charging_right: None,
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: Some(SoundModeControls::Ambient(controls)),
        equalizer: equalizer_setting(body),
        equalizer_left: equalizer_setting(body),
        equalizer_right: None,
        tws_connected: None,
        host_device: None,
        buttons: None,
        family_buttons: None,
        touch_tone: None,
        side_tone: None,
        auto_power_off: auto_power_off(body),
        case_features: None,
        gaming_mode: None,
        voice_prompt: None,
        ldac: None,
        wearing_detection: None,
        dual_connections: None,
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
        firmware_device: FirmwareVersion::parse(&body[FIRMWARE])?,
        firmware_left: None,
        firmware_right: None,
        firmware_case: None,
        tws_status: None,
        dual_buttons: None,
        ambient_sound_mode_cycle: None,
        easy_chat: None,
        air_pressure: None,
        settings: SettingsSnapshot::default(),
        paired: None,
    })
}

/// Reads the eight-band curve. A band block that starts with the absent marker
/// reports no curve. The shared curve keeps the family's two fixed invisible
/// bands at zero, as the legacy preset settings do.
pub fn equalizer_setting(body: &[u8]) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3028_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; EQUALIZER_BAND_COUNT] = body.get(A3028_EQUALIZER_BANDS)?.try_into().ok()?;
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

/// Reads auto power off only when the documented extra fields are present and
/// both the flag and the duration index are recognized. An unparsed field is
/// not reported as a confirmed value.
///
/// The flathub issue 34 capture carries a ten-byte tail that is not the
/// documented seven-byte block, so it is accepted as a base state but reports no
/// auto power off value: the capture does not prove the fields.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    if body.len() != STATE_LENGTH_WITH_EXTRA_FIELDS {
        return None;
    }
    crate::auto_power_off_fields(&body[A3028_AUTO_POWER_OFF])
}

pub fn sound_mode_write(mode: SoundMode, controls: [u8; 3]) -> Result<[u8; 4], ModelError> {
    crate::ambient_sound_mode_write_body(mode, controls)
}

/// The noise-canceling sub-modes the legacy A3028/A3029 driver registers
/// (`a3028.rs`, `AvailableSoundModes::noise_canceling_modes`).
///
/// The table order is the legacy build order, not the wire order.
pub const AMBIENT_NOISE_CANCELING_MODES: &[AmbientNoiseCancelingMode] = &[
    AmbientNoiseCancelingMode::Transport,
    AmbientNoiseCancelingMode::Indoor,
    AmbientNoiseCancelingMode::Outdoor,
];

/// Builds the ordered `06 81` bodies for a noise-canceling sub-mode change.
///
/// The legacy `SoundModesStateModifier` changes a sub-mode only after switching
/// the ambient mode to noise canceling: changing the sub-mode while the device
/// reports Normal or Transparency applies the new mode without changing the
/// reported ambient mode. The sequence is therefore (1) noise canceling with the
/// reported sub-mode, (2) noise canceling with the requested sub-mode, and
/// (3) the reported ambient mode with the requested sub-mode. A state that
/// already reports noise canceling needs only the second body, and a request for
/// the reported sub-mode sends nothing because the legacy modifier returns early
/// when the target equals the current state.
///
/// The transparency and custom bytes of the confirmed state are echoed
/// unchanged; the unexposed custom level is clamped exactly as the legacy
/// structure clamps it.
pub fn ambient_noise_canceling_write_steps(
    ambient: SoundMode,
    controls: [u8; 3],
    target: AmbientNoiseCancelingMode,
) -> Result<Vec<[u8; 4]>, ModelError> {
    let [noise_canceling, transparency, custom] = controls;
    if noise_canceling > 3 || transparency > 1 {
        return Err(ModelError::InvalidNoiseCancelingModeWrite);
    }
    if !matches!(
        ambient,
        SoundMode::NoiseCanceling | SoundMode::Transparency | SoundMode::Normal
    ) {
        return Err(ModelError::InvalidNoiseCancelingModeWrite);
    }
    let custom = crate::clamp_custom_noise_canceling(custom);
    let target = target.wire();
    if noise_canceling == target {
        return Ok(Vec::new());
    }
    let body = |ambient: SoundMode, noise_canceling: u8| {
        [ambient.wire(), noise_canceling, transparency, custom]
    };
    if ambient == SoundMode::NoiseCanceling {
        return Ok(vec![body(ambient, target)]);
    }
    Ok(vec![
        body(SoundMode::NoiseCanceling, noise_canceling),
        body(SoundMode::NoiseCanceling, target),
        body(ambient, target),
    ])
}

/// Builds the eight-band equalizer write; the shared fixed bands must stay zero.
pub fn equalizer_write(
    setting: EqualizerSetting,
    _state: &[u8],
) -> Result<crate::EqualizerWrite, ModelError> {
    if !setting.is_writable()
        || setting.volume_adjustments[EQUALIZER_BAND_COUNT..]
            .iter()
            .any(|gain| *gain != 0)
    {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    let mut body = Vec::with_capacity(2 + EQUALIZER_BAND_COUNT);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    body.extend(
        setting.volume_adjustments[..EQUALIZER_BAND_COUNT]
            .iter()
            .map(|gain| EqualizerSetting::band_byte(*gain)),
    );
    Ok(crate::EqualizerWrite::new(A3028_EQUALIZER_COMMAND, body))
}

#[cfg(test)]
mod tests {
    use crate::{
        AmbientNoiseCancelingMode, ModelError, SoundMode,
        a3028::ambient_noise_canceling_write_steps,
    };

    /// The legacy reference state reports Normal / Transport / Vocal / 0 at
    /// body offsets 35-38.
    const REFERENCE_CONTROLS: [u8; 3] = [0x00, 0x01, 0x00];

    #[test]
    fn builds_the_legacy_temporary_noise_canceling_sequence() {
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::Normal,
                REFERENCE_CONTROLS,
                AmbientNoiseCancelingMode::Indoor,
            ),
            Ok(vec![
                [0x00, 0x00, 0x01, 0x00],
                [0x00, 0x02, 0x01, 0x00],
                [0x02, 0x02, 0x01, 0x00],
            ])
        );
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::Transparency,
                REFERENCE_CONTROLS,
                AmbientNoiseCancelingMode::Outdoor,
            ),
            Ok(vec![
                [0x00, 0x00, 0x01, 0x00],
                [0x00, 0x01, 0x01, 0x00],
                [0x01, 0x01, 0x01, 0x00],
            ])
        );
    }

    #[test]
    fn a_noise_canceling_state_needs_only_the_requested_body() {
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::NoiseCanceling,
                REFERENCE_CONTROLS,
                AmbientNoiseCancelingMode::Outdoor,
            ),
            Ok(vec![[0x00, 0x01, 0x01, 0x00]])
        );
    }

    #[test]
    fn requesting_the_reported_mode_sends_nothing() {
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::Normal,
                REFERENCE_CONTROLS,
                AmbientNoiseCancelingMode::Transport,
            ),
            Ok(Vec::new())
        );
    }

    #[test]
    fn preserves_the_custom_byte_with_the_legacy_clamp() {
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::Normal,
                [0x00, 0x01, 0x0c],
                AmbientNoiseCancelingMode::Indoor,
            ),
            Ok(vec![
                [0x00, 0x00, 0x01, 0x0a],
                [0x00, 0x02, 0x01, 0x0a],
                [0x02, 0x02, 0x01, 0x0a],
            ])
        );
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::Normal,
                [0x00, 0x01, 0xff],
                AmbientNoiseCancelingMode::Indoor,
            ),
            Ok(vec![
                [0x00, 0x00, 0x01, 0xff],
                [0x00, 0x02, 0x01, 0xff],
                [0x02, 0x02, 0x01, 0xff],
            ])
        );
    }

    #[test]
    fn refuses_unrecognized_controls_and_modes_before_a_frame() {
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::Normal,
                [0x04, 0x01, 0x00],
                AmbientNoiseCancelingMode::Indoor,
            ),
            Err(ModelError::InvalidNoiseCancelingModeWrite)
        );
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::Normal,
                [0x00, 0x02, 0x00],
                AmbientNoiseCancelingMode::Indoor,
            ),
            Err(ModelError::InvalidNoiseCancelingModeWrite)
        );
        assert_eq!(
            ambient_noise_canceling_write_steps(
                SoundMode::AirplaneMode,
                REFERENCE_CONTROLS,
                AmbientNoiseCancelingMode::Indoor,
            ),
            Err(ModelError::InvalidNoiseCancelingModeWrite)
        );
    }

    #[test]
    fn the_family_mode_table_is_the_legacy_registration_order() {
        assert_eq!(
            crate::a3028::AMBIENT_NOISE_CANCELING_MODES,
            &[
                AmbientNoiseCancelingMode::Transport,
                AmbientNoiseCancelingMode::Indoor,
                AmbientNoiseCancelingMode::Outdoor,
            ]
        );
    }
}
