//! The user-facing setting catalog backed by the modular device state.
//!
//! Every entry maps a stable [`SettingId`] to a value read from the confirmed
//! [`DeviceState`] (or from a targeted report cached in [`Readout`]) and to the
//! typed [`SessionCommand`] or local profile operation that writes it. The
//! catalog replaces the former driver-based settings registration: a setting is
//! listed only while the confirmed state reports it and the model exposes the
//! matching session command, so availability follows the measured device report
//! rather than a cached client copy.
//!
//! The module lives in `lib/src/client` because the mapping is shared behavior:
//! the command line's `device` command, the closed desktop pilot
//! (`openscl4 --desktop-pilot`) and the Android standard modular screen
//! (`android/src/modular/catalog.rs`) all read and write settings through this
//! one table, so they cannot disagree about a setting id, an option code, a
//! range or the command a choice sends.
//!
//! The JSON envelope and value types are the ones the CLI contract has always
//! used ([`Setting`], [`Value`], [`CategoryId`]); what changed is the source of
//! truth. Identifiers the privacy decision reserves — serial numbers and
//! Bluetooth addresses — have no entry and are refused as unsupported.
//!
//! The parity matrix's exceptions stay explicit here, not only in a pull
//! request. The A3955 `immersiveExperience` is written with an acknowledgement
//! and has no readable state field. The shared [`action_rows`] contract offers
//! it only as a write-only [`Setting::ActionSelect`] choice row for the Android
//! closed-mode catalog; [`categories`] and [`setting`] keep it out of CLI and
//! Desktop, which do not expose the action without a separate decision. The A3031/A3951 side tone is parsed
//! and published read-only by the model drivers, but the legacy registration
//! has no setting id or write body, so neither client exposes it. Both are
//! deliberate refusals, not gaps: a caller sees the typed unsupported result
//! instead of a row that cannot be confirmed.
//!
//! The D1301 alarm repeat days are the one setting the catalog writes as a
//! [`Setting::MultiSelect`] but the closed desktop pilot shows as information:
//! its row model has no multi-select control, so the page shows the confirmed
//! days read-only. That is a declared pilot limitation, not a hidden one; the
//! command line still writes the days through the same `SetAlarm` command, and
//! `docs/development.md` states the boundary.

use std::borrow::Cow;

use crate::settings::{CategoryId, Equalizer, Select, Setting, SettingId, Value};
use openscl4_models::{
    Alarm, AutoStopTimer, DeviceState, EasyChatSetting, ExtendedSoundModeSetting,
    ImmersiveExperience, LEGACY_CUSTOM_PRESET_ID, ManagedSoundModeField, ManagedSoundModeWrite,
    ModelDriver, NoiseCancelingMode, PostSleepAudio, SoundMode, SoundModeSetting,
    SpatialAudioWrite, TransparencyMode, TransportationMode,
};
use openscl4_session::{QuickPresetValues, SessionCommand};

use crate::i18n::fl;

mod alarms;
mod buttons;
mod equalizer;
mod helpers;
mod labels;
mod sleep_audio;

use alarms::{targeted_command, targeted_setting};
use buttons::{button_command, button_setting, call_button_command, call_button_setting};
use equalizer::{
    custom_curve, custom_curve_writable, custom_equalizer_profile_setting, equalizer_scale,
    export_profiles_json, normalized_profile_curve, preset_equalizer_profile,
    preset_equalizer_profile_setting, user_curve,
};
pub use equalizer::{
    equalizer_bands, local_profiles_available, profile_constraints, visible_curve,
};
use helpers::{
    D1202_ADAPTIVE_LEVELS, NAMED_MANUAL_LEVELS, a3959_multi_scene_code, action_select,
    adaptive_noise_canceling_code, ambient_cycle, ambient_sound_mode_command,
    auto_power_off_command, auto_power_off_setting, buttons_enabled, case_feature_command,
    case_features, charging_text, double_press_command, double_press_setting,
    easy_chat_wait_time_code, extended_noise_canceling_modes, i32_range, information,
    information_with_translation, is_dual_battery, lights_command, lights_setting,
    limit_high_volume, local_command, low_battery_prompt, managed_noise_canceling_modes,
    managed_option_value, managed_transparency_modes, manual_noise_canceling_setting,
    manual_transparency_setting, optional_select, parse_a3959_multi_scene,
    parse_a3959_noise_canceling_mode, parse_ambient_noise_canceling_mode, parse_case_language,
    parse_easy_chat_wait_time, parse_extended_multi_scene, parse_extended_noise_canceling_mode,
    parse_listening_mode, parse_refresh_rate, parse_spatial_audio_mode,
    parse_spatial_audio_music_mode, parse_transparency_mode, parse_transportation_mode, select,
    select_with_labels, sound_mode_options, spatial_audio, toggle, voice_prompt, volume_balance,
    wind_noise_detected, wind_noise_suppression,
};
pub use helpers::{displayed_option, sleep_audio_code};
pub use labels::localize_catalog_value;
pub use sleep_audio::{CatalogWriteFailure, SleepAudioWriteError, write_sleep_audio};

/// The measured band frequencies of the common eight-band curve and the legacy ten-band family are the shared table
/// in `crate::client::equalizer`; this module adds only the Motion+ nine-band layout it supports.
const NINE_BAND_HZ: [u16; 9] = [80, 150, 300, 500, 700, 1000, 5000, 8000, 12000];

/// The custom-profile marker the common equalizer registration writes.
///
/// The value lives once in the modular core ([`LEGACY_CUSTOM_PRESET_ID`]); the A3116 keeps its own marker above.
const CUSTOM_PRESET_ID: u16 = LEGACY_CUSTOM_PRESET_ID;

/// The legacy button-action identifiers, by wire id.
///
/// The names are the stable CLI identifiers of the legacy `ButtonAction`
/// tables; the ids stay the same across the models that offer the action.
const ACTION_NAMES: &[(u8, &str)] = &[
    (0, "VolumeUp"),
    (1, "VolumeDown"),
    (2, "PreviousSong"),
    (3, "NextSong"),
    (4, "AmbientSoundMode"),
    (5, "VoiceAssistant"),
    (6, "PlayPause"),
    (8, "NoiseCanceling"),
    (9, "GamingMode"),
    (13, "ChangeMode"),
    // The A3876 legacy button table offers its own Lights action (wire id 14).
    (14, "Lights"),
];

/// The A3959 noise-canceling modes in the legacy enum order.
const A3959_NOISE_CANCELING_MODES: [&str; 3] = ["Manual", "Adaptive", "MultiScene"];

/// The Liberty 4 NC noise-canceling modes in the legacy enum order.
const A3947_NOISE_CANCELING_MODES: [&str; 3] = ["Manual", "Adaptive", "Transportation"];

/// The P40i noise-canceling modes in the legacy enum order.
const A3955_NOISE_CANCELING_MODES: [&str; 3] = ["Manual", "Adaptive", "MultiScene"];

/// The shared transparency sub-modes of the measured extended block.
const TRANSPARENCY_MODES: [&str; 2] = ["FullyTransparent", "VocalMode"];

/// The Liberty 4 NC transportation scenarios in the legacy enum order.
const TRANSPORTATION_MODES: [&str; 4] = ["Plane", "Train", "Bus", "Car"];

/// The A3959 multi-scene scenarios in the legacy option order.
///
/// The legacy setting reuses the shared noise-canceling enum, whose identifiers
/// are `Transport`, `Outdoor` and `Indoor`; the core spelling of the first
/// scenario is `Transportation`, so the catalog carries the legacy spellings.
const A3959_MULTI_SCENE_MODES: [&str; 3] = ["Transport", "Outdoor", "Indoor"];

/// The unoffered multi-scene value the legacy state parser still reports.
const A3959_MULTI_SCENE_CUSTOM: &str = "Custom";

/// The legacy call-button action identifiers of the A3330, by wire id.
const CALL_ACTION_NAMES: &[(u8, &str)] = &[(0, "DeclineCall"), (1, "AnswerCall")];

/// The double-press actions the A3035/A3040/A3062 state parser recognizes.
const DOUBLE_PRESS_ACTIONS: &[&str] = &["BassUp"];

/// The colorful-light modes in the legacy identifier order.
const LIGHTS_MODES: &[&str] = &["LightOn", "Breathing", "Flash", "MusicFollows"];

