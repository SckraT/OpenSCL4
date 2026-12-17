//! The shared option, light, and sound-mode helpers of the setting catalog.

use std::borrow::Cow;

use openscl4_models::{
    A3959MultiScene, A3959NoiseCancelingMode, AmbientNoiseCancelingMode, AmbientSoundModeCycle,
    AmbientSoundModeCycleState, AutoPowerOffSetting, ButtonAction, CaseFeatures, CaseLanguage,
    ColorfulLightsMode, ColorfulLightsSetting, DeviceState, DoublePressConfiguration,
    EasyChatWaitTime, ExtendedSoundModeSetting, LimitHighVolume, ListeningMode,
    ManagedSoundModeField, ModelDriver, MultiSceneNoiseCanceling, NoiseCancelingMode,
    PostSleepAudio, RgbColor, SleepAudio, SoundMode, SoundModeSetting, SpatialAudioMode,
    SpatialAudioMusicMode, SpatialAudioState, TransparencyMode, TransportationMode,
    VolumeLimitRefreshRate,
};
use openscl4_session::SessionCommand;
use openscq30_lib::settings::{ModifiableSelectCommand, Range, Select, Setting, SettingId, Value};
use palette::{Hsv, IntoColor, Srgb, rgb::Rgb};

use crate::i18n::fl;

use super::labels::localized_option_label;
use super::{
    A3116_AUTO_POWER_OFF_DURATIONS, A3116_AUTO_POWER_OFF_LABELS, A3947_NOISE_CANCELING_MODES,
    A3955_NOISE_CANCELING_MODES, A3959_MULTI_SCENE_CUSTOM, A3959_MULTI_SCENE_MODES,
    CommandTranslationError, DOUBLE_PRESS_ACTIONS, FIVE_TO_SIXTY_MINUTES,
    FIVE_TO_SIXTY_MINUTES_LABELS, HALF_HOUR_INCREMENTS, HALF_HOUR_INCREMENTS_LABELS, LIGHTS_MODES,
    LocalWrite, RememberedStrengths, TEN_TO_SIXTY_MINUTES, TEN_TO_SIXTY_MINUTES_LABELS,
};

/// The local profile operation of a setting, if it has one.
pub(super) fn local_command(
    setting_id: SettingId,
    value: &Value,
) -> Result<Option<LocalWrite>, CommandTranslationError> {
    use SettingId as Id;
    Ok(match setting_id {
        Id::CustomEqualizerProfile => match value {
            Value::ModifiableSelectCommand(ModifiableSelectCommand::Add(name)) => {
                Some(LocalWrite::SaveProfile(name.to_string()))
            }
            Value::ModifiableSelectCommand(ModifiableSelectCommand::Remove(name)) => {
                Some(LocalWrite::DeleteProfile(name.to_string()))
            }
            _ => None,
        },
        Id::ImportCustomEqualizerProfiles => match value {
            Value::String(document) => Some(LocalWrite::ImportProfiles(document.to_string())),
            _ => return Err(CommandTranslationError),
        },
        Id::ExportCustomEqualizerProfiles => match value {
            Value::StringVec(names) => Some(LocalWrite::SelectExportProfiles(
                names.iter().map(ToString::to_string).collect(),
            )),
            _ => return Err(CommandTranslationError),
        },
        Id::ExportCustomEqualizerProfilesOutput => return Err(CommandTranslationError),
        _ => None,
    })
}

/// The double-press action of a model that reports the single configuration byte.
pub(super) fn double_press_setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
    if setting_id != SettingId::DoublePress || !state.model.capabilities().button_double_press_write
    {
        return None;
    }
    let value = match state.settings.button_double_press? {
        DoublePressConfiguration::Disabled => None,
        DoublePressConfiguration::Action(ButtonAction::BassUp) => Some("BassUp"),
    };
    Some(optional_select(DOUBLE_PRESS_ACTIONS, value))
}

pub(super) fn double_press_command(
    state: &DeviceState,
    value: &Value,
) -> Result<SessionCommand, CommandTranslationError> {
    if !state.model.capabilities().button_double_press_write {
        return Err(CommandTranslationError);
    }
    let action = match value
        .try_as_optional_str()
        .map_err(|_| CommandTranslationError)?
    {
        Some(name) if name.eq_ignore_ascii_case("BassUp") => Some(ButtonAction::BassUp),
        Some(_) => return Err(CommandTranslationError),
        None => None,
    };
    Ok(SessionCommand::SetButtonDoublePress(action))
}

