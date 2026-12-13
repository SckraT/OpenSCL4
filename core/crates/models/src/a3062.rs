use crate::{
    AmbientSoundModeCycle, AutoPowerOff, BatteryLevels, ButtonAction, DeviceState,
    DoublePressConfiguration, EqualizerSetting, FirmwareVersion, LimitHighVolume, ModelDriver,
    ModelError, RedactedSerial, SettingsSnapshot, SoundMode, SoundModeControls,
    VolumeLimitRefreshRate, battery_charging, battery_percent,
};

const BATTERY: usize = 0;
const BATTERY_SCALE: u8 = 10;
const BATTERY_OFFSET: u8 = 1;
const FIRMWARE: std::ops::Range<usize> = 2..7;
const SERIAL: std::ops::Range<usize> = 7..23;
const SOUND_MODE: usize = 69;
const SOUND_MODE_CONTROLS: std::ops::Range<usize> = 70..75;
/// Body length of the measured A3062 pilot state.
pub const STATE_LENGTH: usize = 95;
/// Body length of the legacy state parser: the measured state has eight trailing
/// bytes the legacy driver does not read.
pub const PARSED_LENGTH: usize = 87;
/// Body offsets of the mode and its controls in the measured A3062 state layout.
pub const A3062_SOUND_MODE_FIELDS: std::ops::Range<usize> = SOUND_MODE..SOUND_MODE_CONTROLS.end;
/// Body offsets of the preset id in the measured A3062 state layout.
pub const A3062_EQUALIZER_PRESET: std::ops::Range<usize> = 23..25;
/// Body offsets of the band gains in the measured A3062 state layout.
pub const A3062_EQUALIZER_BANDS: std::ops::Range<usize> = 25..35;
/// Body offset of the double-press button action.
pub const A3062_BUTTON_CONFIGURATION: usize = 67;
/// Body offset of the ambient sound mode cycle flags.
pub const A3062_SOUND_MODE_CYCLE: usize = 68;
/// Body offset of the low battery prompt flag.
pub const A3062_LOW_BATTERY_PROMPT: usize = 76;
/// Body offset of the Dolby Audio flag.
pub const A3062_DOLBY_AUDIO: usize = 77;
/// Body offset of the LDAC flag.
pub const A3062_LDAC: usize = 78;
/// Body offset of the dual-connections enabled flag.
pub const A3062_DUAL_CONNECTIONS: usize = 79;
/// Body offsets of the auto power off flag and duration index.
pub const A3062_AUTO_POWER_OFF: std::ops::Range<usize> = 80..82;
/// Body offsets of the high-volume limiter fields.
pub const A3062_LIMIT_HIGH_VOLUME: std::ops::Range<usize> = 82..85;
/// Body offset of the side tone flag.
pub const A3062_SIDE_TONE: usize = 85;
/// Body offset of the ambient sound mode voice prompt flag.
pub const A3062_VOICE_PROMPT: usize = 86;
const HEAR_ID_VOLUME: std::ops::Range<usize> = 38..48;
const HEAR_ID_TIME: std::ops::Range<usize> = 48..52;
const HEAR_ID_TYPE: usize = 52;
const HEAR_ID_CUSTOM: std::ops::Range<usize> = 53..63;
const HEAR_ID_GENRE: std::ops::Range<usize> = 63..65;
/// Length of the measured A3062 equalizer write body.
const EQUALIZER_WRITE_LENGTH: usize = 53;

pub fn state_serial(body: &[u8]) -> Result<RedactedSerial<'_>, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    RedactedSerial::parse(&body[SERIAL])
}

pub fn decode_state(body: &[u8]) -> Result<DeviceState, ModelError> {
    if body.len() < PARSED_LENGTH {
        return Err(ModelError::IncompleteState);
    }
    if !state_serial(body)?.identifies(ModelDriver::A3062) {
        return Err(ModelError::UnknownModel);
    }
    let sound_mode = SoundMode::decode(body[SOUND_MODE])?;
    if sound_mode == SoundMode::AirplaneMode {
        return Err(ModelError::UnknownSoundMode);
    }
    Ok(DeviceState {
        extended_sound_modes: None,
        anc_personalized_to_ear_canal: None,
        model: ModelDriver::A3062,
        battery: BatteryLevels {
            device: battery_percent(body[BATTERY], BATTERY_SCALE, BATTERY_OFFSET)?,
            left: None,
            right: None,
            case: None,
        },
        battery_charging: Some(battery_charging(body[1])),
        battery_charging_left: None,
        battery_charging_right: None,
        volume: None,
        sound_mode: Some(sound_mode),
        sound_mode_controls: body
            .get(SOUND_MODE_CONTROLS)
            .and_then(|controls| controls.try_into().ok())
            .map(SoundModeControls::A3062),
        equalizer: equalizer_setting(body),
        equalizer_left: equalizer_setting(body),
        equalizer_right: None,
        tws_connected: None,
        host_device: None,
        buttons: None,
        family_buttons: None,
        touch_tone: None,
        side_tone: decode_flag(body[A3062_SIDE_TONE]),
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
        settings: settings(body),
        paired: None,
    })
}