/// The high-volume limiter's refresh-rate options, with the displayed value of each.
///
/// The displayed values are not the codes: the Easy Chat wait time uses the same `10s` code with its own displayed
/// value, so the two settings can only stay apart when each published a value of its own.
const LIMIT_HIGH_VOLUME_REFRESH_OPTIONS: [&str; 3] = ["RealTime", "10s", "1m"];
const LIMIT_HIGH_VOLUME_REFRESH_LABELS: [&str; 3] =
    ["Every reading", "Every 10 seconds", "Every minute"];

/// The Easy Chat wait-time options, with the displayed value of each. The `10s` code is shared with the limiter's
/// refresh rate, whose displayed value is different.
const EASY_CHAT_WAIT_OPTIONS: [&str; 3] = ["5s", "10s", "15s"];
const EASY_CHAT_WAIT_LABELS: [&str; 3] = ["5 seconds", "10 seconds", "15 seconds"];

/// Maximum reported volume; volume is carried in the state by the Motion+ only.
const VOLUME_MAX: u8 = 16;

/// Number of alarm records the legacy D1301 registration creates.
const MAX_ALARMS: usize = 5;

/// The auto power off tables the legacy registrations offer.
///
/// The A3116 has its own five/ten/thirty/sixty-minute table and no `disabled`
/// value; the other registrations share a four-entry table with a separate
/// enabled flag.
const A3116_AUTO_POWER_OFF_DURATIONS: [&str; 4] =
    ["FiveMinutes", "TenMinutes", "ThirtyMintes", "SixtyMinutes"];
const A3116_AUTO_POWER_OFF_LABELS: [&str; 4] =
    ["5 minutes", "10 minutes", "30 minutes", "60 minutes"];
const FIVE_TO_SIXTY_MINUTES: [&str; 4] = ["5m", "10m", "30m", "60m"];
const FIVE_TO_SIXTY_MINUTES_LABELS: [&str; 4] =
    ["5 minutes", "10 minutes", "30 minutes", "60 minutes"];
const TEN_TO_SIXTY_MINUTES: [&str; 4] = ["10m", "20m", "30m", "60m"];
const TEN_TO_SIXTY_MINUTES_LABELS: [&str; 4] =
    ["10 minutes", "20 minutes", "30 minutes", "60 minutes"];
const HALF_HOUR_INCREMENTS: [&str; 4] = ["30m", "60m", "90m", "120m"];
const HALF_HOUR_INCREMENTS_LABELS: [&str; 4] =
    ["30 minutes", "60 minutes", "90 minutes", "120 minutes"];

/// The targeted reports and local profile storage the catalog needs.
///
/// The confirmed state carries most settings. The D1301 auto-stop timer, the
/// alarm list and the saved equalizer profiles are separate reads: their values
/// travel next to the state snapshot instead of widening it.
#[derive(Clone, Debug, Default)]
pub struct Readout {
    /// The `15 03` auto-stop timer report, when the read succeeded.
    pub auto_stop_timer: Option<AutoStopTimer>,
    /// Why the auto-stop timer report is unavailable.
    pub auto_stop_timer_error: Option<String>,
    /// The `14 01` alarm list, when the read succeeded.
    pub alarms: Option<Vec<Alarm>>,
    /// Why the alarm list is unavailable.
    pub alarms_error: Option<String>,
    /// The saved equalizer profiles of the connected model, when available.
    pub profiles: Option<Vec<(String, Vec<i16>)>>,
    /// The profiles selected by `exportCustomEqualizerProfiles` in this run.
    pub export_selection: Vec<String>,
}

impl Readout {
    fn targeted_error(&self, setting_id: SettingId) -> Option<&str> {
        match setting_id {
            SettingId::AutoStopTimer | SettingId::AutoStopTimerDuration => {
                self.auto_stop_timer_error.as_deref()
            }
            SettingId::CreateAlarm
            | SettingId::DeleteAlarm1
            | SettingId::DeleteAlarm2
            | SettingId::DeleteAlarm3
            | SettingId::DeleteAlarm4
            | SettingId::DeleteAlarm5
            | SettingId::Alarm1Enabled
            | SettingId::Alarm1Time
            | SettingId::Alarm1Repeat
            | SettingId::Alarm1WakeUpTune
            | SettingId::Alarm1Volume
            | SettingId::Alarm1SnoozeDuration
            | SettingId::Alarm2Enabled
            | SettingId::Alarm2Time
            | SettingId::Alarm2Repeat
            | SettingId::Alarm2WakeUpTune
            | SettingId::Alarm2Volume
            | SettingId::Alarm2SnoozeDuration
            | SettingId::Alarm3Enabled
            | SettingId::Alarm3Time
            | SettingId::Alarm3Repeat
            | SettingId::Alarm3WakeUpTune
            | SettingId::Alarm3Volume
            | SettingId::Alarm3SnoozeDuration
            | SettingId::Alarm4Enabled
            | SettingId::Alarm4Time
            | SettingId::Alarm4Repeat
            | SettingId::Alarm4WakeUpTune
            | SettingId::Alarm4Volume
            | SettingId::Alarm4SnoozeDuration
            | SettingId::Alarm5Enabled
            | SettingId::Alarm5Time
            | SettingId::Alarm5Repeat
            | SettingId::Alarm5WakeUpTune
            | SettingId::Alarm5Volume
            | SettingId::Alarm5SnoozeDuration => self.alarms_error.as_deref(),
            _ => None,
        }
    }

    pub fn error_for(&self, setting_id: SettingId) -> Option<&str> {
        self.targeted_error(setting_id)
    }
}

/// The positions the legacy A3954 handler remembers across a run.
///
/// The device stores only the slider position of the active mode, so switching
/// modes would otherwise lose the other modes' strengths. The legacy handler
/// remembered the strength of every confirmed state it read and restored it when
/// that mode was selected again, while a strength never reported started at the
/// legacy minimum. The CLI run context keeps the same memory for the operations
/// of one invocation, updated only from confirmed snapshots: a write the device
/// did not confirm must not move a remembered strength.
#[derive(Clone, Copy, Debug, Default)]
pub struct RememberedStrengths {
    /// The noise-canceling strength, 1..=5, from the confirmed state.
    noise_canceling: Option<u8>,
    /// The transparency strength, 1..=5, from the confirmed state.
    transparency: Option<u8>,
}

impl RememberedStrengths {
    /// Starts the memory from the first confirmed state of the run.
    pub fn from_state(state: &DeviceState) -> Self {
        let mut strengths = Self::default();
        strengths.remember_state(state);
        strengths
    }

    /// Remembers the mode strength the confirmed state reports.
    ///
    /// The state reports only the active mode's position, so a mode that was not
    /// active keeps the value remembered from when it last was.
    pub fn remember_state(&mut self, state: &DeviceState) {
        if let Some(current) = state.sound_mode_setting() {
            self.remember(current.position);
        }
    }

    /// Remembers the strength represented by the slider's position, if it is
    /// the strength of a mode (`6` is normal and is not remembered).
    fn remember(&mut self, sound_mode_slider: u8) {
        match sound_mode_slider {
            // Strength is the slider's distance from the centre, so flip it
            // around for transparency.
            1..=5 => self.transparency = Some(6 - sound_mode_slider),
            7..=11 => self.noise_canceling = Some(sound_mode_slider - 6),
            _ => (),
        }
    }

    /// The slider position the legacy handler selects for noise canceling.
    fn noise_canceling_slider(self) -> u8 {
        6 + self.noise_canceling.unwrap_or(1)
    }

    /// The slider position the legacy handler selects for transparency.
    fn transparency_slider(self) -> u8 {
        6 - self.transparency.unwrap_or(1)
    }
}

/// The ordered categories and the settings they expose for one confirmed state.
pub fn categories(state: &DeviceState, readout: &Readout) -> Vec<(CategoryId, Vec<SettingId>)> {
    let mut categories = Vec::new();
    for (category, candidates) in [
        (CategoryId::General, GENERAL_SETTINGS),
        (CategoryId::SoundModes, SOUND_MODE_SETTINGS),
        (CategoryId::Equalizer, EQUALIZER_SETTINGS),
        (
            CategoryId::EqualizerImportExport,
            EQUALIZER_IMPORT_EXPORT_SETTINGS,
        ),
        (CategoryId::ButtonConfiguration, BUTTON_SETTINGS),
        (CategoryId::Case, CASE_SETTINGS),
        (CategoryId::Lights, LIGHTS_SETTINGS),
        (CategoryId::LimitHighVolume, LIMIT_HIGH_VOLUME_SETTINGS),
        (CategoryId::DualConnections, DUAL_CONNECTIONS_SETTINGS),
        (CategoryId::Miscellaneous, MISC_SETTINGS),
        (CategoryId::Alarms, ALARM_SETTINGS),
        (CategoryId::DeviceInformation, INFORMATION_SETTINGS),
    ] {
        let settings = candidates
            .iter()
            .copied()
            .filter(|setting_id| setting(state, readout, *setting_id).is_some())
            .collect::<Vec<_>>();
        if !settings.is_empty() {
            categories.push((category, settings));
        }
    }
    categories
}

