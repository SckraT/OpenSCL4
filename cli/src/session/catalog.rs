//! The user-facing setting catalog backed by the modular device state.
//!
//! Every entry maps a stable [`SettingId`] to a value read from the confirmed
//! [`DeviceState`] and to the typed [`SessionCommand`] that writes it. The
//! catalog replaces the former driver-based settings registration: a setting is
//! listed only while the confirmed state reports it and the model exposes the
//! matching session command, so availability follows the measured device
//! report rather than a cached client copy.
//!
//! The JSON envelope and value types are the ones the CLI contract has always
//! used ([`Setting`], [`Value`], [`CategoryId`]); what changed is the source of
//! truth. Identifiers the privacy decision reserves — serial numbers and
//! Bluetooth addresses — have no entry and are refused as unsupported.

use std::borrow::Cow;

use openscl4_models::{
    AmbientNoiseCancelingMode, AmbientSoundModeCycle, AmbientSoundModeCycleState, AutoPowerOff,
    AutoPowerOffSetting, CaseFeatures, CaseLanguage, DeviceState, EasyChatSetting,
    EasyChatWaitTime, EqualizerSetting, LimitHighVolume, ListeningMode, ModelDriver, SoundMode,
    SoundModeSetting, SpatialAudioMode, SpatialAudioMusicMode, SpatialAudioState,
    SpatialAudioWrite, TransparencyMode, VolumeLimitRefreshRate,
};
use openscl4_session::{QuickPresetValues, SessionCommand};
use openscq30_lib::settings::{CategoryId, Equalizer, Range, Select, Setting, SettingId, Value};

/// The measured band frequencies of the common eight-band curve.
const EIGHT_BAND_HZ: [u16; 8] = [100, 200, 400, 800, 1600, 3200, 6400, 12800];
/// The nine measured Motion+ bands.
const NINE_BAND_HZ: [u16; 9] = [80, 150, 300, 500, 700, 1000, 5000, 8000, 12000];

/// Half-hour auto power off labels of the four-entry duration table.
const AUTO_POWER_OFF_DURATIONS: [&str; 4] = ["30m", "60m", "90m", "120m"];

/// The custom-profile marker the common equalizer registration writes.
const CUSTOM_PRESET_ID: u16 = 0xfefe;

/// Maximum reported volume; volume is carried in the state by the Motion+ only.
const VOLUME_MAX: u8 = 16;

/// The ordered categories and the settings they expose for one confirmed state.
pub fn categories(state: &DeviceState) -> Vec<(CategoryId, Vec<SettingId>)> {
    let mut categories = Vec::new();
    for (category, candidates) in [
        (CategoryId::General, GENERAL_SETTINGS),
        (CategoryId::SoundModes, SOUND_MODE_SETTINGS),
        (CategoryId::Equalizer, EQUALIZER_SETTINGS),
        (CategoryId::ButtonConfiguration, BUTTON_SETTINGS),
        (CategoryId::Case, CASE_SETTINGS),
        (CategoryId::LimitHighVolume, LIMIT_HIGH_VOLUME_SETTINGS),
        (CategoryId::DualConnections, DUAL_CONNECTIONS_SETTINGS),
        (CategoryId::Miscellaneous, MISC_SETTINGS),
        (CategoryId::DeviceInformation, INFORMATION_SETTINGS),
    ] {
        let settings = candidates
            .iter()
            .copied()
            .filter(|setting_id| setting(state, *setting_id).is_some())
            .collect::<Vec<_>>();
        if !settings.is_empty() {
            categories.push((category, settings));
        }
    }
    categories
}