/// Builds the read-out of one colorful-light field.
pub(super) fn lights_setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
    if !state.model.capabilities().colorful_lights {
        return None;
    }
    let lights = state.paired?.colorful_lights?;
    use SettingId as Id;
    Some(match setting_id {
        Id::LightsEnabled => toggle(lights.enabled?),
        Id::LightsBrightness => i32_range(1, 10, 1, i32::from(lights.brightness?)),
        Id::AutoLightsOffMinutes => {
            i32_range(1, 120, 1, i32::from(lights.auto_lights_off_minutes?))
        }
        Id::LightsMode => select(LIGHTS_MODES, lights.mode?.code()),
        Id::LightsColor => Setting::HueColorPicker {
            hue: color_hue(lights.color),
        },
        _ => return None,
    })
}

pub(super) fn lights_command(
    state: &DeviceState,
    setting_id: SettingId,
    value: &Value,
) -> Result<SessionCommand, CommandTranslationError> {
    if lights_setting(state, setting_id).is_none() {
        return Err(CommandTranslationError);
    }
    use SettingId as Id;
    let setting = match setting_id {
        Id::LightsEnabled => ColorfulLightsSetting::Enabled(
            value.try_as_bool().map_err(|_| CommandTranslationError)?,
        ),
        Id::LightsBrightness => ColorfulLightsSetting::Brightness(
            u8::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                .map_err(|_| CommandTranslationError)?,
        ),
        Id::AutoLightsOffMinutes => ColorfulLightsSetting::AutoLightsOffMinutes(
            u8::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                .map_err(|_| CommandTranslationError)?,
        ),
        Id::LightsMode => ColorfulLightsSetting::Mode(parse_lights_mode(
            value.try_as_str().map_err(|_| CommandTranslationError)?,
        )?),
        Id::LightsColor => ColorfulLightsSetting::Color(hue_to_color(
            value.try_as_f32().map_err(|_| CommandTranslationError)?,
        )),
        _ => return Err(CommandTranslationError),
    };
    Ok(SessionCommand::SetColorfulLights(setting))
}