/// The ACK-only action rows offered by the Android closed-mode catalog.
///
/// These rows are deliberately outside [`categories`] and [`setting`]: CLI and
/// Desktop do not offer an action whose current value is not readable without a
/// separate decision. The owner decision of 17 December 2026 admits the P40i
/// immersive experience as an acknowledgement-only write on Android, with the
/// current mode unknown. The row carries only the closed set of choices and no
/// selected value, so no surface can present a choice as the device's state.
pub fn action_rows(state: &DeviceState) -> Vec<(CategoryId, SettingId, Setting)> {
    let mut rows = Vec::new();
    if state.model.capabilities().immersive_experience_write {
        rows.push((
            CategoryId::Miscellaneous,
            SettingId::ImmersiveExperience,
            action_select(
                &["Disabled", "GamingMode", "MovieMode"],
                &["Disabled", "Gaming mode", "Movie mode"],
            ),
        ));
    }
    rows
}

const GENERAL_SETTINGS: &[SettingId] = &[SettingId::ResetButtonsToDefault, SettingId::PowerOff];
const SOUND_MODE_SETTINGS: &[SettingId] = &[
    SettingId::AmbientSoundMode,
    SettingId::AirplaneMode,
    SettingId::NoiseCancelingMode,
    SettingId::CustomNoiseCanceling,
    SettingId::AdaptiveNoiseCanceling,
    SettingId::TransparencyMode,
    SettingId::ManualNoiseCanceling,
    SettingId::ManualTransparency,
    SettingId::WindNoiseSuppression,
    SettingId::WindNoiseDetected,
    SettingId::AdaptiveNoiseCancelingSensitivityLevel,
    SettingId::MultiSceneNoiseCanceling,
    SettingId::TransportationMode,
    SettingId::EnvironmentDetection,
    SettingId::GamingMode,
    SettingId::ListeningMode,
    SettingId::DefaultListeningMode,
    SettingId::NoiseCanceling,
    SettingId::NormalModeInCycle,
    SettingId::TransparencyModeInCycle,
    SettingId::NoiseCancelingModeInCycle,
    SettingId::RealTimeAdaptiveNoiseCanceling,
    SettingId::SpatialAudio,
    SettingId::SpatialAudioMode,
    SettingId::SpatialAudioMusicMode,
];
const EQUALIZER_SETTINGS: &[SettingId] = &[
    SettingId::PresetEqualizerProfile,
    SettingId::CustomEqualizerProfile,
    SettingId::VolumeAdjustments,
];
const EQUALIZER_IMPORT_EXPORT_SETTINGS: &[SettingId] = &[
    SettingId::ImportCustomEqualizerProfiles,
    SettingId::ExportCustomEqualizerProfiles,
    SettingId::ExportCustomEqualizerProfilesOutput,
];
const BUTTON_SETTINGS: &[SettingId] = &[
    // The D1301/A3876 `disable all buttons` operation: the legacy registration exposes it as the inverted
    // `buttonsEnabled` flag of the button category, and the matrix lists it as a confirmed read-back.
    SettingId::ButtonsEnabled,
    // The fixed single-press action of the packed A3035/A3040/A3062
    // registrations: a read-only information entry of the button page.
    SettingId::SinglePress,
    SettingId::LeftSinglePress,
    SettingId::RightSinglePress,
    SettingId::LeftDoublePress,
    SettingId::RightDoublePress,
    SettingId::LeftTriplePress,
    SettingId::RightTriplePress,
    SettingId::LeftLongPress,
    SettingId::RightLongPress,
    SettingId::LeftSlideUp,
    SettingId::RightSlideUp,
    SettingId::LeftSlideDown,
    SettingId::RightSlideDown,
    SettingId::DoublePress,
    SettingId::LeftDoublePressDuringCall,
    SettingId::RightDoublePressDuringCall,
    SettingId::LeftLongPressDuringCall,
    SettingId::RightLongPressDuringCall,
];
const LIGHTS_SETTINGS: &[SettingId] = &[
    SettingId::LightsEnabled,
    SettingId::LightsBrightness,
    SettingId::AutoLightsOffMinutes,
    SettingId::LightsColor,
    SettingId::LightsMode,
];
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
    SettingId::AutoPlayPause,
    SettingId::DolbyAudio,
    SettingId::SideTone,
    SettingId::AutoPowerOffPrompt,
    SettingId::ListeningModePrompt,
    SettingId::NoiseCancelingPrompt,
    SettingId::IncomingCallsDuringBluetoothMode,
    SettingId::AutoSwitchOnceAsleep,
    SettingId::AutoStopTimer,
    SettingId::AutoStopTimerDuration,
];
const ALARM_SETTINGS: &[SettingId] = &[
    SettingId::CreateAlarm,
    SettingId::DeleteAlarm1,
    SettingId::DeleteAlarm2,
    SettingId::DeleteAlarm3,
    SettingId::DeleteAlarm4,
    SettingId::DeleteAlarm5,
    SettingId::Alarm1Enabled,
    SettingId::Alarm1Time,
    SettingId::Alarm1Repeat,
    SettingId::Alarm1WakeUpTune,
    SettingId::Alarm1Volume,
    SettingId::Alarm1SnoozeDuration,
    SettingId::Alarm2Enabled,
    SettingId::Alarm2Time,
    SettingId::Alarm2Repeat,
    SettingId::Alarm2WakeUpTune,
    SettingId::Alarm2Volume,
    SettingId::Alarm2SnoozeDuration,
    SettingId::Alarm3Enabled,
    SettingId::Alarm3Time,
    SettingId::Alarm3Repeat,
    SettingId::Alarm3WakeUpTune,
    SettingId::Alarm3Volume,
    SettingId::Alarm3SnoozeDuration,
    SettingId::Alarm4Enabled,
    SettingId::Alarm4Time,
    SettingId::Alarm4Repeat,
    SettingId::Alarm4WakeUpTune,
    SettingId::Alarm4Volume,
    SettingId::Alarm4SnoozeDuration,
    SettingId::Alarm5Enabled,
    SettingId::Alarm5Time,
    SettingId::Alarm5Repeat,
    SettingId::Alarm5WakeUpTune,
    SettingId::Alarm5Volume,
    SettingId::Alarm5SnoozeDuration,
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
    SettingId::IsChargingLeft,
    SettingId::IsChargingRight,
    SettingId::TwsStatus,
    SettingId::HostDevice,
    SettingId::AirPressure,
];