const GENERAL_SETTINGS: &[SettingId] = &[SettingId::ResetButtonsToDefault, SettingId::PowerOff];
const SOUND_MODE_SETTINGS: &[SettingId] = &[
    SettingId::AmbientSoundMode,
    SettingId::NoiseCancelingMode,
    SettingId::TransparencyMode,
    SettingId::ManualNoiseCanceling,
    SettingId::WindNoiseSuppression,
    SettingId::GamingMode,
    SettingId::ListeningMode,
    SettingId::DefaultListeningMode,
    SettingId::NoiseCanceling,
    SettingId::NormalModeInCycle,
    SettingId::TransparencyModeInCycle,
    SettingId::NoiseCancelingModeInCycle,
    SettingId::SpatialAudio,
    SettingId::SpatialAudioMode,
    SettingId::SpatialAudioMusicMode,
];
const EQUALIZER_SETTINGS: &[SettingId] = &[SettingId::VolumeAdjustments];
const BUTTON_SETTINGS: &[SettingId] = &[SettingId::ButtonsEnabled];
const CASE_SETTINGS: &[SettingId] = &[
    SettingId::Atmospheric,
    SettingId::RemoteCamera,
    SettingId::FindDevice,
    SettingId::CaseSpatialAudio,
    SettingId::CaseLanguage,
];
const LIMIT_HIGH_VOLUME_SETTINGS: &[SettingId] = &[
    SettingId::LimitHighVolume,
    SettingId::LimitHighVolumeDbLimit,
    SettingId::LimitHighVolumeRefreshRate,
];
const DUAL_CONNECTIONS_SETTINGS: &[SettingId] = &[SettingId::DualConnections];
const MISC_SETTINGS: &[SettingId] = &[
    SettingId::WearingDetection,
    SettingId::TouchTone,
    SettingId::VoicePrompt,
    SettingId::LowBatteryPrompt,
    SettingId::WearingTone,
    SettingId::PowerOnBatteryNotice,
    SettingId::AmbientSoundPrompt,
    SettingId::Ldac,
    SettingId::SoundLeakCompensation,
    SettingId::SurroundSound,
    SettingId::TouchLock,
    SettingId::PressSensitivity,
    SettingId::Volume,
    SettingId::VolumeBalance,
    SettingId::AncPersonalizedToEarCanal,
    SettingId::EasyChat,
    SettingId::EasyChatWaitTime,
    SettingId::AutoPowerOff,
];
const INFORMATION_SETTINGS: &[SettingId] = &[
    SettingId::FirmwareVersion,
    SettingId::FirmwareVersionLeft,
    SettingId::FirmwareVersionRight,
    SettingId::CaseFirmwareVersion,
    SettingId::BatteryLevel,
    SettingId::BatteryLevelLeft,
    SettingId::BatteryLevelRight,
    SettingId::CaseBatteryLevel,
    SettingId::IsCharging,
    SettingId::TwsStatus,
    SettingId::HostDevice,
    SettingId::AirPressure,
];