fn parse_lights_mode(code: &str) -> Result<ColorfulLightsMode, CommandTranslationError> {
    [
        ColorfulLightsMode::LightOn,
        ColorfulLightsMode::Breathing,
        ColorfulLightsMode::Flash,
        ColorfulLightsMode::MusicFollows,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

/// Renders a hue-picker value the way the legacy colorful-lights handler did.
fn hue_to_color(hue: f32) -> RgbColor {
    let rgb: Rgb = Hsv::new(hue, 1.0, 1.0).into_color();
    let rgb: Rgb<_, u8> = rgb.into_format();
    RgbColor {
        red: rgb.red,
        green: rgb.green,
        blue: rgb.blue,
    }
}

/// Reads the hue of the reported color the way the legacy handler did.
fn color_hue(color: RgbColor) -> f32 {
    let rgb = Srgb::new(
        f32::from(color.red) / 255.0,
        f32::from(color.green) / 255.0,
        f32::from(color.blue) / 255.0,
    );
    let hsv: Hsv = rgb.into_color();
    hsv.hue.into_positive_degrees()
}

pub(super) fn optional_select(options: &[&'static str], value: Option<&'static str>) -> Setting {
    let labels: Vec<&'static str> = options.iter().map(|code| displayed_option(code)).collect();
    optional_select_with_labels(options, &labels, value)
}

/// An optional select whose displayed values are not its codes, such as the one-choice-per-table option sets that
/// share a code with another setting.
fn optional_select_with_labels(
    options: &[&'static str],
    labels: &[&'static str],
    value: Option<&'static str>,
) -> Setting {
    Setting::OptionalSelect {
        setting: Select {
            options: options
                .iter()
                .map(|option| Cow::Borrowed(*option))
                .collect(),
            localized_options: labels
                .iter()
                .map(|label| localized_option_label(label))
                .collect(),
        },
        value: value.map(Cow::Borrowed),
    }
}

pub(super) fn information(value: String) -> Setting {
    Setting::Information {
        translated_value: value.clone(),
        value,
    }
}

/// A read-only information entry whose displayed form differs from its value.
pub(super) fn information_with_translation(value: String, translated_value: &str) -> Setting {
    Setting::Information {
        value,
        translated_value: translated_value.to_owned(),
    }
}

/// The charging information row of a single battery or one earbud.
///
/// The stable value is the legacy `IsBatteryCharging` spelling, so a caller that
/// compares values keeps working; the displayed form is the translated phrase
/// the release window showed for the same flag.
pub(super) fn charging_text(charging: bool) -> Setting {
    if charging {
        information_with_translation("Charging".to_owned(), &fl!("charging"))
    } else {
        information_with_translation("NotCharging".to_owned(), &fl!("not-charging"))
    }
}

/// The stable option code of one confirmed D1301 sleep-audio choice, for a caller that formats the value itself.
pub fn sleep_audio_code(audio: SleepAudio) -> Option<&'static str> {
    Some(match (audio.enabled?, audio.action) {
        (false, _) => "KeepAudio",
        (true, PostSleepAudio::Pause) => "PauseAudio",
        (true, PostSleepAudio::PlayLocal) => "PlayLocalAudio",
    })
}

pub(super) fn toggle(value: bool) -> Setting {
    Setting::Toggle { value }
}

pub(super) fn i32_range(min: i32, max: i32, step: i32, value: i32) -> Setting {
    Setting::I32Range {
        setting: Range {
            range: min..=max,
            step,
        },
        value,
    }
}

pub(super) fn select(options: &[&'static str], value: &str) -> Setting {
    let labels: Vec<&'static str> = options.iter().map(|code| displayed_option(code)).collect();
    select_with_labels(options, &labels, value)
}

/// A select whose displayed values are not its codes, such as the two settings that share the `10s` code.
pub(super) fn select_with_labels(
    options: &[&'static str],
    labels: &[&'static str],
    value: &str,
) -> Setting {
    Setting::Select {
        setting: Select {
            options: options
                .iter()
                .map(|option| Cow::Borrowed(*option))
                .collect(),
            localized_options: labels
                .iter()
                .map(|label| localized_option_label(label))
                .collect(),
        },
        value: Cow::Owned(value.to_owned()),
    }
}

/// A write-only action whose choices are offered without any selected value.
///
/// The display labels are localized through the shared Fluent catalog, while
/// the option codes remain the stable protocol vocabulary the command maps.
pub(super) fn action_select(options: &[&'static str], labels: &[&'static str]) -> Setting {
    Setting::ActionSelect {
        setting: Select {
            options: options
                .iter()
                .map(|option| Cow::Borrowed(*option))
                .collect(),
            localized_options: labels
                .iter()
                .map(|label| localized_option_label(label))
                .collect(),
        },
    }
}

/// The displayed English value of a stable option code: what a page shows instead of the code.
///
/// A code that a page already shows as its own word needs no entry and is returned unchanged. The window's
/// localization catalogue translates the displayed value, so a protocol identifier never becomes a label and an
/// English source stays the same in every language. Codes whose displayed value can only be told apart by their
/// setting - the limiter's refresh rate and the Easy Chat wait time share `10s` - are not in this table; each of
/// those settings has its own label table next to its option list.
///
/// The shared catalog and the desktop pilot's Sound modes page read their displayed values from this one table, so
/// the release clients and the window cannot show different words for the same code.
pub fn displayed_option(code: &'static str) -> &'static str {
    match code {
        // the button-action identifiers
        "VolumeUp" => "Volume up",
        "VolumeDown" => "Volume down",
        "PreviousSong" => "Previous song",
        "NextSong" => "Next song",
        "AmbientSoundMode" => "Ambient sound mode",
        "VoiceAssistant" => "Voice assistant",
        "PlayPause" => "Play/pause",
        "BassUp" => "Bass up",
        "NoiseCanceling" => "Noise canceling",
        "GamingMode" => "Gaming mode",
        "ChangeMode" => "Change mode",
        "DeclineCall" => "Decline call",
        "AnswerCall" => "Answer call",
        // the shared ambient and noise-canceling sub-modes
        "MultiScene" => "Multi-Scene",
        "FullyTransparent" => "Fully Transparent",
        "VocalMode" => "Vocal Mode",
        // how the sound gets to the device, and where it comes from
        "Local" => "Stored on the earbuds",
        // the colorful lights
        "LightOn" => "Steady light",
        "MusicFollows" => "Follows the music",
        // spatial audio
        "HeadTracking" => "Head tracking",
        // the D1301 sleep behavior
        "KeepAudio" => "Keep playing",
        "PauseAudio" => "Pause the audio",
        "PlayLocalAudio" => "Play the audio stored on the earbuds",
        _ => code,
    }
}

pub(super) fn sound_mode_options(state: &DeviceState) -> Vec<&'static str> {
    if state.sound_mode_setting().is_some() {
        return vec!["Normal", "NoiseCanceling", "Transparency"];
    }
    // The ambient choices, their order and the model filter are the shared client rule
    // (`openscq30_lib::client::sound_mode::ambient_mode_choices`), the same one the desktop pilot draws its tiles
    // from, so the CLI contract and the page cannot offer different modes for one model.
    openscq30_lib::client::sound_mode::ambient_mode_choices(state.model)
        .into_iter()
        .map(SoundMode::code)
        .collect()
}

pub(super) fn ambient_sound_mode_command(
    state: &DeviceState,
    code: &str,
    strengths: &RememberedStrengths,
) -> Result<SessionCommand, CommandTranslationError> {
    let mode = parse_sound_mode(code).ok_or(CommandTranslationError)?;
    let command = if let Some(current) = state.sound_mode_setting() {
        // Selecting the mode the device already reports is a no-op for the
        // legacy handler: it kept the slider position instead of moving it, so
        // the strength survives a repeated selection. A mode change restores
        // the strength the legacy handler remembered for the target mode, which
        // starts at the legacy minimum when the run has not seen it yet.
        let position = match mode {
            SoundMode::Normal if current.mode == SoundMode::Normal => current.position,
            SoundMode::Normal => 6,
            SoundMode::NoiseCanceling if current.mode == SoundMode::NoiseCanceling => {
                current.position
            }
            SoundMode::NoiseCanceling => strengths.noise_canceling_slider(),
            SoundMode::Transparency if current.mode == SoundMode::Transparency => current.position,
            SoundMode::Transparency => strengths.transparency_slider(),
            SoundMode::AirplaneMode => return Err(CommandTranslationError),
        };
        SessionCommand::SetSoundMode(SoundModeSetting { mode, position })
    } else {
        SessionCommand::SetAmbientSoundMode(mode)
    };
    Ok(command)
}

/// The A3959 multi-scene value the confirmed sound-mode block reports.
///
/// The legacy enum spells the first scenario `Transport`; the unoffered custom
/// value is still reported by the state parser, exactly as the legacy setting
/// reported it next to its three options.
pub(super) fn a3959_multi_scene_code(state: &DeviceState) -> Option<&'static str> {
    Some(match state.a3959_sound_modes()?.multi_scene {
        Some(A3959MultiScene::Transportation) => A3959_MULTI_SCENE_MODES[0],
        Some(A3959MultiScene::Outdoor) => A3959_MULTI_SCENE_MODES[1],
        Some(A3959MultiScene::Indoor) => A3959_MULTI_SCENE_MODES[2],
        None => A3959_MULTI_SCENE_CUSTOM,
    })
}

pub(super) fn ambient_cycle(state: &DeviceState) -> Option<AmbientSoundModeCycle> {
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

pub(super) fn case_features(state: &DeviceState) -> Option<CaseFeatures> {
    let features = state.case_features?;
    state
        .model
        .capabilities()
        .case_features_write
        .then_some(features)
}

pub(super) fn case_feature_command(
    state: &DeviceState,
    update: impl FnOnce(&mut CaseFeatures),
) -> SessionCommand {
    let mut features = state.case_features.unwrap_or_default();
    update(&mut features);
    SessionCommand::SetCaseFeatures(features)
}

pub(super) fn spatial_audio(state: &DeviceState) -> Option<SpatialAudioState> {
    state.spatial_audio
}

pub(super) fn limit_high_volume(state: &DeviceState) -> Option<LimitHighVolume> {
    state.settings.limit_high_volume
}

pub(super) fn wind_noise_suppression(state: &DeviceState) -> Option<bool> {
    if let Some(value) = state.a3954_wind_noise_suppression() {
        return Some(value);
    }
    if let Some(value) = state.managed_sound_mode_value(ManagedSoundModeField::WindNoiseSuppression)
    {
        return Some(value == 1);
    }
    if let Some(modes) = state.a3959_sound_modes() {
        return Some(modes.wind_noise_suppression);
    }
    if let Some(ExtendedSoundModeSetting::WindNoiseSuppression(enabled)) =
        state.extended_submode_observed(ExtendedSoundModeSetting::WindNoiseSuppression(false))
    {
        return Some(enabled);
    }
    state.settings.wind_noise_suppression
}

/// The wind-detection flag the confirmed state reports.
///
/// The A3959 carries it in its own sound-mode block; the A3947 and A3955 keep
/// it in the shared extended block. A state without the bit has no value, so
/// the read-only setting is not listed.
pub(super) fn wind_noise_detected(state: &DeviceState) -> Option<bool> {
    if let Some(modes) = state.a3959_sound_modes() {
        return Some(modes.wind_noise_detected);
    }
    if let Some(detected) = state.legacy_wind_noise_detected() {
        return Some(detected);
    }
    state.extended_wind_noise_detected()
}

/// The manual ANC strength the state reports.
///
/// The A3954 stores one slider position for the active mode, so its strength is
/// listed only while the confirmed mode is noise canceling, with the legacy
/// 1..=5 range and the position-six mapping. The A3959 carries its own level in
/// the sound-mode block, and the extended-sound-mode models report a level in
/// their own block.
pub(super) fn manual_noise_canceling_setting(state: &DeviceState) -> Option<Setting> {
    if let Some(level) = state.managed_sound_mode_value(ManagedSoundModeField::ManualNoiseCanceling)
    {
        return Some(i32_range(1, 5, 1, i32::from(level)));
    }
    if let Some(current) = state.sound_mode_setting() {
        return (current.mode == SoundMode::NoiseCanceling && (7..=11).contains(&current.position))
            .then(|| i32_range(1, 5, 1, i32::from(current.position - 6)));
    }
    if let Some(modes) = state.a3959_sound_modes() {
        return Some(i32_range(1, 5, 1, i32::from(modes.manual_noise_canceling)));
    }
    let ExtendedSoundModeSetting::ManualNoiseCanceling(level) =
        state.extended_submode_observed(ExtendedSoundModeSetting::ManualNoiseCanceling(1))?
    else {
        return None;
    };
    if is_dual_battery(state.model) {
        let name = NAMED_MANUAL_LEVELS.get(usize::from(level.checked_sub(1)?))?;
        Some(select(&NAMED_MANUAL_LEVELS, name))
    } else {
        Some(i32_range(1, 5, 1, i32::from(level)))
    }
}

/// The manual transparency strength the state reports.
///
/// Only the A3954 has a transparency half on its slider: the strength is
/// listed while the confirmed mode is transparency, with the legacy 1..=5 range
/// and the mirrored position mapping (`position = 6 - strength`).
pub(super) fn manual_transparency_setting(state: &DeviceState) -> Option<Setting> {
    if let Some(level) = state.managed_sound_mode_value(ManagedSoundModeField::ManualTransparency) {
        return Some(i32_range(1, 5, 1, i32::from(level)));
    }
    let current = state.sound_mode_setting()?;
    (current.mode == SoundMode::Transparency && (1..=5).contains(&current.position))
        .then(|| i32_range(1, 5, 1, i32::from(6 - current.position)))
}

/// The legacy name of one reported P40i adaptive noise-canceling level.
pub(super) fn adaptive_noise_canceling_code(level: u8) -> Option<String> {
    Some(
        match level {
            1 => "Weak",
            2 => "Moderate",
            3 => "Strong",
            _ => return None,
        }
        .to_owned(),
    )
}

/// The noise-canceling sub-mode options the model's legacy registration offers.
pub(super) fn extended_noise_canceling_modes(
    model: ModelDriver,
) -> Option<&'static [&'static str]> {
    match model {
        ModelDriver::A3947 => Some(&A3947_NOISE_CANCELING_MODES),
        ModelDriver::A3955 => Some(&A3955_NOISE_CANCELING_MODES),
        ModelDriver::A3957 => Some(&["Manual", "Transportation"]),
        ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968 => {
            Some(&["Manual", "Adaptive"])
        }
        _ => None,
    }
}

pub(super) const NAMED_MANUAL_LEVELS: [&str; 3] = ["Weak", "Moderate", "Strong"];

/// The noise-canceling sub-modes of the packed A3035/A3062 registration order.
const PACKED_CUSTOM_NOISE_CANCELING_MODES: [&str; 2] = ["Custom", "Adaptive"];
/// The noise-canceling sub-modes of the packed A3040 registration order.
const PACKED_MANUAL_NOISE_CANCELING_MODES: [&str; 2] = ["Manual", "Adaptive"];
/// The D1202 family's noise-canceling sub-modes in the legacy enum order.
const D1202_NOISE_CANCELING_MODES: [&str; 3] = ["Manual", "Adaptive", "MultiScene"];
/// The A3040 transparency sub-modes in the legacy enum order.
const TALK_MODE_TRANSPARENCY_MODES: [&str; 2] = ["TalkMode", "Manual"];
/// The D1202 family's transparency sub-modes in the legacy enum order.
const D1202_TRANSPARENCY_MODES: [&str; 2] = ["FullyTransparent", "VocalMode"];
/// The D1202 family's adaptive strengths in the legacy enum order.
pub(super) const D1202_ADAPTIVE_LEVELS: [&str; 3] = ["Weak", "Moderate", "Strong"];

/// The managed sound-mode block's noise-canceling sub-modes, by model.
///
/// The packed A3035/A3062 registration calls its first sub-mode `Custom`, the
/// A3040 registration calls it `Manual`, and the D1202 family adds the
/// `MultiScene` scenario. The values are the models' own wire bytes.
pub(super) fn managed_noise_canceling_modes(model: ModelDriver) -> Option<&'static [&'static str]> {
    match model {
        ModelDriver::A3035 | ModelDriver::A3062 => Some(&PACKED_CUSTOM_NOISE_CANCELING_MODES),
        ModelDriver::A3040 => Some(&PACKED_MANUAL_NOISE_CANCELING_MODES),
        ModelDriver::D1202 | ModelDriver::D1202C => Some(&D1202_NOISE_CANCELING_MODES),
        _ => None,
    }
}

/// The wire value of one managed sound-mode option code.
///
/// The option tables are the models' legacy enum orders, so a position is also
/// the model's own wire byte.
pub(super) fn managed_option_value(
    options: &[&str],
    code: &str,
) -> Result<u8, CommandTranslationError> {
    options
        .iter()
        .position(|option| *option == code)
        .and_then(|index| u8::try_from(index).ok())
        .ok_or(CommandTranslationError)
}

/// The managed sound-mode block's transparency sub-modes, by model.
pub(super) fn managed_transparency_modes(model: ModelDriver) -> Option<&'static [&'static str]> {
    match model {
        ModelDriver::A3040 => Some(&TALK_MODE_TRANSPARENCY_MODES),
        ModelDriver::D1202 | ModelDriver::D1202C => Some(&D1202_TRANSPARENCY_MODES),
        _ => None,
    }
}

pub(super) fn is_dual_battery(model: ModelDriver) -> bool {
    matches!(
        model,
        ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
    )
}

pub(super) fn voice_prompt(state: &DeviceState) -> Option<bool> {
    state
        .voice_prompt
        .or(state.settings.voice_prompt)
        .or(state.paired.and_then(|paired| paired.voice_prompt))
}

pub(super) fn low_battery_prompt(state: &DeviceState) -> Option<bool> {
    state
        .settings
        .low_battery_prompt
        .or(state.paired.and_then(|paired| paired.low_battery_prompt))
}

pub(super) fn buttons_enabled(state: &DeviceState) -> Option<bool> {
    state
        .settings
        .buttons_enabled
        .or(state.paired.and_then(|paired| paired.buttons_enabled))
}

pub(super) fn volume_balance(state: &DeviceState) -> Option<i8> {
    let paired = state.paired?;
    paired.volume_balance
}

pub(super) fn easy_chat_wait_time_code(wait_time: EasyChatWaitTime) -> &'static str {
    match wait_time {
        EasyChatWaitTime::FiveSeconds => "5s",
        EasyChatWaitTime::TenSeconds => "10s",
        EasyChatWaitTime::FifteenSeconds => "15s",
    }
}

/// The auto power off labels and whether the model has a `disabled` value.
fn auto_power_off_table(
    model: ModelDriver,
) -> Option<(&'static [&'static str], &'static [&'static str], bool)> {
    match model {
        // The A3116 registration exposes its own four durations and no
        // disabling value; the identifiers are the legacy enum variant names.
        ModelDriver::A3116 => Some((
            &A3116_AUTO_POWER_OFF_DURATIONS,
            &A3116_AUTO_POWER_OFF_LABELS,
            false,
        )),
        ModelDriver::A3931 | ModelDriver::A3935 => {
            Some((&FIVE_TO_SIXTY_MINUTES, &FIVE_TO_SIXTY_MINUTES_LABELS, true))
        }
        ModelDriver::A3876
        | ModelDriver::A3947
        | ModelDriver::A3953
        | ModelDriver::A3954
        | ModelDriver::A3955
        | ModelDriver::A3957
        | ModelDriver::A3959
        | ModelDriver::A3968
        | ModelDriver::D1202
        | ModelDriver::D1202C => Some((&TEN_TO_SIXTY_MINUTES, &TEN_TO_SIXTY_MINUTES_LABELS, true)),
        ModelDriver::A3005
        | ModelDriver::A3028
        | ModelDriver::A3029
        | ModelDriver::A3031
        | ModelDriver::A3035
        | ModelDriver::A3040
        | ModelDriver::A3062
        | ModelDriver::A3936
        | ModelDriver::A3952
        | ModelDriver::D1101 => Some((&HALF_HOUR_INCREMENTS, &HALF_HOUR_INCREMENTS_LABELS, true)),
        _ => None,
    }
}

pub(super) fn auto_power_off_setting(state: &DeviceState) -> Option<Setting> {
    let current = state.auto_power_off?;
    let (durations, labels, has_disabled) = auto_power_off_table(state.model)?;
    let mut options = Vec::with_capacity(durations.len() + 1);
    let mut localized = Vec::with_capacity(durations.len() + 1);
    if has_disabled {
        options.push("disabled");
        localized.push("Disabled");
    }
    options.extend_from_slice(durations);
    localized.extend_from_slice(labels);
    let value = if !current.enabled && has_disabled {
        "disabled"
    } else {
        *durations.get(usize::from(current.duration))?
    };
    Some(Setting::Select {
        setting: Select {
            options: options.into_iter().map(Cow::Borrowed).collect(),
            localized_options: localized.into_iter().map(localized_option_label).collect(),
        },
        value: Cow::Borrowed(value),
    })
}

pub(super) fn auto_power_off_command(
    state: &DeviceState,
    code: &str,
) -> Result<SessionCommand, CommandTranslationError> {
    let (durations, _, has_disabled) =
        auto_power_off_table(state.model).ok_or(CommandTranslationError)?;
    if code.eq_ignore_ascii_case("disabled") {
        return if has_disabled {
            Ok(SessionCommand::SetAutoPowerOff(
                AutoPowerOffSetting::Disabled,
            ))
        } else {
            Err(CommandTranslationError)
        };
    }
    let duration = durations
        .iter()
        .position(|duration| duration.eq_ignore_ascii_case(code))
        .and_then(|index| u8::try_from(index).ok())
        .ok_or(CommandTranslationError)?;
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

pub(super) fn parse_ambient_noise_canceling_mode(
    code: &str,
) -> Result<AmbientNoiseCancelingMode, CommandTranslationError> {
    [
        AmbientNoiseCancelingMode::Transport,
        AmbientNoiseCancelingMode::Outdoor,
        AmbientNoiseCancelingMode::Indoor,
        AmbientNoiseCancelingMode::Custom,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

pub(super) fn parse_a3959_noise_canceling_mode(
    code: &str,
) -> Result<A3959NoiseCancelingMode, CommandTranslationError> {
    [
        A3959NoiseCancelingMode::Manual,
        A3959NoiseCancelingMode::Adaptive,
        A3959NoiseCancelingMode::MultiScene,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

pub(super) fn parse_a3959_multi_scene(
    code: &str,
) -> Result<A3959MultiScene, CommandTranslationError> {
    [
        (A3959MultiScene::Transportation, A3959_MULTI_SCENE_MODES[0]),
        (A3959MultiScene::Outdoor, A3959_MULTI_SCENE_MODES[1]),
        (A3959MultiScene::Indoor, A3959_MULTI_SCENE_MODES[2]),
    ]
    .into_iter()
    .find(|(_, option)| option.eq_ignore_ascii_case(code))
    .map(|(scene, _)| scene)
    .ok_or(CommandTranslationError)
}

pub(super) fn parse_transparency_mode(
    code: &str,
) -> Result<TransparencyMode, CommandTranslationError> {
    [
        TransparencyMode::FullyTransparent,
        TransparencyMode::VocalMode,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

/// Parses one legacy noise-canceling sub-mode of the extended block.
///
/// The Liberty 4 NC spells its transportation scenario and the P40i its
/// multi-scene selector; a value the connected model does not report is refused
/// by the session's typed validation.
pub(super) fn parse_extended_noise_canceling_mode(
    code: &str,
) -> Result<NoiseCancelingMode, CommandTranslationError> {
    [
        NoiseCancelingMode::Manual,
        NoiseCancelingMode::Adaptive,
        NoiseCancelingMode::Transportation,
        NoiseCancelingMode::MultiScene,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

/// Parses one legacy P40i multi-scene scenario.
pub(super) fn parse_extended_multi_scene(
    code: &str,
) -> Result<MultiSceneNoiseCanceling, CommandTranslationError> {
    [
        MultiSceneNoiseCanceling::Transport,
        MultiSceneNoiseCanceling::Outdoor,
        MultiSceneNoiseCanceling::Indoor,
    ]
    .into_iter()
    .find(|scene| scene.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

/// Parses one legacy Liberty 4 NC transportation scenario.
pub(super) fn parse_transportation_mode(
    code: &str,
) -> Result<TransportationMode, CommandTranslationError> {
    [
        TransportationMode::Plane,
        TransportationMode::Train,
        TransportationMode::Bus,
        TransportationMode::Car,
    ]
    .into_iter()
    .find(|mode| mode.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

pub(super) fn parse_listening_mode(code: &str) -> Result<ListeningMode, CommandTranslationError> {
    [ListeningMode::Bluetooth, ListeningMode::Local]
        .into_iter()
        .find(|mode| mode.code().eq_ignore_ascii_case(code))
        .ok_or(CommandTranslationError)
}

pub(super) fn parse_case_language(code: &str) -> Result<CaseLanguage, CommandTranslationError> {
    [
        CaseLanguage::Japanese,
        CaseLanguage::English,
        CaseLanguage::Chinese,
    ]
    .into_iter()
    .find(|language| language.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

pub(super) fn parse_spatial_audio_mode(
    code: &str,
) -> Result<SpatialAudioMode, CommandTranslationError> {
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

pub(super) fn parse_spatial_audio_music_mode(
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

pub(super) fn parse_refresh_rate(
    code: &str,
) -> Result<VolumeLimitRefreshRate, CommandTranslationError> {
    [
        VolumeLimitRefreshRate::RealTime,
        VolumeLimitRefreshRate::TenSeconds,
        VolumeLimitRefreshRate::OneMinute,
    ]
    .into_iter()
    .find(|rate| rate.code().eq_ignore_ascii_case(code))
    .ok_or(CommandTranslationError)
}

pub(super) fn parse_easy_chat_wait_time(
    code: &str,
) -> Result<EasyChatWaitTime, CommandTranslationError> {
    match code {
        code if code.eq_ignore_ascii_case("5s") => Ok(EasyChatWaitTime::FiveSeconds),
        code if code.eq_ignore_ascii_case("10s") => Ok(EasyChatWaitTime::TenSeconds),
        code if code.eq_ignore_ascii_case("15s") => Ok(EasyChatWaitTime::FifteenSeconds),
        _ => Err(CommandTranslationError),
    }
}