/// Reads the confirmed value of one setting.
///
/// `None` means the connected model does not report the setting in its current
/// state, so it is neither listed nor writable. This is the availability rule
/// the former settings layer implemented per module.
pub fn setting(state: &DeviceState, readout: &Readout, setting_id: SettingId) -> Option<Setting> {
    if let Some(setting) = button_setting(state, setting_id) {
        return Some(setting);
    }
    if let Some(setting) = targeted_setting(readout, setting_id) {
        return Some(setting);
    }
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
        Id::AirplaneMode => {
            let options = ["ManualUpdate", "AutomaticUpdate"];
            select(
                &options,
                options.get(usize::from(state.a3954_airplane_mode()?))?,
            )
        }
        Id::NoiseCancelingMode if state.a3959_sound_modes().is_some() => select(
            &A3959_NOISE_CANCELING_MODES,
            state.a3959_sound_modes()?.noise_canceling_mode.code(),
        ),
        Id::NoiseCancelingMode
            if let Some(options) = managed_noise_canceling_modes(state.model) =>
        {
            let value =
                state.managed_sound_mode_value(ManagedSoundModeField::NoiseCancelingMode)?;
            select(options, options.get(usize::from(value))?)
        }
        Id::NoiseCancelingMode
            if let Some(options) = extended_noise_canceling_modes(state.model) =>
        {
            let ExtendedSoundModeSetting::NoiseCanceling(mode) = state.extended_submode_observed(
                ExtendedSoundModeSetting::NoiseCanceling(NoiseCancelingMode::Manual),
            )?
            else {
                return None;
            };
            select(options, mode.code())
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
        Id::CustomNoiseCanceling => {
            let level = state.ambient_custom_noise_canceling()?;
            i32_range(0, 10, 1, i32::from(level))
        }
        Id::AdaptiveNoiseCanceling => {
            if let Some(level) = state.managed_adaptive_noise_canceling_level() {
                // The D1202 family names its three adaptive levels the way its
                // legacy registration does; the packed families report the
                // numeric `{n}/5` form.
                return Some(match state.model {
                    ModelDriver::D1202 | ModelDriver::D1202C => {
                        information((*D1202_ADAPTIVE_LEVELS.get(usize::from(level))?).to_owned())
                    }
                    _ => information(format!("{level}/5")),
                });
            }
            if let Some(modes) = state.a3959_sound_modes() {
                // The legacy A3959 registration reports the adaptive strength as
                // the read-only information `"{strength}/5"`, in both value forms.
                return Some(information(format!("{}/5", modes.adaptive_noise_canceling)));
            }
            let level = state.extended_adaptive_noise_canceling()?;
            // The Liberty 4 NC reports the same numeric read-only form; the P40i
            // registration names the three adaptive levels instead.
            match state.model {
                ModelDriver::A3947 => information(format!("{level}/5")),
                ModelDriver::A3955 => information(adaptive_noise_canceling_code(level)?),
                ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968 => information(
                    ["LowNoise", "MediumNoise", "HighNoise"]
                        .get(usize::from(level))?
                        .to_string(),
                ),
                _ => return None,
            }
        }
        Id::MultiSceneNoiseCanceling
            if state
                .managed_sound_mode_value(ManagedSoundModeField::MultiSceneNoiseCanceling)
                .is_some() =>
        {
            let value =
                state.managed_sound_mode_value(ManagedSoundModeField::MultiSceneNoiseCanceling)?;
            select(
                &A3959_MULTI_SCENE_MODES,
                A3959_MULTI_SCENE_MODES.get(usize::from(value))?,
            )
        }
        Id::MultiSceneNoiseCanceling if state.extended_sound_modes.is_some() => {
            let scene = state.extended_sound_modes?.multi_scene_noise_canceling?;
            select(&A3959_MULTI_SCENE_MODES, scene.code())
        }
        Id::MultiSceneNoiseCanceling => {
            select(&A3959_MULTI_SCENE_MODES, a3959_multi_scene_code(state)?)
        }
        Id::TransparencyMode if let Some(options) = managed_transparency_modes(state.model) => {
            let value = state.managed_sound_mode_value(ManagedSoundModeField::TransparencyMode)?;
            select(options, options.get(usize::from(value))?)
        }
        Id::TransparencyMode
            if let Some(ExtendedSoundModeSetting::Transparency(mode)) = state
                .extended_submode_observed(ExtendedSoundModeSetting::Transparency(
                    TransparencyMode::FullyTransparent,
                )) =>
        {
            select(&TRANSPARENCY_MODES, mode.code())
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
        Id::TransportationMode => {
            let ExtendedSoundModeSetting::Transportation(mode) = state.extended_submode_observed(
                ExtendedSoundModeSetting::Transportation(TransportationMode::Plane),
            )?
            else {
                return None;
            };
            let options: &[&str] = if state.model == ModelDriver::A3957 {
                &["Plane", "Car"]
            } else {
                &TRANSPORTATION_MODES
            };
            select(options, mode.code())
        }
        Id::EnvironmentDetection if state.extended_sound_modes.is_some() => {
            toggle(state.extended_sound_modes?.environment_detection?)
        }
        Id::ManualNoiseCanceling => manual_noise_canceling_setting(state)?,
        Id::ManualTransparency => manual_transparency_setting(state)?,
        Id::WindNoiseSuppression => toggle(wind_noise_suppression(state)?),
        Id::WindNoiseDetected => {
            let detected = wind_noise_detected(state)?;
            Setting::Information {
                value: detected.to_string(),
                translated_value: labels::wind_detection_label(detected),
            }
        }
        Id::RealTimeAdaptiveNoiseCanceling => toggle(
            state
                .managed_sound_mode_value(ManagedSoundModeField::RealTimeAdaptiveNoiseCanceling)?
                == 1,
        ),
        Id::SinglePress => information_with_translation(
            state.single_press_action()?.to_owned(),
            &fl!("ambient-sound-mode"),
        ),
        Id::AdaptiveNoiseCancelingSensitivityLevel => {
            let sensitivity = state.a3959_sound_modes()?.adaptive_sensitivity;
            i32_range(0, 10, 1, i32::from(sensitivity))
        }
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
        Id::PresetEqualizerProfile => preset_equalizer_profile_setting(state)?,
        Id::CustomEqualizerProfile => custom_equalizer_profile_setting(state, readout)?,
        Id::VolumeAdjustments => {
            if !state.model.capabilities().equalizer_write || !state.equalizer_write_available() {
                // A driver that cannot confirm the write, or a TWS state that
                // does not permit it, leaves the equalizer unavailable rather
                // than exposing a setting that could not be confirmed.
                return None;
            }
            let equalizer = state.equalizer?;
            let bands = equalizer_bands(state.model)?;
            let (fraction_digits, min, max) = equalizer_scale(state.model);
            let value = user_curve(state.model, &equalizer.volume_adjustments[..bands.len()]);
            Setting::Equalizer {
                setting: Equalizer {
                    band_hz: Cow::Borrowed(bands),
                    fraction_digits,
                    min,
                    max,
                },
                // A model without a writable custom marker has no curve write:
                // the A3949 keeps its preset table, so the visible curve stays
                // readable but read-only.
                read_only: !custom_curve_writable(state, &value),
                value,
            }
        }
        Id::ImportCustomEqualizerProfiles if local_profiles_available(state) => {
            Setting::ImportString {
                confirmation_message: Some("import custom equalizer profiles".to_owned()),
            }
        }
        Id::ExportCustomEqualizerProfiles if local_profiles_available(state) => {
            let profiles = readout.profiles.as_ref()?;
            let names = profiles
                .iter()
                .map(|(name, _)| name.as_str())
                .collect::<Vec<_>>();
            Setting::MultiSelect {
                setting: Select {
                    options: names
                        .iter()
                        .map(|name| Cow::Owned((*name).to_owned()))
                        .collect(),
                    localized_options: names.iter().map(|name| (*name).to_owned()).collect(),
                },
                values: readout
                    .export_selection
                    .iter()
                    .filter(|selected| names.contains(&selected.as_str()))
                    .map(|selected| Cow::Owned(selected.clone()))
                    .collect(),
            }
        }
        Id::ExportCustomEqualizerProfilesOutput if local_profiles_available(state) => {
            let profiles = readout.profiles.as_ref()?;
            information(export_profiles_json(
                state,
                profiles,
                &readout.export_selection,
            ))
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
        Id::SpatialAudioMode if state.model.capabilities().spatial_audio_mode_write => {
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
            select_with_labels(
                &LIMIT_HIGH_VOLUME_REFRESH_OPTIONS,
                &LIMIT_HIGH_VOLUME_REFRESH_LABELS,
                limit.refresh_rate.code(),
            )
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
        Id::TouchTone if state.model.capabilities().touch_tone_write => {
            // The paired layouts keep the flag in their paired state block.
            toggle(state.touch_tone_enabled()?)
        }
        Id::VoicePrompt => toggle(voice_prompt(state)?),
        Id::LowBatteryPrompt => toggle(low_battery_prompt(state)?),
        Id::WearingTone => toggle(state.settings.wearing_tone?),
        Id::PowerOnBatteryNotice => toggle(state.settings.battery_alert?),
        Id::AmbientSoundPrompt => toggle(state.settings.ambient_sound_prompt?),
        Id::AutoPlayPause => toggle(state.settings.auto_play_pause?),
        Id::DolbyAudio => toggle(state.settings.dolby_audio?),
        // The A3062 registration registers the side tone with its own write
        // command; the A3031/A3951 side tone stays a documented exception
        // because their registrations expose no setting or write body.
        Id::SideTone if state.model.capabilities().side_tone_write => toggle(state.side_tone?),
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
        Id::EasyChatWaitTime if state.model.capabilities().easy_chat_write => select_with_labels(
            &EASY_CHAT_WAIT_OPTIONS,
            &EASY_CHAT_WAIT_LABELS,
            easy_chat_wait_time_code(state.easy_chat?.wait_time),
        ),
        Id::AutoPowerOff if state.model.capabilities().auto_power_off_write => {
            auto_power_off_setting(state)?
        }
        Id::AutoSwitchOnceAsleep => select(
            &["KeepAudio", "PauseAudio", "PlayLocalAudio"],
            sleep_audio_code(state.sleep_audio?)?,
        ),
        Id::AutoPowerOffPrompt if state.model.capabilities().auto_power_off_prompt_write => {
            toggle(state.settings.auto_power_off_prompt?)
        }
        Id::ListeningModePrompt if state.model.capabilities().listening_mode_prompt_write => {
            toggle(state.settings.listening_mode_prompt?)
        }
        Id::NoiseCancelingPrompt if state.model.capabilities().noise_canceling_prompt_write => {
            toggle(state.settings.noise_canceling_prompt?)
        }
        Id::IncomingCallsDuringBluetoothMode
            if state
                .model
                .capabilities()
                .incoming_calls_during_bluetooth_mode_write =>
        {
            toggle(state.settings.incoming_calls_during_bluetooth_mode?)
        }
        Id::FirmwareVersion => information(state.firmware_device?.to_string()),
        Id::FirmwareVersionLeft => information(state.firmware_left?.to_string()),
        Id::FirmwareVersionRight => information(state.firmware_right?.to_string()),
        Id::CaseFirmwareVersion => information(state.firmware_case?.to_string()),
        Id::BatteryLevel => battery_information(state.battery.device?, state.model.battery_scale()),
        Id::BatteryLevelLeft => {
            battery_information(state.battery.left?, state.model.battery_scale())
        }
        Id::BatteryLevelRight => {
            battery_information(state.battery.right?, state.model.battery_scale())
        }
        Id::CaseBatteryLevel => {
            battery_information(state.battery.case?, state.model.case_battery_scale())
        }
        Id::IsCharging => charging_text(state.battery_charging?),
        Id::IsChargingLeft => charging_text(state.battery_charging_left?),
        Id::IsChargingRight => charging_text(state.battery_charging_right?),
        Id::TwsStatus => {
            if state.tws_connected? {
                information_with_translation("Connected".to_owned(), &fl!("connected"))
            } else {
                information_with_translation("Disconnected".to_owned(), &fl!("disconnected"))
            }
        }
        Id::HostDevice => {
            let host = state.host_device?;
            information_with_translation(
                host.code().to_owned(),
                &match host {
                    openscl4_models::HostDevice::Left => fl!("left"),
                    openscl4_models::HostDevice::Right => fl!("right"),
                },
            )
        }
        Id::AirPressure => information(state.air_pressure?.to_string()),
        Id::DoublePress => double_press_setting(state, setting_id)?,
        Id::LightsEnabled
        | Id::LightsBrightness
        | Id::AutoLightsOffMinutes
        | Id::LightsColor
        | Id::LightsMode => lights_setting(state, setting_id)?,
        Id::LeftDoublePressDuringCall
        | Id::RightDoublePressDuringCall
        | Id::LeftLongPressDuringCall
        | Id::RightLongPressDuringCall => call_button_setting(state, setting_id)?,
        _ => return None,
    })
}

/// Whether a typed value is valid for the setting the catalog reported.
///
/// The catalog entry publishes the setting's type, range, options and labels; a
/// client that submits the typed value directly checks it against that same
/// entry before [`command`] translates it. The rules mirror the CLI's textual
/// parser: the value must have the reported type, lie in the reported range
/// and step, be one of the reported options and carry the reported number of
/// equalizer bands inside the reported gain bounds. A read-only setting
/// ([`Setting::Information`], or an equalizer the catalog reports as
/// `read_only`) accepts no value. An [`Setting::Action`] carries no readable
/// value, so both of its legacy boolean spellings are accepted: the CLI's
/// trigger `true` and the read placeholder `false` returned by
/// `Setting::Action.toValue()` in the Kotlin wrapper.
pub fn value_is_valid(setting: &Setting, value: &Value) -> bool {
    fn optional_option(setting: &Select, value: &Value) -> bool {
        match value {
            Value::OptionalString(None) => true,
            Value::OptionalString(Some(selected)) | Value::String(selected) => {
                setting.options.iter().any(|option| option == selected)
            }
            _ => false,
        }
    }

    fn options_contain_all(setting: &Select, values: &[Cow<'static, str>]) -> bool {
        values
            .iter()
            .all(|selected| setting.options.iter().any(|option| option == selected))
    }

    match setting {
        Setting::Toggle { .. } => matches!(value, Value::Bool(_)),
        Setting::I32Range { setting, .. } => match value {
            Value::I32(number) => {
                setting.range.contains(number) && setting.step != 0 && number % setting.step == 0
            }
            _ => false,
        },
        Setting::Select { setting, .. } => match value {
            Value::String(selected) => setting.options.iter().any(|option| option == selected),
            _ => false,
        },
        Setting::OptionalSelect { setting, .. } => optional_option(setting, value),
        Setting::PresetEqualizerProfileSelect {
            select: setting, ..
        } => optional_option(setting, value),
        Setting::ModifiableSelect { setting, .. } => match value {
            Value::String(selected) => setting.options.iter().any(|option| option == selected),
            Value::ModifiableSelectCommand(_) => true,
            _ => false,
        },
        Setting::MultiSelect { setting, .. } => match value {
            Value::StringVec(values) => options_contain_all(setting, values),
            _ => false,
        },
        Setting::MultiSelectWithRemove { setting, .. } => match value {
            Value::String(selected) => setting.options.iter().any(|option| option == selected),
            Value::StringVec(values) => options_contain_all(setting, values),
            Value::MultiSelectWithRemoveCommand(_) => true,
            _ => false,
        },
        Setting::Equalizer {
            setting, read_only, ..
        } if !read_only => match value {
            Value::I16Vec(gains) => {
                gains.len() == setting.band_hz.len()
                    && gains
                        .iter()
                        .all(|gain| (setting.min..=setting.max).contains(gain))
            }
            _ => false,
        },
        Setting::Equalizer { .. } => false,
        Setting::HueColorPicker { .. } => matches!(value, Value::F32(_)),
        Setting::Information { .. } => false,
        Setting::ImportString { .. } => matches!(value, Value::String(_)),
        Setting::Action => matches!(value, Value::Bool(_)),
        Setting::ActionSelect { setting } => match value {
            Value::String(selected) => setting.options.iter().any(|option| option == selected),
            _ => false,
        },
        Setting::TimeOfDay { .. } => {
            matches!(value, Value::I32(minutes) if (0..24 * 60).contains(minutes))
        }
    }
}

/// The command that writes one setting.
///
/// The value has already been validated against the [`Setting`] the catalog
/// reported, so the conversions below only select the numeric or wire form the
/// command expects. A setting the catalog can read but not write is refused
/// here as a typed translation error.
pub fn command(
    state: &DeviceState,
    readout: &Readout,
    setting_id: SettingId,
    value: &Value,
    strengths: &RememberedStrengths,
) -> Result<Command, CommandTranslationError> {
    if let Some(command) = button_command(state, setting_id, value)? {
        return Ok(Command::Session(command));
    }
    if let Some(local) = local_command(setting_id, value)? {
        return Ok(Command::Local(local));
    }
    use SettingId as Id;
    let bool_value = || value.try_as_bool().map_err(|_| CommandTranslationError);
    let i32_value = || value.try_as_i32().map_err(|_| CommandTranslationError);
    let code_value = || {
        value
            .try_as_str()
            .map(str::to_owned)
            .map_err(|_| CommandTranslationError)
    };
    if setting_id == Id::AutoSwitchOnceAsleep {
        let action = match code_value()?.as_str() {
            "KeepAudio" => None,
            "PauseAudio" => Some(PostSleepAudio::Pause),
            "PlayLocalAudio" => Some(PostSleepAudio::PlayLocal),
            _ => return Err(CommandTranslationError),
        };
        return Ok(Command::SleepAudio(action));
    }
    Ok(Command::Session(match setting_id {
        Id::ResetButtonsToDefault => SessionCommand::ResetButtons,
        Id::PowerOff => SessionCommand::PowerOff,
        Id::ImmersiveExperience => {
            if !state.model.capabilities().immersive_experience_write {
                return Err(CommandTranslationError);
            }
            SessionCommand::SetImmersiveExperience(match code_value()?.as_str() {
                "Disabled" => ImmersiveExperience::Disabled,
                "GamingMode" => ImmersiveExperience::GamingMode,
                "MovieMode" => ImmersiveExperience::MovieMode,
                _ => return Err(CommandTranslationError),
            })
        }
        Id::AmbientSoundMode => ambient_sound_mode_command(state, &code_value()?, strengths)?,
        Id::AirplaneMode => {
            let automatic = match code_value()?.as_str() {
                "ManualUpdate" => false,
                "AutomaticUpdate" => true,
                _ => return Err(CommandTranslationError),
            };
            SessionCommand::SetAirplaneMode(automatic)
        }
        Id::NoiseCancelingMode => {
            if let Some(options) = managed_noise_canceling_modes(state.model) {
                SessionCommand::SetManagedSoundMode(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::NoiseCancelingMode,
                    value: managed_option_value(options, &code_value()?)?,
                })
            } else if state.a3959_sound_modes().is_some() {
                SessionCommand::SetNoiseCancelingMode(parse_a3959_noise_canceling_mode(
                    &code_value()?,
                )?)
            } else if extended_noise_canceling_modes(state.model).is_some() {
                SessionCommand::SetExtendedNoiseCancelingMode(parse_extended_noise_canceling_mode(
                    &code_value()?,
                )?)
            } else {
                SessionCommand::SetAmbientNoiseCancelingMode(parse_ambient_noise_canceling_mode(
                    &code_value()?,
                )?)
            }
        }
        Id::CustomNoiseCanceling => SessionCommand::SetAmbientCustomNoiseCanceling(
            u8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?,
        ),
        Id::MultiSceneNoiseCanceling => {
            if state
                .managed_sound_mode_value(ManagedSoundModeField::MultiSceneNoiseCanceling)
                .is_some()
            {
                SessionCommand::SetManagedSoundMode(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::MultiSceneNoiseCanceling,
                    value: managed_option_value(&A3959_MULTI_SCENE_MODES, &code_value()?)?,
                })
            } else if state.extended_sound_modes.is_some() {
                SessionCommand::SetExtendedMultiSceneNoiseCanceling(parse_extended_multi_scene(
                    &code_value()?,
                )?)
            } else {
                SessionCommand::SetMultiSceneNoiseCanceling(
                    parse_a3959_multi_scene(&code_value()?)?,
                )
            }
        }
        Id::TransparencyMode => {
            if let Some(options) = managed_transparency_modes(state.model) {
                SessionCommand::SetManagedSoundMode(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::TransparencyMode,
                    value: managed_option_value(options, &code_value()?)?,
                })
            } else {
                SessionCommand::SetTransparencyMode(parse_transparency_mode(&code_value()?)?)
            }
        }
        Id::TransportationMode => {
            SessionCommand::SetTransportationMode(parse_transportation_mode(&code_value()?)?)
        }
        Id::EnvironmentDetection => SessionCommand::SetEnvironmentDetection(bool_value()?),
        Id::ManualNoiseCanceling => {
            let level = if is_dual_battery(state.model) {
                let code = code_value()?;
                let index = NAMED_MANUAL_LEVELS
                    .iter()
                    .position(|name| *name == code)
                    .ok_or(CommandTranslationError)?;
                u8::try_from(index + 1).map_err(|_| CommandTranslationError)?
            } else {
                u8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?
            };
            if state
                .managed_sound_mode_value(ManagedSoundModeField::ManualNoiseCanceling)
                .is_some()
            {
                SessionCommand::SetManagedSoundMode(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::ManualNoiseCanceling,
                    value: level,
                })
            } else if let Some(current) = state.sound_mode_setting() {
                // The A3954 slider keeps the mode and moves to the strength the
                // legacy handler maps: noise canceling is 7..=11 for strengths
                // 1..=5, so the position is six above the level.
                if current.mode != SoundMode::NoiseCanceling {
                    return Err(CommandTranslationError);
                }
                let position = 6 + level;
                SessionCommand::SetSoundModeStrength(SoundModeSetting {
                    mode: SoundMode::NoiseCanceling,
                    position,
                })
            } else if state.a3959_sound_modes().is_some() {
                SessionCommand::SetManualNoiseCanceling(level)
            } else {
                SessionCommand::SetExtendedManualNoiseCanceling(level)
            }
        }
        Id::ManualTransparency => {
            let level = u8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?;
            if state
                .managed_sound_mode_value(ManagedSoundModeField::ManualTransparency)
                .is_some()
            {
                return Ok(Command::Session(SessionCommand::SetManagedSoundMode(
                    ManagedSoundModeWrite {
                        field: ManagedSoundModeField::ManualTransparency,
                        value: level,
                    },
                )));
            }
            let Some(current) = state.sound_mode_setting() else {
                return Err(CommandTranslationError);
            };
            // The transparency half mirrors the noise-canceling one: the slider
            // is six below the level, 1..=5 for strengths 5..=1.
            if current.mode != SoundMode::Transparency {
                return Err(CommandTranslationError);
            }
            let position = 6u8.checked_sub(level).ok_or(CommandTranslationError)?;
            SessionCommand::SetSoundModeStrength(SoundModeSetting {
                mode: SoundMode::Transparency,
                position,
            })
        }
        Id::WindNoiseSuppression => {
            let enabled = bool_value()?;
            if state
                .managed_sound_mode_value(ManagedSoundModeField::WindNoiseSuppression)
                .is_some()
            {
                SessionCommand::SetManagedSoundMode(ManagedSoundModeWrite {
                    field: ManagedSoundModeField::WindNoiseSuppression,
                    value: u8::from(enabled),
                })
            } else if state.model == ModelDriver::A3959 {
                SessionCommand::SetWindNoiseSuppression(enabled)
            } else {
                SessionCommand::SetExtendedWindNoiseSuppression(enabled)
            }
        }
        Id::RealTimeAdaptiveNoiseCanceling => {
            SessionCommand::SetManagedSoundMode(ManagedSoundModeWrite {
                field: ManagedSoundModeField::RealTimeAdaptiveNoiseCanceling,
                value: u8::from(bool_value()?),
            })
        }
        Id::AdaptiveNoiseCancelingSensitivityLevel => {
            SessionCommand::SetAdaptiveNoiseCancelingSensitivity(
                u8::try_from(i32_value()?).map_err(|_| CommandTranslationError)?,
            )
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
        Id::PresetEqualizerProfile => {
            let name = value
                .try_as_optional_str()
                .map_err(|_| CommandTranslationError)?;
            let Some(name) = name else {
                // The legacy handler treats an absent preset as the custom
                // preset: it keeps the device's current curve and only selects
                // its custom preset id. A fresh state then reports no factory
                // preset; this dedicated target confirms only that custom preset
                // id (custom gains themselves remain acknowledgement-only).
                if state.model != ModelDriver::A3909 {
                    return Err(CommandTranslationError);
                }
                let bands = equalizer_bands(state.model).ok_or(CommandTranslationError)?;
                let current = state.equalizer.ok_or(CommandTranslationError)?;
                let visible = user_curve(state.model, &current.volume_adjustments[..bands.len()]);
                let curve = custom_curve(state, &visible)?;
                return Ok(Command::Session(SessionCommand::SetA3909CustomPreset(
                    curve,
                )));
            };
            let profile = preset_equalizer_profile(state, name).ok_or(CommandTranslationError)?;
            SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(profile),
                ..Default::default()
            })
        }
        Id::CustomEqualizerProfile => {
            let name = value
                .try_as_optional_str()
                .map_err(|_| CommandTranslationError)?
                .ok_or(CommandTranslationError)?;
            let profiles = readout.profiles.as_ref().ok_or(CommandTranslationError)?;
            let stored = profiles
                .iter()
                .find(|(profile_name, _)| profile_name == name)
                .ok_or(CommandTranslationError)?;
            // Old installations stored a different band count than the model
            // exposes; the legacy handler normalized the curve before applying
            // it instead of refusing the profile.
            let bands = equalizer_bands(state.model).ok_or(CommandTranslationError)?;
            let curve = normalized_profile_curve(&stored.1, bands.len());
            SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(custom_curve(state, &curve)?),
                ..Default::default()
            })
        }
        Id::VolumeAdjustments => {
            let gains = value
                .try_as_i16_slice()
                .map_err(|_| CommandTranslationError)?;
            SessionCommand::ApplyQuickPreset(QuickPresetValues {
                equalizer: Some(custom_curve(state, gains)?),
                ..Default::default()
            })
        }
        Id::ImportCustomEqualizerProfiles | Id::ExportCustomEqualizerProfiles => {
            return Err(CommandTranslationError);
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
            let mode = parse_spatial_audio_mode(&code_value()?)?;
            if state.model.capabilities().spatial_audio_content_write {
                SessionCommand::SetSpatialAudioContent(mode)
            } else {
                // The D1202 family carries the mode in the control frame: keep
                // the reported enabled flag and let the family's write change
                // only the mode.
                let current = state.spatial_audio.ok_or(CommandTranslationError)?;
                SessionCommand::SetSpatialAudio(SpatialAudioWrite {
                    enabled: current.enabled,
                    mode: Some(mode),
                    music_mode: None,
                })
            }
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
        Id::SideTone => SessionCommand::SetSideTone(bool_value()?),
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
        Id::AutoPowerOff => auto_power_off_command(state, &code_value()?)?,
        Id::AutoPowerOffPrompt => SessionCommand::SetAutoPowerOffPrompt(bool_value()?),
        Id::ListeningModePrompt => SessionCommand::SetListeningModePrompt(bool_value()?),
        Id::NoiseCancelingPrompt => SessionCommand::SetNoiseCancelingPrompt(bool_value()?),
        Id::IncomingCallsDuringBluetoothMode => {
            SessionCommand::SetIncomingCallsDuringBluetoothMode(bool_value()?)
        }
        Id::DoublePress => double_press_command(state, value)?,
        Id::LightsEnabled
        | Id::LightsBrightness
        | Id::AutoLightsOffMinutes
        | Id::LightsColor
        | Id::LightsMode => lights_command(state, setting_id, value)?,
        Id::LeftDoublePressDuringCall
        | Id::RightDoublePressDuringCall
        | Id::LeftLongPressDuringCall
        | Id::RightLongPressDuringCall => {
            call_button_command(state, setting_id, value)?.ok_or(CommandTranslationError)?
        }
        Id::AutoStopTimer => targeted_command(readout, setting_id, value)?,
        Id::AutoStopTimerDuration => targeted_command(readout, setting_id, value)?,
        Id::CreateAlarm
        | Id::DeleteAlarm1
        | Id::DeleteAlarm2
        | Id::DeleteAlarm3
        | Id::DeleteAlarm4
        | Id::DeleteAlarm5
        | Id::Alarm1Enabled
        | Id::Alarm1Time
        | Id::Alarm1Repeat
        | Id::Alarm1WakeUpTune
        | Id::Alarm1Volume
        | Id::Alarm1SnoozeDuration
        | Id::Alarm2Enabled
        | Id::Alarm2Time
        | Id::Alarm2Repeat
        | Id::Alarm2WakeUpTune
        | Id::Alarm2Volume
        | Id::Alarm2SnoozeDuration
        | Id::Alarm3Enabled
        | Id::Alarm3Time
        | Id::Alarm3Repeat
        | Id::Alarm3WakeUpTune
        | Id::Alarm3Volume
        | Id::Alarm3SnoozeDuration
        | Id::Alarm4Enabled
        | Id::Alarm4Time
        | Id::Alarm4Repeat
        | Id::Alarm4WakeUpTune
        | Id::Alarm4Volume
        | Id::Alarm4SnoozeDuration
        | Id::Alarm5Enabled
        | Id::Alarm5Time
        | Id::Alarm5Repeat
        | Id::Alarm5WakeUpTune
        | Id::Alarm5Volume
        | Id::Alarm5SnoozeDuration => targeted_command(readout, setting_id, value)?,
        _ => return Err(CommandTranslationError),
    }))
}