/// Reads the confirmed value of one setting.
///
/// `None` means the connected model does not report the setting in its current
/// state, so it is neither listed nor writable. This is the availability rule
/// the former settings layer implemented per module.
pub fn setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
    use SettingId as Id;
    Some(match setting_id {
        Id::ResetButtonsToDefault if state.model.capabilities().button_reset => Setting::Action,
        Id::PowerOff if state.model.capabilities().power_off => Setting::Action,
        Id::AmbientSoundMode => {
            let capabilities = state.model.capabilities();
            if !capabilities.positioned_sound_mode_write && !capabilities.ambient_sound_mode_write {
                return None;
            }
            let options = sound_mode_options(state);
            select(&options, state.sound_mode?.code())
        }
        Id::NoiseCancelingMode => {
            let modes = state.model.ambient_noise_canceling_modes();
            if modes.is_empty()
                || !state
                    .model
                    .capabilities()
                    .ambient_noise_canceling_mode_write
            {
                return None;
            }
            let options = modes.iter().map(|mode| mode.code()).collect::<Vec<_>>();
            select(&options, state.ambient_noise_canceling_mode()?.code())
        }
        Id::TransparencyMode if state.model.capabilities().ambient_transparency_mode_write => {
            let options = state
                .model
                .ambient_transparency_modes()
                .iter()
                .map(|mode| mode.code())
                .collect::<Vec<_>>();
            select(&options, state.ambient_transparency_mode()?.code())
        }
        Id::ManualNoiseCanceling => {
            let extended = state.extended_sound_modes?;
            let value = i32::from(extended.manual_noise_canceling?);
            i32_range(0, 5, 1, value)
        }
        Id::WindNoiseSuppression => toggle(wind_noise_suppression(state)?),
        Id::GamingMode if state.model.capabilities().gaming_mode_write => {
            toggle(state.gaming_mode?)
        }
        Id::ListeningMode if state.model.capabilities().listening_mode_write => {
            select(&["Bluetooth", "Local"], state.listening_mode?.code())
        }
        Id::DefaultListeningMode if state.model.capabilities().default_listening_mode_write => {
            select(
                &["Bluetooth", "Local"],
                state.default_listening_mode?.code(),
            )
        }
        Id::NoiseCanceling if state.model.capabilities().noise_canceling_write => {
            toggle(state.noise_canceling?)
        }
        Id::NormalModeInCycle => toggle(ambient_cycle(state)?.normal),
        Id::TransparencyModeInCycle => toggle(ambient_cycle(state)?.transparency),
        Id::NoiseCancelingModeInCycle => toggle(ambient_cycle(state)?.noise_canceling),
        Id::VolumeAdjustments => {
            if !state.model.capabilities().equalizer_write || !state.equalizer_write_available() {
                // A driver that cannot confirm the write, or a TWS state that
                // does not permit it, leaves the equalizer unavailable rather
                // than exposing a setting that could not be confirmed.
                return None;
            }
            let equalizer = state.equalizer?;
            let bands = equalizer_band_hz(state.model)?;
            let value = equalizer.volume_adjustments[..bands.len()].to_vec();
            Setting::Equalizer {
                setting: Equalizer {
                    band_hz: Cow::Borrowed(bands),
                    fraction_digits: 1,
                    min: -120,
                    max: 134,
                },
                read_only: false,
                value,
            }
        }
        Id::Atmospheric => toggle(case_features(state)?.atmospheric),
        Id::RemoteCamera => toggle(case_features(state)?.remote_camera),
        Id::FindDevice => toggle(case_features(state)?.find_device),
        Id::CaseSpatialAudio => toggle(case_features(state)?.case_spatial_audio),
        Id::CaseLanguage if state.model.capabilities().case_language_write => select(
            &["Japanese", "English", "Chinese"],
            state.case_language?.code(),
        ),
        Id::ButtonsEnabled if state.model.capabilities().buttons_enabled_write => {
            toggle(buttons_enabled(state)?)
        }
        Id::SpatialAudio if state.model.capabilities().spatial_audio_write => {
            toggle(spatial_audio(state)?.enabled)
        }
        Id::SpatialAudioMode if state.model.capabilities().spatial_audio_content_write => {
            let options = state
                .model
                .spatial_audio_modes()
                .iter()
                .map(|mode| mode.code())
                .collect::<Vec<_>>();
            select(&options, spatial_audio(state)?.mode.code())
        }
        Id::SpatialAudioMusicMode if state.model.capabilities().spatial_audio_write => {
            let music_mode = spatial_audio(state)?.music_mode?;
            let options = state
                .model
                .spatial_audio_music_modes()
                .iter()
                .map(|mode| mode.code())
                .collect::<Vec<_>>();
            select(&options, music_mode.code())
        }
        Id::LimitHighVolume => toggle(limit_high_volume(state)?.enabled),
        Id::LimitHighVolumeDbLimit => {
            let limit = limit_high_volume(state)?;
            i32_range(75, 100, 5, i32::from(limit.db_limit))
        }
        Id::LimitHighVolumeRefreshRate => {
            let limit = limit_high_volume(state)?;
            select(&["RealTime", "10s", "1m"], limit.refresh_rate.code())
        }
        Id::DualConnections
            if state.model.capabilities().dual_connections_write
                || state.model.capabilities().dual_connections_peer_read =>
        {
            toggle(state.dual_connections_enabled()?)
        }
        Id::WearingDetection if state.model.capabilities().wearing_detection_write => {
            toggle(state.wearing_detection?)
        }
        Id::TouchTone if state.model.capabilities().touch_tone_write => toggle(state.touch_tone?),
        Id::VoicePrompt => toggle(voice_prompt(state)?),
        Id::LowBatteryPrompt => toggle(low_battery_prompt(state)?),
        Id::WearingTone => toggle(state.settings.wearing_tone?),
        Id::PowerOnBatteryNotice => toggle(state.settings.battery_alert?),
        Id::AmbientSoundPrompt => toggle(state.settings.ambient_sound_prompt?),
        Id::AutoPlayPause => toggle(state.settings.auto_play_pause?),
        Id::DolbyAudio => toggle(state.settings.dolby_audio?),
        Id::Ldac if state.model.capabilities().ldac_write => toggle(state.ldac_enabled()?),
        Id::SoundLeakCompensation if state.model.capabilities().sound_leak_compensation_write => {
            toggle(state.sound_leak_compensation?)
        }
        Id::SurroundSound if state.model.capabilities().surround_sound_write => {
            toggle(state.reported_surround_sound()?)
        }
        Id::TouchLock if state.model.capabilities().touch_lock_write => toggle(state.touch_lock?),
        Id::PressSensitivity if state.model.capabilities().press_sensitivity_write => {
            i32_range(0, 4, 1, i32::from(state.press_sensitivity?))
        }
        Id::Volume if state.model.capabilities().volume_write => {
            i32_range(0, i32::from(VOLUME_MAX), 1, i32::from(state.volume?))
        }
        Id::VolumeBalance if state.model.capabilities().volume_balance_write => {
            i32_range(-6, 6, 1, i32::from(volume_balance(state)?))
        }
        Id::AncPersonalizedToEarCanal
            if state
                .model
                .capabilities()
                .anc_personalized_to_ear_canal_write =>
        {
            toggle(state.anc_personalized_to_ear_canal?)
        }
        Id::EasyChat if state.model.capabilities().easy_chat_write => {
            toggle(state.easy_chat?.enabled)
        }
        Id::EasyChatWaitTime if state.model.capabilities().easy_chat_write => select(
            &["5s", "10s", "15s"],
            easy_chat_wait_time_code(state.easy_chat?.wait_time),
        ),
        Id::AutoPowerOff if state.model.capabilities().auto_power_off_write => {
            let current = state.auto_power_off?;
            if usize::from(state.model.auto_power_off_duration_count())
                != AUTO_POWER_OFF_DURATIONS.len()
            {
                return None;
            }
            let value = if current.enabled {
                *AUTO_POWER_OFF_DURATIONS.get(usize::from(current.duration))?
            } else {
                "disabled"
            };
            select(&["disabled", "30m", "60m", "90m", "120m"], value)
        }
        Id::FirmwareVersion => information(state.firmware_device?.to_string()),
        Id::FirmwareVersionLeft => information(state.firmware_left?.to_string()),
        Id::FirmwareVersionRight => information(state.firmware_right?.to_string()),
        Id::CaseFirmwareVersion => information(state.firmware_case?.to_string()),
        Id::BatteryLevel => information(format!("{}%", state.battery.device?)),
        Id::BatteryLevelLeft => information(format!("{}%", state.battery.left?)),
        Id::BatteryLevelRight => information(format!("{}%", state.battery.right?)),
        Id::CaseBatteryLevel => information(format!("{}%", state.battery.case?)),
        Id::IsCharging => information(match state.battery_charging? {
            true => "Charging".to_owned(),
            false => "NotCharging".to_owned(),
        }),
        Id::TwsStatus => information(match state.tws_connected? {
            true => "Connected".to_owned(),
            false => "Disconnected".to_owned(),
        }),
        Id::HostDevice => information(state.host_device?.code().to_owned()),
        Id::AirPressure => information(state.air_pressure?.to_string()),
        _ => return None,
    })
}