/// Reads the equalizer curve from the measured state layout. A band block that
/// starts with the absent marker reports no curve.
fn equalizer_setting(body: &[u8]) -> Option<EqualizerSetting> {
    let preset_id: [u8; 2] = body.get(A3062_EQUALIZER_PRESET)?.try_into().ok()?;
    let bands: [u8; 10] = body.get(A3062_EQUALIZER_BANDS)?.try_into().ok()?;
    if bands[0] == u8::MAX {
        return None;
    }
    Some(EqualizerSetting {
        preset_id: u16::from_le_bytes(preset_id),
        volume_adjustments: bands.map(EqualizerSetting::band_gain),
    })
}

/// Reads auto power off. The duration index must be in the family's half-hour
/// table; an unrecognized value is not reported as a confirmed setting.
fn auto_power_off(body: &[u8]) -> Option<AutoPowerOff> {
    let [enabled, duration]: [u8; 2] = body.get(A3062_AUTO_POWER_OFF)?.try_into().ok()?;
    let enabled = match enabled {
        0 => false,
        1 => true,
        _ => return None,
    };
    if duration >= crate::AUTO_POWER_OFF_DURATION_COUNT {
        return None;
    }
    Some(AutoPowerOff { enabled, duration })
}

/// Reads one confirmed boolean flag. The measured layouts use `0` and `1`;
/// any other byte is an unrecognized value and is not reported as a flag.
fn decode_flag(byte: u8) -> Option<bool> {
    match byte {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Reads the high-volume limiter. The enable flag must be a recognized boolean
/// and the state must carry the full three-byte block.
fn limit_high_volume(body: &[u8]) -> Option<LimitHighVolume> {
    let [enabled, db_limit, refresh_rate] = body.get(A3062_LIMIT_HIGH_VOLUME)?.try_into().ok()?;
    Some(LimitHighVolume {
        enabled: decode_flag(enabled)?,
        db_limit,
        refresh_rate: VolumeLimitRefreshRate::decode(refresh_rate)?,
    })
}

/// The value the measured packed block reports for one managed sound-mode field.
///
/// The A3062 stores its five control bytes as measured; the levels keep the
/// legacy clamp so a synthetic state cannot report a strength the legacy
/// structure would not. A byte outside the model's legacy table reports nothing.
pub fn managed_value(controls: [u8; 5], field: crate::ManagedSoundModeField) -> Option<u8> {
    use crate::ManagedSoundModeField as Field;
    let [
        packed,
        _echo,
        noise_canceling_mode,
        wind,
        custom_transparency,
    ] = controls;
    match field {
        Field::ManualNoiseCanceling => Some((packed >> 4).clamp(1, 5)),
        Field::AdaptiveNoiseCancelingLevel => Some((packed & 0x0f).clamp(1, 5)),
        Field::ManualTransparency => Some(custom_transparency.clamp(1, 5)),
        Field::NoiseCancelingMode => (noise_canceling_mode <= 1).then_some(noise_canceling_mode),
        Field::WindNoiseSuppression => (wind <= 1).then_some(wind),
        Field::TransparencyMode
        | Field::MultiSceneNoiseCanceling
        | Field::RealTimeAdaptiveNoiseCanceling => None,
    }
}

/// Builds the measured ambient sound-mode body with one managed field changed.
///
/// Every other field is echoed from the confirmed controls. A field the packed
/// block does not report, or a value outside the model's legacy range, is a
/// typed refusal before any frame.
pub fn managed_write(
    mode: SoundMode,
    controls: [u8; 5],
    field: crate::ManagedSoundModeField,
    value: u8,
) -> Result<[u8; 6], ModelError> {
    use crate::ManagedSoundModeField as Field;
    let mut controls = controls;
    match field {
        Field::ManualNoiseCanceling if (1..=5).contains(&value) => {
            controls[0] = (value << 4) | (controls[0] & 0x0f);
        }
        Field::ManualTransparency if (1..=5).contains(&value) => controls[4] = value,
        Field::NoiseCancelingMode if value <= 1 => controls[2] = value,
        Field::WindNoiseSuppression if value <= 1 => controls[3] = value,
        _ => return Err(ModelError::InvalidSoundModeWrite),
    }
    ambient_sound_mode_write(mode, controls)
}

/// Reads the confirmed flags and button configuration the legacy driver exposes.
///
/// The side tone flag is published as [`DeviceState::side_tone`], next to the
/// other bulk state flags, so the shared decoder has one representation of it.
fn settings(body: &[u8]) -> SettingsSnapshot {
    let enabled = |offset: usize| {
        let byte = body.get(offset)?;
        decode_flag(*byte)
    };
    SettingsSnapshot {
        button_double_press: body
            .get(A3062_BUTTON_CONFIGURATION)
            .and_then(|byte| DoublePressConfiguration::decode(*byte)),
        ambient_sound_mode_cycle: body
            .get(A3062_SOUND_MODE_CYCLE)
            .map(|byte| AmbientSoundModeCycle::decode(*byte)),
        limit_high_volume: limit_high_volume(body),
        dual_connections: enabled(A3062_DUAL_CONNECTIONS),
        ldac: enabled(A3062_LDAC),
        low_battery_prompt: enabled(A3062_LOW_BATTERY_PROMPT),
        dolby_audio: enabled(A3062_DOLBY_AUDIO),
        voice_prompt: enabled(A3062_VOICE_PROMPT),
        ..SettingsSnapshot::default()
    }
}

pub fn ambient_sound_mode_write(mode: SoundMode, controls: [u8; 5]) -> Result<[u8; 6], ModelError> {
    let [strength, 1, anc @ 0..=1, wind @ 0..=1, transparency @ 1..=5] = controls else {
        return Err(ModelError::InvalidSoundModeWrite);
    };
    if mode == SoundMode::AirplaneMode
        || !(1..=5).contains(&(strength >> 4))
        || !(1..=5).contains(&(strength & 0x0f))
    {
        return Err(ModelError::InvalidSoundModeWrite);
    }
    Ok([mode.wire(), strength, 1, anc, wind, transparency])
}

/// Builds the measured three-byte button-configuration write.
///
/// The measured write repeats two zero bytes and the action; `0x0F` disables
/// the double-press action.
pub fn button_configuration_write(action: Option<ButtonAction>) -> [u8; 3] {
    [
        0,
        0,
        action.map_or(ButtonAction::DISABLED, ButtonAction::wire),
    ]
}

/// Builds the ambient sound mode cycle write body.
pub fn sound_mode_cycle_write(cycle: AmbientSoundModeCycle) -> [u8; 1] {
    [cycle.encode()]
}

/// Builds the measured high-volume limiter write body.
///
/// The legacy builder uses a five-decibel grid between 75 and 100 dB.
pub fn limit_high_volume_write(enabled: bool, db_limit: u8) -> Result<[u8; 2], ModelError> {
    if !(75..=100).contains(&db_limit) || !db_limit.is_multiple_of(5) {
        return Err(ModelError::InvalidLimitHighVolumeWrite);
    }
    Ok([u8::from(enabled), db_limit])
}

/// Builds the high-volume limiter refresh-rate write body.
pub fn limit_high_volume_refresh_rate_write(refresh_rate: VolumeLimitRefreshRate) -> [u8; 1] {
    [refresh_rate.encode()]
}

/// Builds the measured A3062 equalizer write from a fresh state response.
///
/// The write repeats the requested curve, carries the hear-id fields of the
/// current state with hear-id disabled so the curve takes effect, and ends
/// with the active curve again.
pub fn equalizer_write(
    setting: EqualizerSetting,
    state: &[u8],
) -> Result<crate::EqualizerWrite, ModelError> {
    Ok(crate::EqualizerWrite::new(
        crate::EQUALIZER_COMMAND,
        equalizer_write_body(setting, state)?,
    ))
}

/// The body of [`equalizer_write`], as the measured `03 87` packet carries it.
fn equalizer_write_body(setting: EqualizerSetting, state: &[u8]) -> Result<Vec<u8>, ModelError> {
    if !setting.is_writable() {
        return Err(ModelError::InvalidEqualizerWrite);
    }
    if state.len() < HEAR_ID_GENRE.end {
        return Err(ModelError::IncompleteState);
    }
    let bands = setting.volume_adjustments.map(EqualizerSetting::band_byte);
    let mut body = Vec::with_capacity(EQUALIZER_WRITE_LENGTH);
    body.extend_from_slice(&setting.preset_id.to_le_bytes());
    // The favorite music genre precedes the curve on the write.
    body.extend_from_slice(&state[HEAR_ID_GENRE]);
    body.extend_from_slice(&bands);
    body.extend_from_slice(&[0, 0]);
    // The measured write disables hear id so the requested curve is in effect.
    body.push(0);
    body.extend_from_slice(&state[HEAR_ID_VOLUME]);
    body.extend_from_slice(&state[HEAR_ID_TIME]);
    body.push(state[HEAR_ID_TYPE]);
    body.extend_from_slice(&state[HEAR_ID_CUSTOM]);
    // The active curve repeats after the hear-id fields.
    body.extend_from_slice(&bands);
    body.push(0);
    debug_assert_eq!(body.len(), EQUALIZER_WRITE_LENGTH);
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DualConnectionsPeers, decode_dual_connections_page};

    const STATE: &[u8] = include_bytes!("../../../data/a3062-pilot-state.bin");
    const PEERS: &[u8] = include_bytes!("../../../data/a3062-dual-connections.bin");

    /// One complete inbound frame is nine header bytes, the body, and a checksum.
    fn state_body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x01, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    fn peers_body(fixture: &[u8]) -> &[u8] {
        assert_eq!(fixture[5..7], [0x0b, 0x01]);
        &fixture[9..fixture.len() - 1]
    }

    #[test]
    fn reads_the_soundcore_signature_curve_from_the_pilot_state() {
        let state = decode_state(state_body(STATE)).expect("pilot state");
        assert_eq!(
            state.equalizer,
            Some(EqualizerSetting {
                preset_id: 0,
                volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
            })
        );
    }

    #[test]
    fn reads_the_legacy_flags_from_the_pilot_state() {
        let state = decode_state(state_body(STATE)).expect("pilot state");
        assert_eq!(
            state.auto_power_off,
            Some(AutoPowerOff {
                enabled: true,
                duration: 1
            })
        );
        // The side tone flag is part of the bulk state, like the A3031 byte.
        assert_eq!(state.side_tone, Some(true));
        assert_eq!(
            state.settings,
            SettingsSnapshot {
                button_double_press: Some(DoublePressConfiguration::Disabled),
                ambient_sound_mode_cycle: Some(AmbientSoundModeCycle {
                    noise_canceling: true,
                    transparency: true,
                    normal: false,
                }),
                limit_high_volume: Some(LimitHighVolume {
                    enabled: false,
                    db_limit: 90,
                    refresh_rate: VolumeLimitRefreshRate::RealTime,
                }),
                dual_connections: Some(true),
                ldac: Some(false),
                low_battery_prompt: Some(true),
                dolby_audio: Some(false),
                voice_prompt: Some(true),
                ..SettingsSnapshot::default()
            }
        );
    }

    #[test]
    fn button_configuration_distinguishes_disabled_from_unknown_values() {
        assert_eq!(
            DoublePressConfiguration::decode(0x0f),
            Some(DoublePressConfiguration::Disabled)
        );
        assert_eq!(
            DoublePressConfiguration::decode(7),
            Some(DoublePressConfiguration::Action(ButtonAction::BassUp))
        );
        assert_eq!(DoublePressConfiguration::decode(0xfe), None);
        assert_eq!(DoublePressConfiguration::decode(0), None);
    }

    #[test]
    fn unknown_flag_bytes_are_not_confirmed_values() {
        let mut body = state_body(STATE).to_vec();
        for offset in [
            A3062_DUAL_CONNECTIONS,
            A3062_LDAC,
            A3062_LOW_BATTERY_PROMPT,
            A3062_DOLBY_AUDIO,
            A3062_SIDE_TONE,
            A3062_VOICE_PROMPT,
        ] {
            body[offset] = 0xfe;
        }
        body[A3062_LIMIT_HIGH_VOLUME.start] = 0xfe;
        let state = decode_state(&body).expect("state with unrecognized flags");
        assert_eq!(state.settings.dual_connections, None);
        assert_eq!(state.settings.ldac, None);
        assert_eq!(state.settings.low_battery_prompt, None);
        assert_eq!(state.settings.dolby_audio, None);
        assert_eq!(state.side_tone, None);
        assert_eq!(state.settings.voice_prompt, None);
        assert_eq!(state.settings.limit_high_volume, None);
    }

    #[test]
    fn absent_band_block_reports_no_curve() {
        let mut body = state_body(STATE).to_vec();
        body[A3062_EQUALIZER_BANDS.start] = u8::MAX;
        let state = decode_state(&body).expect("pilot state with an absent curve");
        assert_eq!(state.equalizer, None);
    }

    #[test]
    fn equalizer_write_matches_the_measured_packet() {
        // The hear-id fields come from a state carrying the captured values.
        let mut state = state_body(STATE).to_vec();
        state[HEAR_ID_VOLUME].copy_from_slice(&[120, 120, 120, 120, 120, 120, 120, 120, 120, 60]);
        state[HEAR_ID_TIME].copy_from_slice(&[0, 0, 0, 0]);
        state[HEAR_ID_TYPE] = 2;
        state[HEAR_ID_CUSTOM].copy_from_slice(&[130, 130, 130, 130, 130, 130, 130, 130, 130, 60]);
        let setting = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-60, 5, -60, 28, -7, -25, 24, -9, 0, 0],
        };
        let body = equalizer_write(setting, &state)
            .expect("measured write")
            .body()
            .to_vec();
        assert_eq!(
            body,
            vec![
                254, 254, // preset
                0, 0, // hear-id favorite music genre
                60, 125, 60, 148, 113, 95, 144, 111, 120, 120, // volume adjustments
                0, 0, // unknown
                0, // hear id disabled
                120, 120, 120, 120, 120, 120, 120, 120, 120, 60, // hear-id adjustments
                0, 0, 0, 0, // hear-id time
                2, // hear-id type
                130, 130, 130, 130, 130, 130, 130, 130, 130, 60, // hear-id custom
                60, 125, 60, 148, 113, 95, 144, 111, 120, 120, // active curve
                0,   // unknown
            ]
        );
    }

    #[test]
    fn equalizer_write_rejects_a_state_without_the_hear_id_block() {
        let setting = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        let short = &state_body(STATE)[..HEAR_ID_GENRE.end - 1];
        assert_eq!(
            equalizer_write(setting, short),
            Err(ModelError::IncompleteState)
        );
    }

    #[test]
    fn equalizer_write_accepts_only_representable_gains() {
        let mut setting = EqualizerSetting {
            preset_id: 0xfefe,
            volume_adjustments: [-120, 134, 0, 0, 0, 0, 0, 0, 0, 0],
        };
        let state = state_body(STATE);
        let body = equalizer_write(setting, state)
            .expect("both bounds are representable")
            .body()
            .to_vec();
        assert_eq!(body[4..6], [0, 254]);
        for invalid in [i16::MIN, -121, 135, i16::MAX] {
            setting.volume_adjustments[9] = invalid;
            assert_eq!(
                equalizer_write(setting, state),
                Err(ModelError::InvalidEqualizerWrite)
            );
        }
    }

    #[test]
    fn equalizer_write_is_rejected_for_models_without_the_capability() {
        let setting = EqualizerSetting {
            preset_id: 0,
            volume_adjustments: [0; 10],
        };
        // The A3954 now writes the shared curve; the A3949 registration has no
        // measurable equalizer write and stays the negative case.
        assert_eq!(
            ModelDriver::A3949.equalizer_write(setting, state_body(STATE)),
            Err(ModelError::InvalidEqualizerWrite)
        );
    }

    #[test]
    fn writes_match_the_legacy_builders() {
        assert_eq!(
            button_configuration_write(Some(ButtonAction::BassUp)),
            [0, 0, 7]
        );
        assert_eq!(button_configuration_write(None), [0, 0, 0x0f]);
        assert_eq!(
            sound_mode_cycle_write(AmbientSoundModeCycle {
                noise_canceling: true,
                transparency: true,
                normal: false,
            }),
            [3]
        );
        assert_eq!(limit_high_volume_write(true, 90), Ok([1, 90]));
        assert_eq!(limit_high_volume_write(false, 80), Ok([0, 80]));
        for invalid in [0, 74, 76, 101, 255] {
            assert_eq!(
                limit_high_volume_write(true, invalid),
                Err(ModelError::InvalidLimitHighVolumeWrite)
            );
        }
        assert_eq!(
            limit_high_volume_refresh_rate_write(VolumeLimitRefreshRate::OneMinute),
            [2]
        );
    }

    #[test]
    fn peers_capture_is_masked_and_decoded() {
        let page = decode_dual_connections_page(peers_body(PEERS)).expect("captured peer list");
        assert_eq!((page.total(), page.index()), (1, 1));
        let peers = page.peers();
        assert_eq!(
            peers.iter().map(|peer| peer.connected).collect::<Vec<_>>(),
            vec![true, false]
        );
        assert_ne!(peers[0].id, peers[1].id, "each peer has its own identity");
        // The parsed page publishes no address or name, so no formatted
        // representation can contain the captured identifiers.
        let debug = format!("{page:?}");
        assert!(!debug.contains("Desktop"));
        assert!(!debug.contains("Phone model"));
        assert!(!debug.to_ascii_lowercase().contains("mac"));
        assert!(!debug.contains("2, 0, 0, 0, 0, 1"));
    }

    #[test]
    fn peers_list_keeps_the_identities_internal_for_peer_commands() {
        let page = decode_dual_connections_page(peers_body(PEERS)).expect("captured peer list");
        let list = DualConnectionsPeers::from_pages(vec![page]);
        assert_eq!(list.len(), 2);
        assert_eq!(
            list.peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true, false]
        );
        // The captured fixture masks both addresses with neutral bytes, so the
        // two opaque identities are distinguishable without either being
        // published. The six address bytes are needed by the outbound command
        // and never become part of the published entries.
        assert_ne!(list.peer_id(0), list.peer_id(1));
        for id in [list.peer_id(0), list.peer_id(1)].into_iter().flatten() {
            list.peer_command_body(id)
                .expect("a listed peer is addressable");
        }
        let without_first = list.without(0).expect("first position");
        let without_second = list.without(1).expect("second position");
        assert_eq!(
            without_first
                .peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![false]
        );
        assert_eq!(
            without_second
                .peers()
                .iter()
                .map(|peer| peer.connected)
                .collect::<Vec<_>>(),
            vec![true]
        );
        for remaining in [&without_first, &without_second] {
            let id = remaining.peer_id(0).expect("a remaining identity");
            remaining
                .peer_command_body(id)
                .expect("the kept peer is addressable");
        }
        assert_ne!(
            without_first, without_second,
            "the remaining lists must keep the identity of the kept peer"
        );
        assert!(list.without(2).is_none());
        // A peer that the list no longer remembers is not addressable, so a
        // command built from an older snapshot cannot reach another device.
        let removed = list.peer_id(0).expect("first identity");
        assert_eq!(
            without_first.peer_command_body(removed).err(),
            Some(ModelError::InvalidDualConnectionsPeer)
        );

        // Neither the page nor the reassembled list formats an address.
        for debug in [format!("{list:?}"), format!("{without_second:?}")] {
            assert!(!debug.to_ascii_lowercase().contains("mac"));
            assert!(!debug.contains("2, 0, 0, 0, 0, 1"));
            assert!(!debug.contains("2, 0, 0, 0, 0, 2"));
        }
    }

    #[test]
    fn malformed_peer_pages_are_rejected() {
        for body in [
            Vec::new(),
            vec![1],
            vec![1, 1, 0x28],
            vec![1, 1, 0x07, 0, 0, 0, 0, 0, 0],
        ] {
            assert_eq!(
                decode_dual_connections_page(&body).map_err(|_| ()),
                Err(()),
                "body {body:?}"
            );
        }
        // A zero page count and an out-of-range page index cannot describe a
        // confirmed page.
        assert_eq!(
            decode_dual_connections_page(&[0, 0]).map_err(|_| ()),
            Err(())
        );
        assert_eq!(
            decode_dual_connections_page(&[1, 2]).map_err(|_| ()),
            Err(())
        );
        // A connection flag that is neither false nor true is not a confirmed
        // peer state.
        let mut body = peers_body(PEERS).to_vec();
        body[3] = 2;
        assert_eq!(
            decode_dual_connections_page(&body),
            Err(ModelError::InvalidDualConnectionsPage)
        );
    }
}