/// What one catalog entry writes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// A typed session command.
    Session(SessionCommand),
    /// Enable and select the post-sleep action, or disable and retain it.
    SleepAudio(Option<PostSleepAudio>),
    /// A local equalizer-profile operation that does not touch the device.
    Local(LocalWrite),
}

/// A local equalizer-profile operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalWrite {
    /// Save the currently reported visible curve under this name.
    SaveProfile(String),
    /// Delete the saved profile with this name.
    DeleteProfile(String),
    /// Import the profiles carried by this JSON document.
    ImportProfiles(String),
    /// Select the profiles the export output reports.
    SelectExportProfiles(Vec<String>),
}

/// The catalog does not translate this parsed value into a device command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandTranslationError;

impl std::fmt::Display for CommandTranslationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the setting is not writable for the connected model")
    }
}

impl std::error::Error for CommandTranslationError {}

/// A battery reading with the model's raw fraction preserved for clients.
///
/// The state stores percentages; the raw numerator is reconstructed on the
/// model's declared step scale so `battery_shape` can recognize exact readings
/// and the UI's progress fraction keeps the same value as the legacy driver.
/// The decoder truncates `step * 100 / scale`, so the nearest step is
/// recovered instead of truncating `percent * scale / 100` again; for scales
/// that divide 100 exactly (5, 10 and 100) the result is unchanged.
fn battery_information(percent: u8, scale: u8) -> Setting {
    let numerator = (u16::from(percent) * u16::from(scale) + 50) / 100;
    information_with_translation(format!("{numerator}/{scale}"), &format!("{percent}%"))
}