/// Translates the parsed value of a setting into the session command that
/// writes it.
///
/// The value has already been validated against the [`Setting`] the catalog
/// reported, so the conversions below only select the numeric or wire form the
/// session command expects. A setting the catalog can read but not write is
/// refused here as a typed translation error.
pub fn command(
    state: &DeviceState,
    setting_id: SettingId,
    value: &Value,
) -> Result<SessionCommand, CommandTranslationError> {
    use SettingId as Id;
    let bool_value = || value.try_as_bool().map_err(|_| CommandTranslationError);
    let i32_value = || value.try_as_i32().map_err(|_| CommandTranslationError);
    let code_value = || {
        value
            .try_as_str()
            .map(str::to_owned)
            .map_err(|_| CommandTranslationError)
    };
    Ok(match setting_id {
        Id::ResetButtonsToDefault => SessionCommand::ResetButtons,
        Id::PowerOff => SessionCommand::PowerOff,
        Id::AmbientSoundMode => ambient_sound_mode_command(state, &code_value()?)?,
        Id::NoiseCancelingMode => SessionCommand::SetAmbientNoiseCancelingMode(
            parse_ambient_noise_canceling_mode(&code_value()?)?,
        ),
        Id::TransparencyMode => {
            SessionCommand::SetTransparencyMode(parse_transparency_mode(&code_value()?)?)
        }
        Id::ManualNoiseCanceling => SessionCommand::SetExtendedManualNoiseCanceling(
            u8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?,
        ),
        Id::WindNoiseSuppression => {
            let enabled = bool_value()?;
            if state.model == ModelDriver::A3959 {
                SessionCommand::SetWindNoiseSuppression(enabled)
            } else {
                SessionCommand::SetExtendedWindNoiseSuppression(enabled)
            }
        }
        Id::GamingMode => SessionCommand::SetGamingMode(bool_value()?),
        Id::ListeningMode => {
            SessionCommand::SetListeningMode(parse_listening_mode(&code_value()?)?)
        }
        Id::DefaultListeningMode => {
            SessionCommand::SetDefaultListeningMode(parse_listening_mode(&code_value()?)?)
        }
        Id::NoiseCanceling => SessionCommand::SetNoiseCanceling(bool_value()?),
        Id::NormalModeInCycle => {
            let mut cycle = ambient_cycle(state).ok_or(CommandTranslationError)?;
            cycle.normal = bool_value()?;
            SessionCommand::SetAmbientSoundModeCycle(cycle)
        }
        Id::TransparencyModeInCycle => {
            let mut cycle = ambient_cycle(state).ok_or(CommandTranslationError)?;
            cycle.transparency = bool_value()?;
            SessionCommand::SetAmbientSoundModeCycle(cycle)
        }
        Id::NoiseCancelingModeInCycle => {
            let mut cycle = ambient_cycle(state).ok_or(CommandTranslationError)?;
            cycle.noise_canceling = bool_value()?;
            SessionCommand::SetAmbientSoundModeCycle(cycle)
        }
        Id::VolumeAdjustments => {
            let gains = value
                .try_as_i16_slice()
                .map_err(|_| CommandTranslationError)?;
            let bands = equalizer_band_hz(state.model).ok_or(CommandTranslationError)?;
            if gains.len() != bands.len() {
                return Err(CommandTranslationError);
            }
            let mut curve = [0i16; 10];
            curve[..gains.len()].copy_from_slice(gains);
            SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(EqualizerSetting {
                    preset_id: CUSTOM_PRESET_ID,
                    volume_adjustments: curve,
                }),
                ..Default::default()
            })
        }
        Id::Atmospheric => {
            let enabled = bool_value()?;
            case_feature_command(state, |features| features.atmospheric = enabled)
        }
        Id::RemoteCamera => {
            let enabled = bool_value()?;
            case_feature_command(state, |features| features.remote_camera = enabled)
        }
        Id::FindDevice => {
            let enabled = bool_value()?;
            case_feature_command(state, |features| features.find_device = enabled)
        }
        Id::CaseSpatialAudio => {
            let enabled = bool_value()?;
            case_feature_command(state, |features| features.case_spatial_audio = enabled)
        }
        Id::CaseLanguage => SessionCommand::SetCaseLanguage(parse_case_language(&code_value()?)?),
        Id::ButtonsEnabled => SessionCommand::SetButtonsEnabled(bool_value()?),
        Id::SpatialAudio => SessionCommand::SetSpatialAudio(SpatialAudioWrite {
            enabled: bool_value()?,
            mode: None,
            music_mode: None,
        }),
        Id::SpatialAudioMode => {
            SessionCommand::SetSpatialAudioContent(parse_spatial_audio_mode(&code_value()?)?)
        }
        Id::SpatialAudioMusicMode => {
            SessionCommand::SetSpatialAudioTracking(parse_spatial_audio_music_mode(&code_value()?)?)
        }
        Id::LimitHighVolume => {
            let limit = limit_high_volume(state).ok_or(CommandTranslationError)?;
            SessionCommand::SetLimitHighVolume {
                enabled: bool_value()?,
                db_limit: limit.db_limit,
            }
        }
        Id::LimitHighVolumeDbLimit => {
            let limit = limit_high_volume(state).ok_or(CommandTranslationError)?;
            SessionCommand::SetLimitHighVolume {
                enabled: limit.enabled,
                db_limit: u8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?,
            }
        }
        Id::LimitHighVolumeRefreshRate => {
            SessionCommand::SetLimitHighVolumeRefreshRate(parse_refresh_rate(&code_value()?)?)
        }
        Id::DualConnections => SessionCommand::SetDualConnections(bool_value()?),
        Id::WearingDetection => SessionCommand::SetWearingDetection(bool_value()?),
        Id::TouchTone => SessionCommand::SetTouchTone(bool_value()?),
        Id::VoicePrompt => SessionCommand::SetVoicePrompt(bool_value()?),
        Id::LowBatteryPrompt => SessionCommand::SetLowBatteryPrompt(bool_value()?),
        Id::WearingTone => SessionCommand::SetWearingTone(bool_value()?),
        Id::PowerOnBatteryNotice => SessionCommand::SetBatteryAlert(bool_value()?),
        Id::AmbientSoundPrompt => SessionCommand::SetAmbientSoundPrompt(bool_value()?),
        Id::AutoPlayPause => SessionCommand::SetAutoPlayPause(bool_value()?),
        Id::DolbyAudio => SessionCommand::SetDolbyAudio(bool_value()?),
        Id::Ldac => SessionCommand::SetLdac(bool_value()?),
        Id::SoundLeakCompensation => SessionCommand::SetSoundLeakCompensation(bool_value()?),
        Id::SurroundSound => SessionCommand::SetSurroundSound(bool_value()?),
        Id::TouchLock => SessionCommand::SetTouchLock(bool_value()?),
        Id::PressSensitivity => SessionCommand::SetPressSensitivity(
            u8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?,
        ),
        Id::Volume => SessionCommand::SetVolume(
            u8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?,
        ),
        Id::VolumeBalance => SessionCommand::SetVolumeBalance(
            i8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?,
        ),
        Id::AncPersonalizedToEarCanal => {
            SessionCommand::SetAncPersonalizedToEarCanal(bool_value()?)
        }
        Id::EasyChat => SessionCommand::SetEasyChat(EasyChatSetting::Enabled(bool_value()?)),
        Id::EasyChatWaitTime => SessionCommand::SetEasyChat(EasyChatSetting::WaitTime(
            parse_easy_chat_wait_time(&code_value()?)?,
        )),
        Id::AutoPowerOff => auto_power_off_command(
            state.auto_power_off.ok_or(CommandTranslationError)?,
            &code_value()?,
        )?,
        _ => return Err(CommandTranslationError),
    })
}