#[cfg(test)]
mod tests {
    use openscl4_models::{
        Alarm, AlarmRepeat, AlarmWakeUpTune, AutoStopTimer, HostDevice, ModelDriver, d1301,
    };
    use openscl4_protocol::FrameDecoder;

    use super::*;
    use crate::client::SettingMap;
    use crate::settings::{Range, Setting, SettingId};

    /// A measured virtual state from `core/data`, decoded by its own driver.
    fn measured_state(model: ModelDriver, bytes: &[u8]) -> DeviceState {
        let mut decoder = FrameDecoder::default();
        decoder.push(bytes);
        let frame = decoder
            .next_frame()
            .expect("the fixture frame decodes")
            .expect("a complete frame");
        model
            .decode_state(&frame.body)
            .expect("the fixture is valid for its driver")
    }

    fn a3954_state() -> DeviceState {
        measured_state(
            ModelDriver::A3954,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/a3954-state.bin"
            )),
        )
    }

    fn a3949_state() -> DeviceState {
        measured_state(
            ModelDriver::A3949,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/a3949-state.bin"
            )),
        )
    }

    /// A3949's one-earbud write is valid only on the confirmed host side.
    /// Other models keep both sides available in the same state.
    #[test]
    fn one_earbud_side_availability_is_the_shared_catalog_rule() {
        let readout = Readout::default();
        let mut a3949 = a3949_state();
        a3949.tws_connected = Some(false);
        a3949.host_device = Some(HostDevice::Right);
        assert!(setting(&a3949, &readout, SettingId::LeftSinglePress).is_none());
        assert!(setting(&a3949, &readout, SettingId::RightSinglePress).is_some());
        assert!(setting(&a3949, &readout, SettingId::ResetButtonsToDefault).is_some());

        a3949.host_device = Some(HostDevice::Left);
        assert!(setting(&a3949, &readout, SettingId::LeftSinglePress).is_some());
        assert!(setting(&a3949, &readout, SettingId::RightSinglePress).is_none());

        a3949.host_device = None;
        assert!(setting(&a3949, &readout, SettingId::LeftSinglePress).is_none());
        assert!(setting(&a3949, &readout, SettingId::RightSinglePress).is_none());
        assert!(setting(&a3949, &readout, SettingId::ResetButtonsToDefault).is_some());

        a3949.tws_connected = Some(true);
        a3949.host_device = Some(HostDevice::Right);
        assert!(setting(&a3949, &readout, SettingId::LeftSinglePress).is_some());
        assert!(setting(&a3949, &readout, SettingId::RightSinglePress).is_some());

        let mut a3954 = a3954_state();
        a3954.tws_connected = Some(false);
        a3954.host_device = None;
        assert!(
            setting(&a3954, &readout, SettingId::LeftSinglePress).is_some(),
            "a non-A3949 one-earbud state does not hide the left side"
        );
        assert!(
            setting(&a3954, &readout, SettingId::RightSinglePress).is_some(),
            "a non-A3949 one-earbud state does not hide the right side"
        );
        let settings = SettingMap::from_iter([
            (SettingId::LeftSinglePress, Setting::Toggle { value: false }),
            (
                SettingId::RightSinglePress,
                Setting::Toggle { value: false },
            ),
        ]);
        assert_eq!(
            crate::client::availability::SettingAvailability::Available,
            crate::client::availability::setting_availability(&settings, "leftSinglePress")
        );
        assert_eq!(
            crate::client::availability::SettingAvailability::Available,
            crate::client::availability::setting_availability(&settings, "rightSinglePress")
        );
    }

    fn d1301_state() -> DeviceState {
        measured_state(
            ModelDriver::D1301,
            include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../core/data/d1301-post-sleep-pause.bin"
            )),
        )
    }

    #[test]
    fn d1301_timer_and_alarm_rows_respect_confirmed_definitions_and_limits() {
        let state = d1301_state();
        let timer = AutoStopTimer {
            enabled: Some(false),
            duration_minutes: 30,
            unknown: 1,
            time_left_seconds: 60,
        };
        let alarm = |id| Alarm {
            id,
            enabled: false,
            time: 405,
            repeat: AlarmRepeat::from_bits_truncate(0),
            wake_up_tune: AlarmWakeUpTune::Bloom,
            volume: 50,
            snooze_duration_in_minutes: 10,
        };
        let two_alarms = Readout {
            auto_stop_timer: Some(timer),
            alarms: Some(vec![alarm(0), alarm(1)]),
            ..Readout::default()
        };

        assert_eq!(
            setting(&state, &two_alarms, SettingId::AutoStopTimerDuration),
            Some(Setting::I32Range {
                setting: Range {
                    range: 1..=i32::from(d1301::AUTO_STOP_TIMER_MAX_MINUTES),
                    step: 1,
                },
                value: 30,
            }),
            "the duration preserves minutes and the legacy 1..=240 bounds"
        );
        assert_eq!(
            setting(&state, &two_alarms, SettingId::CreateAlarm),
            Some(Setting::Action),
            "the create action is offered while the list has a free slot"
        );
        assert_eq!(
            setting(&state, &two_alarms, SettingId::Alarm1Time),
            Some(Setting::TimeOfDay {
                minutes_after_midnight: 405
            })
        );
        assert_eq!(
            setting(&state, &two_alarms, SettingId::Alarm3Time),
            None,
            "no row exists for an alarm the confirmed list does not report"
        );

        let full = Readout {
            alarms: Some((0..MAX_ALARMS as u8).map(alarm).collect()),
            ..two_alarms.clone()
        };
        assert_eq!(
            setting(&state, &full, SettingId::CreateAlarm),
            None,
            "a full five-alarm list does not offer an action the core would refuse"
        );

        let unknown_timer = Readout {
            auto_stop_timer: Some(AutoStopTimer {
                enabled: None,
                ..timer
            }),
            ..two_alarms
        };
        assert_eq!(
            setting(&state, &unknown_timer, SettingId::AutoStopTimer),
            None,
            "an unrecognized timer enable byte is not a confirmed off value"
        );
        assert_eq!(
            setting(&state, &unknown_timer, SettingId::AutoStopTimerDuration),
            None,
            "the duration write repeats the enable flag, so it is not offered when that flag is unknown"
        );
    }

    /// The stable codes and the displayed values of a select setting.
    fn select_options(setting: &Setting) -> (Vec<String>, Vec<String>) {
        match setting {
            Setting::Select { setting, .. } => (
                setting.options.iter().map(ToString::to_string).collect(),
                setting.localized_options.clone(),
            ),
            Setting::OptionalSelect { setting, .. } => (
                setting.options.iter().map(ToString::to_string).collect(),
                setting.localized_options.clone(),
            ),
            other => panic!("expected a select, got {other:?}"),
        }
    }

    /// The limiter's refresh rate and the Easy Chat wait time share the `10s` code, so each publishes a displayed
    /// value of its own; a page shows the displayed values and never the codes.
    #[test]
    fn the_high_volume_limiter_and_easy_chat_publish_their_own_displayed_values() {
        let state = a3954_state();
        let readout = Readout::default();
        let (limiter_codes, limiter_labels) = select_options(
            &setting(&state, &readout, SettingId::LimitHighVolumeRefreshRate)
                .expect("the measured Liberty 4 Pro reports the limiter's refresh rate"),
        );
        assert_eq!(
            vec!["RealTime", "10s", "1m"],
            limiter_codes,
            "the command contract keeps the stable option codes"
        );
        assert_eq!(
            vec!["Every reading", "Every 10 seconds", "Every minute"],
            limiter_labels,
            "the page gets the limiter's displayed values"
        );
        let (easy_chat_codes, easy_chat_labels) = select_options(
            &setting(&state, &readout, SettingId::EasyChatWaitTime)
                .expect("the measured Liberty 4 Pro reports the Easy Chat wait time"),
        );
        assert_eq!(vec!["5s", "10s", "15s"], easy_chat_codes);
        assert_eq!(
            vec!["5 seconds", "10 seconds", "15 seconds"],
            easy_chat_labels,
            "the wait time has its own displayed values"
        );
        assert_ne!(
            limiter_labels[1], easy_chat_labels[1],
            "the two settings share a code but must not share a displayed value"
        );
    }

    /// A button action's displayed value is the action's name, not the wire identifier the command contract uses.
    #[test]
    fn button_actions_publish_displayed_values_not_protocol_codes() {
        let state = a3954_state();
        let readout = Readout::default();
        let (codes, labels) = select_options(
            &setting(&state, &readout, SettingId::LeftSinglePress)
                .expect("the measured Liberty 4 Pro reports its gesture actions"),
        );
        assert!(
            codes.iter().any(|code| code == "VolumeUp"),
            "the stable option codes stay in the command contract: {codes:?}"
        );
        assert!(
            labels.iter().any(|label| label == "Volume up"),
            "the page gets the displayed value: {labels:?}"
        );
        for identifier in ["VolumeUp", "VolumeDown", "NoiseCanceling", "GamingMode"] {
            assert!(
                !labels.iter().any(|label| label == identifier),
                "{identifier} is a protocol identifier, not a displayed value: {labels:?}"
            );
        }
    }

    /// Unknown sound-mode values are refused with the catalog's typed translation error before any command is built,
    /// and the known values still parse into their typed sub-modes.
    #[test]
    fn sound_mode_sub_modes_keep_their_typed_refusals() {
        use openscl4_models::AmbientNoiseCancelingMode;

        for (code, expected) in [
            ("Transport", AmbientNoiseCancelingMode::Transport),
            ("Outdoor", AmbientNoiseCancelingMode::Outdoor),
            ("Indoor", AmbientNoiseCancelingMode::Indoor),
            ("Custom", AmbientNoiseCancelingMode::Custom),
        ] {
            assert_eq!(
                Ok(expected),
                parse_ambient_noise_canceling_mode(code),
                "{code}"
            );
        }
        assert_eq!(
            Err(CommandTranslationError),
            parse_ambient_noise_canceling_mode("SomeModeNoDeviceUses")
        );
        for (code, expected) in [
            ("FullyTransparent", TransparencyMode::FullyTransparent),
            ("VocalMode", TransparencyMode::VocalMode),
        ] {
            assert_eq!(Ok(expected), parse_transparency_mode(code), "{code}");
        }
        assert_eq!(
            Err(CommandTranslationError),
            parse_transparency_mode("SomeModeNoDeviceUses")
        );
        let state = a3954_state();
        let strengths = RememberedStrengths::default();
        assert_eq!(
            CommandTranslationError,
            ambient_sound_mode_command(&state, "SomeModeNoDeviceUses", &strengths).unwrap_err()
        );
        assert_eq!(
            CommandTranslationError,
            ambient_sound_mode_command(&state, "AirplaneMode", &strengths).unwrap_err()
        );
    }

    /// The raw fraction is reconstructed on the model's scale, including a
    /// scale that does not divide 100, so a future battery scale cannot silently
    /// truncate every reading to zero steps.
    #[test]
    fn battery_fraction_reconstructs_the_models_step_for_any_scale() {
        for (percent, scale, expected) in [
            (0, 5, "0/5"),
            (20, 5, "1/5"),
            (100, 5, "5/5"),
            (10, 10, "1/10"),
            (80, 10, "8/10"),
            (100, 10, "10/10"),
            (0, 100, "0/100"),
            (83, 100, "83/100"),
            (100, 100, "100/100"),
            // Scales that do not divide 100: the nearest step is recovered
            // rather than truncating `percent * scale / 100`.
            (33, 3, "1/3"),
            (66, 3, "2/3"),
            (100, 3, "3/3"),
            (14, 7, "1/7"),
            (28, 7, "2/7"),
            (57, 7, "4/7"),
            (85, 7, "6/7"),
            (100, 7, "7/7"),
        ] {
            assert_eq!(
                battery_information(percent, scale),
                Setting::Information {
                    value: expected.to_owned(),
                    translated_value: format!("{percent}%"),
                },
                "percent {percent} on scale {scale}"
            );
        }
    }
}