/// The catalog does not translate this parsed value into a session command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandTranslationError;

fn information(value: String) -> Setting {
    Setting::Information {
        translated_value: value.clone(),
        value,
    }
}

fn toggle(value: bool) -> Setting {
    Setting::Toggle { value }
}

fn i32_range(min: i32, max: i32, step: i32, value: i32) -> Setting {
    Setting::I32Range {
        setting: Range {
            range: min..=max,
            step,
        },
        value,
    }
}

fn select(options: &[&'static str], value: &str) -> Setting {
    Setting::Select {
        setting: Select {
            options: options
                .iter()
                .map(|option| Cow::Borrowed(*option))
                .collect(),
            localized_options: options.iter().map(|option| (*option).to_owned()).collect(),
        },
        value: Cow::Owned(value.to_owned()),
    }
}

fn sound_mode_options(state: &DeviceState) -> Vec<&'static str> {
    if state.sound_mode_setting().is_some() {
        return vec!["Normal", "NoiseCanceling", "Transparency"];
    }
    [
        SoundMode::NoiseCanceling,
        SoundMode::Transparency,
        SoundMode::Normal,
    ]
    .into_iter()
    .filter(|mode| state.model.supports_ambient_mode(*mode))
    .map(SoundMode::code)
    .collect()
}

fn ambient_sound_mode_command(
    state: &DeviceState,
    code: &str,
) -> Result<SessionCommand, CommandTranslationError> {
    let mode = parse_sound_mode(code).ok_or(CommandTranslationError)?;
    let command = if let Some(current) = state.sound_mode_setting() {
        let position = match mode {
            SoundMode::Normal => 6,
            SoundMode::NoiseCanceling => 11,
            SoundMode::Transparency if current.mode == SoundMode::Transparency => current.position,
            SoundMode::Transparency => 5,
            SoundMode::AirplaneMode => return Err(CommandTranslationError),
        };
        SessionCommand::SetSoundMode(SoundModeSetting { mode, position })
    } else {
        SessionCommand::SetAmbientSoundMode(mode)
    };
    Ok(command)
}

fn ambient_cycle(state: &DeviceState) -> Option<AmbientSoundModeCycle> {
    if let Some(cycle) = state.settings.ambient_sound_mode_cycle {
        return Some(cycle);
    }
    match state.ambient_sound_mode_cycle? {
        AmbientSoundModeCycleState::Shared(cycle) => Some(cycle),
        AmbientSoundModeCycleState::Tws {
            enabled,
            disconnected,
        } => match state.tws_connected {
            Some(true) => Some(enabled),
            Some(false) => Some(disconnected),
            None => None,
        },
    }
}

fn case_features(state: &DeviceState) -> Option<CaseFeatures> {
    let features = state.case_features?;
    state
        .model
        .capabilities()
        .case_features_write
        .then_some(features)
}

fn case_feature_command(
    state: &DeviceState,
    update: impl FnOnce(&mut CaseFeatures),
) -> SessionCommand {
    let mut features = state.case_features.unwrap_or_default();
    update(&mut features);
    SessionCommand::SetCaseFeatures(features)
}

fn spatial_audio(state: &DeviceState) -> Option<SpatialAudioState> {
    state.spatial_audio
}

fn limit_high_volume(state: &DeviceState) -> Option<LimitHighVolume> {
    state.settings.limit_high_volume
}

fn wind_noise_suppression(state: &DeviceState) -> Option<bool> {
    state
        .extended_sound_modes
        .and_then(|extended| extended.wind_noise_suppression)
        .or(state.settings.wind_noise_suppression)
}

fn voice_prompt(state: &DeviceState) -> Option<bool> {
    state
        .voice_prompt
        .or(state.settings.voice_prompt)
        .or(state.paired.and_then(|paired| paired.voice_prompt))
}

fn low_battery_prompt(state: &DeviceState) -> Option<bool> {
    state
        .settings
        .low_battery_prompt
        .or(state.paired.and_then(|paired| paired.low_battery_prompt))
}

fn buttons_enabled(state: &DeviceState) -> Option<bool> {
    state
        .settings
        .buttons_enabled
        .or(state.paired.and_then(|paired| paired.buttons_enabled))
}

fn volume_balance(state: &DeviceState) -> Option<i8> {
    let paired = state.paired?;
    paired.volume_balance
}

fn equalizer_band_hz(model: ModelDriver) -> Option<&'static [u16]> {
    // The stored curve carries the preset bands, while the user-facing setting
    // exposes the visible ones: eight on the common layout and nine on the
    // Motion+.
    match model.equalizer_bands() {
        8 | 10 => Some(&EIGHT_BAND_HZ),
        9 => Some(&NINE_BAND_HZ),
        _ => None,
    }
}

fn easy_chat_wait_time_code(wait_time: EasyChatWaitTime) -> &'static str {
    match wait_time {
        EasyChatWaitTime::FiveSeconds => "5s",
        EasyChatWaitTime::TenSeconds => "10s",
        EasyChatWaitTime::FifteenSeconds => "15s",
    }
}

fn auto_power_off_command(
    current: AutoPowerOff,
    code: &str,
) -> Result<SessionCommand, CommandTranslationError> {
    if code.eq_ignore_ascii_case("disabled") {
        return Ok(SessionCommand::SetAutoPowerOff(
            AutoPowerOffSetting::Disabled,
        ));
    }
    let duration = AUTO_POWER_OFF_DURATIONS
        .iter()
        .position(|duration| duration.eq_ignore_ascii_case(code))
        .and_then(|index| u8::try_from(index).ok())
        .ok_or(CommandTranslationError)?;
    // The duration index is retained while the switch is disabled, so the
    // command keeps the reported table entry when re-enabling.
    let _ = current;
    Ok(SessionCommand::SetAutoPowerOff(
        AutoPowerOffSetting::Enabled(duration),
    ))
}

fn parse_sound_mode(code: &str) -> Option<SoundMode> {
    [
        SoundMode::NoiseCanceling,
        SoundMode::Transparency,
        SoundMode::Normal,
        SoundMode::AirplaneMode,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
}

fn parse_ambient_noise_canceling_mode(
    code: &str,
) -> Result<AmbientNoiseCancelingMode, CommandTranslationError> {
    [
        AmbientNoiseCancelingMode::Transport,
        AmbientNoiseCancelingMode::Outdoor,
        AmbientNoiseCancelingMode::Indoor,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

fn parse_transparency_mode(code: &str) -> Result<TransparencyMode, CommandTranslationError> {
    [
        TransparencyMode::FullyTransparent,
        TransparencyMode::VocalMode,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

fn parse_listening_mode(code: &str) -> Result<ListeningMode, CommandTranslationError> {
    [ListeningMode::Bluetooth, ListeningMode::Local]
        .into_iter()
        .find(|mode| mode.code().eq_ignore_ascii_case(code))
        .ok_or(CommandTranslationError)
}

fn parse_case_language(code: &str) -> Result<CaseLanguage, CommandTranslationError> {
    [
        CaseLanguage::Japanese,
        CaseLanguage::English,
        CaseLanguage::Chinese,
    ]
    .into_iter()
    .find(|language| language.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

fn parse_spatial_audio_mode(code: &str) -> Result<SpatialAudioMode, CommandTranslationError> {
    [
        SpatialAudioMode::Music,
        SpatialAudioMode::Podcast,
        SpatialAudioMode::Movie,
        SpatialAudioMode::Gaming,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

fn parse_spatial_audio_music_mode(
    code: &str,
) -> Result<SpatialAudioMusicMode, CommandTranslationError> {
    [
        SpatialAudioMusicMode::Fixed,
        SpatialAudioMusicMode::HeadTracking,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

fn parse_refresh_rate(code: &str) -> Result<VolumeLimitRefreshRate, CommandTranslationError> {
    [
        VolumeLimitRefreshRate::RealTime,
        VolumeLimitRefreshRate::TenSeconds,
        VolumeLimitRefreshRate::OneMinute,
    ]
    .into_iter()
    .find(|rate| rate.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

fn parse_easy_chat_wait_time(code: &str) -> Result<EasyChatWaitTime, CommandTranslationError> {
    match code {
        code if code.eq_ignore_ascii_case("5s") => Ok(EasyChatWaitTime::FiveSeconds),
        code if code.eq_ignore_ascii_case("10s") => Ok(EasyChatWaitTime::TenSeconds),
        code if code.eq_ignore_ascii_case("15s") => Ok(EasyChatWaitTime::FifteenSeconds),
        _ => Err(CommandTranslationError),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openscl4_session::{ConnectionState, SessionRunner};
    use openscl4_transport::{ConnectTarget, RedactedMac};
    use openscl4_transport_mock::VirtualSoundcoreDevice;

    async fn a3954_state() -> DeviceState {
        let handle = SessionRunner::start(
            VirtualSoundcoreDevice,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        );
        let view = handle.confirmed_view().await.expect("confirmed state");
        handle.close().await.expect("close session");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a ready A3954");
        };
        state
    }

    #[tokio::test]
    async fn a3954_catalog_reports_the_confirmed_settings() {
        let state = a3954_state().await;
        let categories = categories(&state);
        let ids = categories
            .iter()
            .flat_map(|(_, settings)| settings.iter().copied())
            .collect::<Vec<_>>();
        for expected in [
            SettingId::AmbientSoundMode,
            SettingId::VolumeAdjustments,
            SettingId::WearingDetection,
            SettingId::Ldac,
            SettingId::DualConnections,
            SettingId::CaseLanguage,
            SettingId::SpatialAudio,
            SettingId::EasyChat,
            SettingId::LimitHighVolume,
            SettingId::LowBatteryPrompt,
            SettingId::FirmwareVersionLeft,
            SettingId::BatteryLevelLeft,
            SettingId::TwsStatus,
        ] {
            assert!(ids.contains(&expected), "{expected:?} should be listed");
        }
        for unsupported in [
            SettingId::SerialNumber,
            SettingId::CustomEqualizerProfile,
            SettingId::ImportCustomEqualizerProfiles,
        ] {
            assert!(
                !ids.contains(&unsupported),
                "{unsupported:?} must not be exposed"
            );
        }
    }

    #[tokio::test]
    async fn a3954_sound_mode_translates_to_a_confirmed_write() {
        let state = a3954_state().await;
        let command =
            command(&state, SettingId::AmbientSoundMode, &Value::from("Normal")).expect("write");
        assert_eq!(
            command,
            SessionCommand::SetSoundMode(SoundModeSetting {
                mode: SoundMode::Normal,
                position: 6,
            })
        );
    }

    #[tokio::test]
    async fn an_unknown_setting_has_no_command() {
        let state = a3954_state().await;
        assert!(
            command(&state, SettingId::WindNoiseDetected, &Value::Bool(false)).is_err(),
            "an unsupported setting must not translate to a command"
        );
    }

    #[tokio::test]
    async fn a_disconnected_tws_earbud_leaves_the_equalizer_unavailable() {
        use openscl4_transport::TransportProvider;
        use openscl4_transport_mock::VirtualA3031;

        async fn catalog_ids(provider: impl TransportProvider) -> Vec<SettingId> {
            let handle = SessionRunner::start(
                provider,
                ConnectTarget {
                    mac: RedactedMac::from_octets([0; 6]),
                    service: None,
                },
            );
            let view = handle.confirmed_view().await.expect("confirmed state");
            handle.close().await.expect("close");
            let ConnectionState::Ready(state) = view.connection else {
                panic!("expected a ready A3031");
            };
            categories(&state)
                .into_iter()
                .flat_map(|(_, setting_ids)| setting_ids)
                .collect()
        }

        let connected = catalog_ids(VirtualA3031).await;
        let disconnected = catalog_ids(VirtualA3031::with_disconnected_tws()).await;
        assert!(
            connected.contains(&SettingId::VolumeAdjustments),
            "the connected pair exposes the equalizer"
        );
        assert!(
            !disconnected.contains(&SettingId::VolumeAdjustments),
            "a disconnected TWS pair leaves the equalizer unavailable"
        );
        // The rest of the catalog stays readable in the disconnected state.
        assert!(disconnected.contains(&SettingId::TouchTone));
    }

    #[test]
    fn value_parsers_reject_unknown_codes() {
        assert_eq!(parse_sound_mode("unknown"), None);
        assert_eq!(
            parse_refresh_rate("10s"),
            Ok(VolumeLimitRefreshRate::TenSeconds)
        );
    }
}
