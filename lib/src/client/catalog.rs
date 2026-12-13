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
//! the command line's `device` command and the closed desktop pilot
//! (`openscl4 --desktop-pilot`) both read and write settings through this one
//! table, so they cannot disagree about a setting id, an option code or the
//! command a choice sends. The Android Compose pilot does not consume it; its
//! module talks to the modular session through its own UniFFI projection, so
//! this module has no Android caller.
//!
//! The JSON envelope and value types are the ones the CLI contract has always
//! used ([`Setting`], [`Value`], [`CategoryId`]); what changed is the source of
//! truth. Identifiers the privacy decision reserves — serial numbers and
//! Bluetooth addresses — have no entry and are refused as unsupported.
//!
//! The parity matrix's exceptions stay explicit here, not only in a pull
//! request. The A3955 `immersiveExperience` is written with an acknowledgement
//! and has no readable state field, so the catalog has no value to show and
//! refuses both its read and its write as unsupported. The A3031/A3951 side tone is parsed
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

use openscl4_models::{
    A3116_CUSTOM_PRESET_ID, A3959MultiScene, A3959NoiseCancelingMode, Alarm, AlarmRepeat,
    AlarmWakeUpTune, AmbientNoiseCancelingMode, AmbientSoundModeCycle, AmbientSoundModeCycleState,
    AutoPowerOffSetting, AutoStopTimer, AutoStopTimerSetting, Button, ButtonAction, CaseFeatures,
    CaseLanguage, ColorfulLightsMode, ColorfulLightsSetting, DeviceState, DoublePressConfiguration,
    DualButton, EasyChatSetting, EasyChatWaitTime, EqualizerSetting, ExtendedSoundModeSetting,
    FamilyButton, Gesture, LEGACY_CUSTOM_PRESET_ID, LimitHighVolume, ListeningMode,
    ManagedSoundModeField, ManagedSoundModeWrite, ModelDriver, MultiSceneNoiseCanceling,
    NoiseCancelingMode, PostSleepAudio, RgbColor, SleepAudio, SoundMode, SoundModeSetting,
    SpatialAudioMode, SpatialAudioMusicMode, SpatialAudioState, SpatialAudioWrite,
    TransparencyMode, TransportationMode, VolumeLimitRefreshRate,
};
use openscl4_session::{QuickPresetValues, SessionCommand};
use openscq30_lib::settings::{
    CategoryId, Equalizer, ModifiableSelectCommand, Range, Select, Setting, SettingId, Value,
};
use palette::{Hsv, IntoColor, Srgb, rgb::Rgb};

use crate::i18n::fl;

/// The measured band frequencies of the common eight-band curve and the legacy ten-band family are the shared table
/// in `openscq30_lib::client::equalizer`; this module adds only the Motion+ nine-band layout it supports.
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

const GENERAL_SETTINGS: &[SettingId] = &[SettingId::ResetButtonsToDefault, SettingId::PowerOff];
const SOUND_MODE_SETTINGS: &[SettingId] = &[
    SettingId::AmbientSoundMode,
    SettingId::NoiseCancelingMode,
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
            information_with_translation(detected.to_string(), if detected { "Yes" } else { "No" })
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
        Id::BatteryLevel => information(format!("{}%", state.battery.device?)),
        Id::BatteryLevelLeft => information(format!("{}%", state.battery.left?)),
        Id::BatteryLevelRight => information(format!("{}%", state.battery.right?)),
        Id::CaseBatteryLevel => information(format!("{}%", state.battery.case?)),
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
        Id::AmbientSoundMode => ambient_sound_mode_command(state, &code_value()?, strengths)?,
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
                .map_err(|_| CommandTranslationError)?
                .ok_or(CommandTranslationError)?;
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

/// The visible equalizer bands of the model, in hertz.
pub fn equalizer_bands(model: ModelDriver) -> Option<&'static [u16]> {
    // The stored curve carries the preset bands, while the user-facing setting
    // exposes the visible ones: eight on the common layout and nine on the
    // Motion+. The common table is shared with the desktop client; the Motion+
    // layout is this client's own.
    match model.equalizer_bands() {
        9 => Some(&NINE_BAND_HZ),
        stored => openscq30_lib::client::equalizer::visible_equalizer_bands(stored),
    }
}

/// The user-facing equalizer scale of the model: fraction digits, minimum and
/// maximum.
///
/// The A3116 legacy registration uses whole decibels from -6 to 6; the measured
/// models expose the shared tenths-of-a-decibel curve.
fn equalizer_scale(model: ModelDriver) -> (i16, i16, i16) {
    match model {
        ModelDriver::A3116 => (0, -6, 6),
        _ => (1, -120, 134),
    }
}

/// Converts the shared tenths-of-a-decibel curve to the model's legacy scale.
fn user_curve(model: ModelDriver, gains: &[i16]) -> Vec<i16> {
    match model {
        ModelDriver::A3116 => gains.iter().map(|gain| gain / 10).collect(),
        _ => gains.to_vec(),
    }
}

/// Converts a curve in the model's legacy scale to the shared tenths-of-a-decibel
/// curve.
fn state_curve(model: ModelDriver, gains: &[i16]) -> Result<Vec<i16>, CommandTranslationError> {
    gains
        .iter()
        .map(|gain| match model {
            ModelDriver::A3116 => gain.checked_mul(10).ok_or(CommandTranslationError),
            _ => Ok(*gain),
        })
        .collect()
}

/// The custom-curve preset id the model writes, or `None` without a custom curve.
fn custom_preset_id(model: ModelDriver) -> Option<u16> {
    match model {
        // The A3949 registration has no custom preset.
        ModelDriver::A3949 => None,
        // The Motion+ presets are one byte, so its custom marker is `0x0f`.
        ModelDriver::A3116 => Some(A3116_CUSTOM_PRESET_ID),
        _ => Some(CUSTOM_PRESET_ID),
    }
}

/// Whether the model exposes saved equalizer profiles and their import/export.
pub fn local_profiles_available(state: &DeviceState) -> bool {
    state.model.capabilities().equalizer_write && state.equalizer.is_some()
}

/// The constraint list an imported profile document is validated against.
///
/// The tuple is the band count, the fraction digits and the legacy-scale minimum
/// and maximum the imported decibel values are scaled into.
pub fn profile_constraints(state: &DeviceState) -> Option<(usize, i16, i16, i16)> {
    let bands = equalizer_bands(state.model)?;
    let (fraction_digits, min, max) = equalizer_scale(state.model);
    Some((bands.len(), fraction_digits, min, max))
}

/// The visible curve of the confirmed equalizer, in the model's legacy scale.
pub fn visible_curve(state: &DeviceState) -> Option<Vec<i16>> {
    let equalizer = state.equalizer?;
    let bands = equalizer_bands(state.model)?;
    Some(user_curve(
        state.model,
        &equalizer.volume_adjustments[..bands.len()],
    ))
}

/// The values an exported profile document reports for the selected profiles.
fn export_profiles_json(
    state: &DeviceState,
    profiles: &[(String, Vec<i16>)],
    selection: &[String],
) -> String {
    let (fraction_digits, _, _) = equalizer_scale(state.model);
    let transferred = profiles
        .iter()
        .filter(|(name, _)| selection.contains(name))
        .map(
            |(name, values)| openscq30_lib::equalizer_profiles::TransferProfile {
                name: name.clone(),
                volume_adjustments: openscq30_lib::equalizer_profiles::decibels(
                    values,
                    fraction_digits,
                ),
            },
        )
        .collect::<Vec<_>>();
    openscq30_lib::equalizer_profiles::profiles_json(&transferred)
}

/// The local profile selected when the reported curve matches a stored one.
fn current_custom_profile(state: &DeviceState, profiles: &[(String, Vec<i16>)]) -> Option<String> {
    let equalizer = state.equalizer?;
    if Some(equalizer.preset_id) != custom_preset_id(state.model) {
        return None;
    }
    let curve = visible_curve(state)?;
    profiles
        .iter()
        .find(|(_, stored)| normalized_profile_curve(stored, curve.len()) == curve)
        .map(|(name, _)| name.clone())
}

/// Normalizes a stored curve to the model's visible band count.
///
/// Old installations saved shorter or longer curves than the connected model
/// exposes. The legacy handler padded a short curve with zeros and truncated a
/// longer one to the visible bands instead of rejecting the profile, so a saved
/// profile keeps applying after the band layout of a model changes.
fn normalized_profile_curve(stored: &[i16], bands: usize) -> Vec<i16> {
    let mut curve = stored.iter().copied().take(bands).collect::<Vec<_>>();
    curve.resize(bands, 0);
    curve
}

fn custom_equalizer_profile_setting(state: &DeviceState, readout: &Readout) -> Option<Setting> {
    if !custom_profile_writable(state) {
        return None;
    }
    let profiles = readout.profiles.as_ref()?;
    let names = profiles
        .iter()
        .map(|(name, _)| name.as_str())
        .collect::<Vec<_>>();
    Some(Setting::ModifiableSelect {
        setting: Select {
            options: names
                .iter()
                .map(|name| Cow::Owned((*name).to_owned()))
                .collect(),
            localized_options: names.iter().map(|name| (*name).to_owned()).collect(),
        },
        value: current_custom_profile(state, profiles).map(Cow::Owned),
    })
}

/// Whether the model has a writable custom-marker curve.
fn custom_profile_writable(state: &DeviceState) -> bool {
    let Some(curve) = visible_curve(state) else {
        return false;
    };
    custom_curve_writable(state, &curve)
}

/// Whether the reported visible curve would be accepted as a custom write.
fn custom_curve_writable(state: &DeviceState, visible: &[i16]) -> bool {
    custom_curve(state, visible).is_ok()
}

/// Builds the writable custom curve from the curve in the model's legacy scale.
fn custom_curve(
    state: &DeviceState,
    visible: &[i16],
) -> Result<EqualizerSetting, CommandTranslationError> {
    let bands = equalizer_bands(state.model).ok_or(CommandTranslationError)?;
    if visible.len() != bands.len() {
        return Err(CommandTranslationError);
    }
    let mut volume_adjustments = [0i16; 10];
    volume_adjustments[..bands.len()].copy_from_slice(&state_curve(state.model, visible)?);
    let setting = EqualizerSetting {
        preset_id: custom_preset_id(state.model).ok_or(CommandTranslationError)?,
        volume_adjustments,
    };
    if state.model.equalizer_is_writable(setting) {
        Ok(setting)
    } else {
        Err(CommandTranslationError)
    }
}

/// The preset table the model exposes through `presetEqualizerProfile`.
///
/// The table comes from the shared client rule in `openscq30_lib::client::equalizer`, the same one the
/// desktop pilot's chips use: it reads the modular core's own factory table for the model, so the CLI
/// contract and the page cannot list different presets.
fn preset_table(model: ModelDriver) -> Option<Vec<(&'static str, EqualizerSetting)>> {
    let shared = openscq30_lib::client::equalizer::factory_presets(model);
    (!shared.is_empty()).then(|| {
        shared
            .into_iter()
            .map(|preset| (preset.name, preset.setting))
            .collect()
    })
}

fn preset_equalizer_profile_setting(state: &DeviceState) -> Option<Setting> {
    let table = preset_table(state.model)?;
    let bands = equalizer_bands(state.model)?;
    let (fraction_digits, min, max) = equalizer_scale(state.model);
    let equalizer = state.equalizer?;
    let current = table
        .iter()
        .find(|(_, preset)| preset.preset_id == equalizer.preset_id)
        .map(|(name, _)| *name);
    let options = table.iter().map(|(name, _)| *name).collect::<Vec<_>>();
    Some(Setting::PresetEqualizerProfileSelect {
        equalizer: Equalizer {
            band_hz: Cow::Borrowed(bands),
            fraction_digits,
            min,
            max,
        },
        select: Select {
            localized_options: options.iter().map(|name| (*name).to_owned()).collect(),
            options: options
                .iter()
                .map(|name| Cow::Owned((*name).to_owned()))
                .collect(),
        },
        presets: table
            .iter()
            .map(|(_, preset)| user_curve(state.model, &preset.volume_adjustments[..bands.len()]))
            .collect(),
        value: current.map(Cow::Borrowed),
    })
}

fn preset_equalizer_profile(state: &DeviceState, name: &str) -> Option<EqualizerSetting> {
    preset_table(state.model)?
        .into_iter()
        .find(|(preset_name, _)| preset_name.eq_ignore_ascii_case(name))
        .map(|(_, preset)| preset)
}

fn targeted_setting(readout: &Readout, setting_id: SettingId) -> Option<Setting> {
    use SettingId as Id;
    match setting_id {
        Id::AutoStopTimer => {
            let timer = readout.auto_stop_timer?;
            let enabled = timer.enabled?;
            Some(toggle(enabled))
        }
        Id::AutoStopTimerDuration => {
            let timer = readout.auto_stop_timer?;
            Some(i32_range(
                1,
                i32::from(openscl4_models::d1301::AUTO_STOP_TIMER_MAX_MINUTES),
                1,
                i32::from(timer.duration_minutes),
            ))
        }
        Id::CreateAlarm => readout.alarms.as_ref().map(|_| Setting::Action),
        _ => {
            let (index, field) = alarm_field(setting_id)?;
            let alarms = readout.alarms.as_ref()?;
            let alarm = alarms.get(index)?;
            Some(match field {
                AlarmField::Delete => Setting::Action,
                AlarmField::Enabled => toggle(alarm.enabled),
                AlarmField::Time => Setting::TimeOfDay {
                    minutes_after_midnight: i32::from(alarm.time),
                },
                // The alarm repeat days are a multi-select value: the command line writes the chosen codes through
                // `SetAlarm`, while the closed desktop pilot renders the confirmed list read-only because its row
                // model has no multi-select control. The limitation is declared in `desktop/src/pilot/app_settings.rs`
                // and `docs/development.md`; it is not a dropped setting.
                AlarmField::Repeat => Setting::MultiSelect {
                    setting: Select {
                        options: ALARM_DAYS.iter().map(|day| Cow::Borrowed(*day)).collect(),
                        localized_options: ALARM_DAYS.iter().map(|day| (*day).to_owned()).collect(),
                    },
                    values: ALARM_DAYS
                        .iter()
                        .zip(ALARM_DAY_BITS)
                        .filter(|(_, bit)| alarm.repeat.contains(*bit))
                        .map(|(day, _)| Cow::Borrowed(*day))
                        .collect(),
                },
                AlarmField::WakeUpTune => select(&ALARM_TUNES, alarm_tune_code(alarm.wake_up_tune)),
                AlarmField::Volume => i32_range(0, 100, 1, i32::from(alarm.volume)),
                AlarmField::SnoozeDuration => i32_range(
                    0,
                    i32::from(openscl4_models::d1301::ALARM_MAX_SNOOZE_MINUTES),
                    1,
                    i32::from(alarm.snooze_duration_in_minutes),
                ),
            })
        }
    }
}

fn targeted_command(
    readout: &Readout,
    setting_id: SettingId,
    value: &Value,
) -> Result<SessionCommand, CommandTranslationError> {
    use SettingId as Id;
    match setting_id {
        Id::AutoStopTimer => {
            let timer = readout.auto_stop_timer.ok_or(CommandTranslationError)?;
            let enabled = value.try_as_bool().map_err(|_| CommandTranslationError)?;
            Ok(SessionCommand::SetAutoStopTimer(AutoStopTimerSetting {
                enabled,
                duration_minutes: timer.duration_minutes,
            }))
        }
        Id::AutoStopTimerDuration => {
            let timer = readout.auto_stop_timer.ok_or(CommandTranslationError)?;
            let enabled = timer.enabled.ok_or(CommandTranslationError)?;
            let duration_minutes =
                i16::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                    .map_err(|_| CommandTranslationError)?;
            Ok(SessionCommand::SetAutoStopTimer(AutoStopTimerSetting {
                enabled,
                duration_minutes,
            }))
        }
        Id::CreateAlarm => {
            let alarms = readout.alarms.as_ref().ok_or(CommandTranslationError)?;
            if alarms.len() >= MAX_ALARMS {
                return Err(CommandTranslationError);
            }
            let id = u8::try_from(alarms.len()).map_err(|_| CommandTranslationError)?;
            Ok(SessionCommand::SetAlarm(Alarm::default_with_id(id)))
        }
        _ => {
            let (index, field) = alarm_field(setting_id).ok_or(CommandTranslationError)?;
            let alarms = readout.alarms.as_ref().ok_or(CommandTranslationError)?;
            let mut alarm = match alarms.get(index) {
                Some(alarm) => *alarm,
                None if index == alarms.len() && alarms.len() < MAX_ALARMS => {
                    Alarm::default_with_id(
                        u8::try_from(index).map_err(|_| CommandTranslationError)?,
                    )
                }
                None => return Err(CommandTranslationError),
            };
            match field {
                AlarmField::Delete => {
                    if index >= alarms.len() {
                        return Err(CommandTranslationError);
                    }
                    return Ok(SessionCommand::DeleteAlarm(
                        u8::try_from(index).map_err(|_| CommandTranslationError)?,
                    ));
                }
                AlarmField::Enabled => {
                    alarm.enabled = value.try_as_bool().map_err(|_| CommandTranslationError)?;
                }
                AlarmField::Time => {
                    alarm.time =
                        i16::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                            .map_err(|_| CommandTranslationError)?;
                }
                AlarmField::Repeat => {
                    let days = match value {
                        Value::StringVec(days) => days,
                        _ => return Err(CommandTranslationError),
                    };
                    let mut repeat = AlarmRepeat::from_bits_truncate(0);
                    for day in days {
                        let bit = ALARM_DAYS
                            .iter()
                            .position(|name| name.eq_ignore_ascii_case(day))
                            .and_then(|position| ALARM_DAY_BITS.get(position))
                            .ok_or(CommandTranslationError)?;
                        repeat = repeat | *bit;
                    }
                    alarm.repeat = repeat;
                }
                AlarmField::WakeUpTune => {
                    let code = value.try_as_str().map_err(|_| CommandTranslationError)?;
                    alarm.wake_up_tune =
                        parse_alarm_wake_up_tune(code).ok_or(CommandTranslationError)?;
                }
                AlarmField::Volume => {
                    alarm.volume =
                        u8::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                            .map_err(|_| CommandTranslationError)?;
                }
                AlarmField::SnoozeDuration => {
                    alarm.snooze_duration_in_minutes =
                        u8::try_from(value.try_as_i32().map_err(|_| CommandTranslationError)?)
                            .map_err(|_| CommandTranslationError)?;
                }
            }
            Ok(SessionCommand::SetAlarm(alarm))
        }
    }
}

/// The alarm days in the legacy repeat order.
const ALARM_DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
/// The repeat bit of every alarm day, in [`ALARM_DAYS`] order.
const ALARM_DAY_BITS: [AlarmRepeat; 7] = [
    AlarmRepeat::SUNDAY,
    AlarmRepeat::MONDAY,
    AlarmRepeat::TUESDAY,
    AlarmRepeat::WEDNESDAY,
    AlarmRepeat::THURSDAY,
    AlarmRepeat::FRIDAY,
    AlarmRepeat::SATURDAY,
];
/// The alarm wake-up tunes in the legacy identifier order.
const ALARM_TUNES: [&str; 4] = ["Nature", "Glow", "Rhythm", "Bloom"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AlarmField {
    Delete,
    Enabled,
    Time,
    Repeat,
    WakeUpTune,
    Volume,
    SnoozeDuration,
}

fn alarm_field(setting_id: SettingId) -> Option<(usize, AlarmField)> {
    use SettingId as Id;
    Some(match setting_id {
        Id::DeleteAlarm1 => (0, AlarmField::Delete),
        Id::DeleteAlarm2 => (1, AlarmField::Delete),
        Id::DeleteAlarm3 => (2, AlarmField::Delete),
        Id::DeleteAlarm4 => (3, AlarmField::Delete),
        Id::DeleteAlarm5 => (4, AlarmField::Delete),
        Id::Alarm1Enabled => (0, AlarmField::Enabled),
        Id::Alarm1Time => (0, AlarmField::Time),
        Id::Alarm1Repeat => (0, AlarmField::Repeat),
        Id::Alarm1WakeUpTune => (0, AlarmField::WakeUpTune),
        Id::Alarm1Volume => (0, AlarmField::Volume),
        Id::Alarm1SnoozeDuration => (0, AlarmField::SnoozeDuration),
        Id::Alarm2Enabled => (1, AlarmField::Enabled),
        Id::Alarm2Time => (1, AlarmField::Time),
        Id::Alarm2Repeat => (1, AlarmField::Repeat),
        Id::Alarm2WakeUpTune => (1, AlarmField::WakeUpTune),
        Id::Alarm2Volume => (1, AlarmField::Volume),
        Id::Alarm2SnoozeDuration => (1, AlarmField::SnoozeDuration),
        Id::Alarm3Enabled => (2, AlarmField::Enabled),
        Id::Alarm3Time => (2, AlarmField::Time),
        Id::Alarm3Repeat => (2, AlarmField::Repeat),
        Id::Alarm3WakeUpTune => (2, AlarmField::WakeUpTune),
        Id::Alarm3Volume => (2, AlarmField::Volume),
        Id::Alarm3SnoozeDuration => (2, AlarmField::SnoozeDuration),
        Id::Alarm4Enabled => (3, AlarmField::Enabled),
        Id::Alarm4Time => (3, AlarmField::Time),
        Id::Alarm4Repeat => (3, AlarmField::Repeat),
        Id::Alarm4WakeUpTune => (3, AlarmField::WakeUpTune),
        Id::Alarm4Volume => (3, AlarmField::Volume),
        Id::Alarm4SnoozeDuration => (3, AlarmField::SnoozeDuration),
        Id::Alarm5Enabled => (4, AlarmField::Enabled),
        Id::Alarm5Time => (4, AlarmField::Time),
        Id::Alarm5Repeat => (4, AlarmField::Repeat),
        Id::Alarm5WakeUpTune => (4, AlarmField::WakeUpTune),
        Id::Alarm5Volume => (4, AlarmField::Volume),
        Id::Alarm5SnoozeDuration => (4, AlarmField::SnoozeDuration),
        _ => return None,
    })
}

fn alarm_tune_code(tune: AlarmWakeUpTune) -> &'static str {
    match tune {
        AlarmWakeUpTune::Nature => "Nature",
        AlarmWakeUpTune::Glow => "Glow",
        AlarmWakeUpTune::Rhythm => "Rhythm",
        AlarmWakeUpTune::Bloom => "Bloom",
    }
}

fn parse_alarm_wake_up_tune(code: &str) -> Option<AlarmWakeUpTune> {
    [
        AlarmWakeUpTune::Nature,
        AlarmWakeUpTune::Glow,
        AlarmWakeUpTune::Rhythm,
        AlarmWakeUpTune::Bloom,
    ]
    .into_iter()
    .find(|tune| alarm_tune_code(*tune).eq_ignore_ascii_case(code))
}

/// The local profile operation of a setting, if it has one.
fn local_command(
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

/// The button layout the state reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonLayout {
    Family,
    Paired,
    Dual,
    Generic,
}

fn button_layout(state: &DeviceState) -> Option<ButtonLayout> {
    if state.family_buttons.is_some() {
        Some(ButtonLayout::Family)
    } else if state.paired.is_some_and(|paired| paired.buttons.is_some()) {
        Some(ButtonLayout::Paired)
    } else if state.dual_buttons.is_some() {
        // The dual-battery family reports the TWS-aware button block instead
        // of the per-side paired layout.
        Some(ButtonLayout::Dual)
    } else if state.buttons.is_some() {
        Some(ButtonLayout::Generic)
    } else {
        None
    }
}

fn button_and_gesture(setting_id: SettingId) -> Option<(Button, Gesture)> {
    use SettingId as Id;
    Some(match setting_id {
        Id::LeftSinglePress => (Button::Left, Gesture::Single),
        Id::RightSinglePress => (Button::Right, Gesture::Single),
        Id::LeftDoublePress => (Button::Left, Gesture::Double),
        Id::RightDoublePress => (Button::Right, Gesture::Double),
        Id::LeftTriplePress => (Button::Left, Gesture::Triple),
        Id::RightTriplePress => (Button::Right, Gesture::Triple),
        Id::LeftLongPress => (Button::Left, Gesture::Long),
        Id::RightLongPress => (Button::Right, Gesture::Long),
        _ => return None,
    })
}

fn family_button(setting_id: SettingId) -> Option<FamilyButton> {
    use SettingId as Id;
    Some(match setting_id {
        Id::LeftSinglePress => FamilyButton::LeftSinglePress,
        Id::RightSinglePress => FamilyButton::RightSinglePress,
        Id::LeftDoublePress => FamilyButton::LeftDoublePress,
        Id::RightDoublePress => FamilyButton::RightDoublePress,
        Id::LeftTriplePress => FamilyButton::LeftTriplePress,
        Id::RightTriplePress => FamilyButton::RightTriplePress,
        Id::LeftLongPress => FamilyButton::LeftLongPress,
        Id::RightLongPress => FamilyButton::RightLongPress,
        Id::LeftSlideUp => FamilyButton::LeftSlideUp,
        Id::RightSlideUp => FamilyButton::RightSlideUp,
        Id::LeftSlideDown => FamilyButton::LeftSlideDown,
        Id::RightSlideDown => FamilyButton::RightSlideDown,
        _ => return None,
    })
}

/// The dual-battery button of one per-button setting id.
fn dual_button(setting_id: SettingId) -> Option<DualButton> {
    use SettingId as Id;
    Some(match setting_id {
        Id::LeftSinglePress => DualButton::LeftSinglePress,
        Id::RightSinglePress => DualButton::RightSinglePress,
        Id::LeftDoublePress => DualButton::LeftDoublePress,
        Id::RightDoublePress => DualButton::RightDoublePress,
        Id::LeftLongPress => DualButton::LeftLongPress,
        Id::RightLongPress => DualButton::RightLongPress,
        _ => return None,
    })
}

/// The call-button entry of the A3330's second legacy table.
fn call_button_and_gesture(setting_id: SettingId) -> Option<(Button, Gesture)> {
    use SettingId as Id;
    Some(match setting_id {
        Id::LeftDoublePressDuringCall => (Button::Left, Gesture::Double),
        Id::RightDoublePressDuringCall => (Button::Right, Gesture::Double),
        Id::LeftLongPressDuringCall => (Button::Left, Gesture::Long),
        Id::RightLongPressDuringCall => (Button::Right, Gesture::Long),
        _ => return None,
    })
}

fn call_action_name(id: u8) -> Option<&'static str> {
    CALL_ACTION_NAMES
        .iter()
        .find(|(action_id, _)| *action_id == id)
        .map(|(_, name)| *name)
}

fn call_action_id(name: &str) -> Option<u8> {
    CALL_ACTION_NAMES
        .iter()
        .find(|(_, action_name)| action_name.eq_ignore_ascii_case(name))
        .map(|(id, _)| *id)
}

fn action_name(id: u8) -> Option<&'static str> {
    ACTION_NAMES
        .iter()
        .find(|(action_id, _)| *action_id == id)
        .map(|(_, name)| *name)
}

fn action_id(name: &str) -> Option<u8> {
    ACTION_NAMES
        .iter()
        .find(|(_, action_name)| action_name.eq_ignore_ascii_case(name))
        .map(|(id, _)| *id)
}

/// Builds the optional-select setting of one button action.
fn button_setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
    // The A3330 call buttons are a second legacy table of the same paired
    // state, so they are read before the layout dispatch.
    if let Some(setting) = call_button_setting(state, setting_id) {
        return Some(setting);
    }
    let layout = button_layout(state)?;
    match layout {
        ButtonLayout::Family => {
            let button = family_button(setting_id)?;
            let buttons = state.family_buttons?;
            let status = buttons.status(button)?;
            let tws_connected = state.tws_connected?;
            let actions = state.model.family_button_actions(button)?;
            let options = ACTION_NAMES
                .iter()
                .filter(|(id, _)| actions.contains(id))
                .map(|(_, name)| *name)
                .collect::<Vec<_>>();
            let value = if status.is_disabled(tws_connected) {
                None
            } else {
                Some(action_name(status.action(tws_connected))?)
            };
            Some(optional_select(&options, value))
        }
        ButtonLayout::Paired => {
            let (button, gesture) = button_and_gesture(setting_id)?;
            let paired = state.paired?;
            let buttons = paired.buttons?;
            let status = buttons.status(button, gesture)?;
            let tws_connected = paired.tws.connected?;
            let options = ACTION_NAMES
                .iter()
                .filter(|(id, _)| {
                    state
                        .model
                        .paired_button_action_supported(button, gesture, *id)
                })
                .map(|(_, name)| *name)
                .collect::<Vec<_>>();
            let value = status.action(tws_connected).and_then(action_name);
            Some(optional_select(&options, value))
        }
        ButtonLayout::Dual => {
            let button = dual_button(setting_id)?;
            state.tws_status?;
            let options = state
                .model
                .dual_button_actions(button)
                .iter()
                .filter_map(|id| action_name(*id))
                .collect::<Vec<_>>();
            let value = state.dual_button_action(button).and_then(action_name);
            Some(optional_select(&options, value))
        }
        ButtonLayout::Generic => {
            let (button, gesture) = button_and_gesture(setting_id)?;
            let buttons = state.buttons?;
            let status = buttons.status(button, gesture)?;
            if status.enabled() == Some(false) {
                // The legacy command layer hides a disabled button; enabling
                // it needs the two-frame sequence of one session write.
                return None;
            }
            let tws_connected = if status.packed() {
                state.tws_connected?
            } else {
                state.tws_connected.unwrap_or(true)
            };
            let actions = state.model.button_actions()?;
            let options = ACTION_NAMES
                .iter()
                .filter(|(id, _)| actions.contains(id))
                .map(|(_, name)| *name)
                .collect::<Vec<_>>();
            let value = action_name(status.action(tws_connected));
            Some(optional_select(&options, value))
        }
    }
}

fn button_command(
    state: &DeviceState,
    setting_id: SettingId,
    value: &Value,
) -> Result<Option<SessionCommand>, CommandTranslationError> {
    let Some(layout) = button_layout(state) else {
        return Ok(None);
    };
    let family = if layout == ButtonLayout::Family {
        family_button(setting_id)
    } else {
        None
    };
    let dual = if layout == ButtonLayout::Dual {
        dual_button(setting_id)
    } else {
        None
    };
    let generic = if layout == ButtonLayout::Family || layout == ButtonLayout::Dual {
        None
    } else {
        button_and_gesture(setting_id)
    };
    if family.is_none() && dual.is_none() && generic.is_none() {
        return Ok(None);
    }
    let action = match value.try_as_optional_str() {
        Ok(Some(name)) => Some(action_id(name).ok_or(CommandTranslationError)?),
        Ok(None) => None,
        Err(_) => return Err(CommandTranslationError),
    };
    Ok(Some(if let Some(button) = family {
        SessionCommand::SetFamilyButtonAction { button, action }
    } else if let Some(button) = dual {
        SessionCommand::SetDualButtonAction { button, action }
    } else if let Some((button, gesture)) = generic {
        SessionCommand::SetButtonAction {
            button,
            gesture,
            action,
        }
    } else {
        return Ok(None);
    }))
}

/// Builds the optional-select setting of one A3330 call-button action.
fn call_button_setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
    let (button, gesture) = call_button_and_gesture(setting_id)?;
    let paired = state.paired?;
    let status = paired.call_buttons?.status(button, gesture)?;
    let tws_connected = paired.tws.connected?;
    let options = CALL_ACTION_NAMES
        .iter()
        .filter(|(id, _)| {
            state
                .model
                .call_button_action_supported(button, gesture, *id)
        })
        .map(|(_, name)| *name)
        .collect::<Vec<_>>();
    let value = status.action(tws_connected).and_then(call_action_name);
    Some(optional_select(&options, value))
}

fn call_button_command(
    state: &DeviceState,
    setting_id: SettingId,
    value: &Value,
) -> Result<Option<SessionCommand>, CommandTranslationError> {
    let Some((button, gesture)) = call_button_and_gesture(setting_id) else {
        return Ok(None);
    };
    if call_button_setting(state, setting_id).is_none() {
        return Err(CommandTranslationError);
    }
    let action = match value.try_as_optional_str() {
        Ok(Some(name)) => Some(call_action_id(name).ok_or(CommandTranslationError)?),
        Ok(None) => None,
        Err(_) => return Err(CommandTranslationError),
    };
    Ok(Some(SessionCommand::SetCallButtonAction {
        button,
        gesture,
        action,
    }))
}

/// The double-press action of a model that reports the single configuration byte.
fn double_press_setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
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

fn double_press_command(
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
fn lights_setting(state: &DeviceState, setting_id: SettingId) -> Option<Setting> {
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

fn lights_command(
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

fn optional_select(options: &[&'static str], value: Option<&'static str>) -> Setting {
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
            localized_options: labels.iter().map(|label| (*label).to_owned()).collect(),
        },
        value: value.map(Cow::Borrowed),
    }
}

fn information(value: String) -> Setting {
    Setting::Information {
        translated_value: value.clone(),
        value,
    }
}

/// A read-only information entry whose displayed form differs from its value.
fn information_with_translation(value: String, translated_value: &str) -> Setting {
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
fn charging_text(charging: bool) -> Setting {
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
    let labels: Vec<&'static str> = options.iter().map(|code| displayed_option(code)).collect();
    select_with_labels(options, &labels, value)
}

/// A select whose displayed values are not its codes, such as the two settings that share the `10s` code.
fn select_with_labels(options: &[&'static str], labels: &[&'static str], value: &str) -> Setting {
    Setting::Select {
        setting: Select {
            options: options
                .iter()
                .map(|option| Cow::Borrowed(*option))
                .collect(),
            localized_options: labels.iter().map(|label| (*label).to_owned()).collect(),
        },
        value: Cow::Owned(value.to_owned()),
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

fn sound_mode_options(state: &DeviceState) -> Vec<&'static str> {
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

fn ambient_sound_mode_command(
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
fn a3959_multi_scene_code(state: &DeviceState) -> Option<&'static str> {
    Some(match state.a3959_sound_modes()?.multi_scene {
        Some(A3959MultiScene::Transportation) => A3959_MULTI_SCENE_MODES[0],
        Some(A3959MultiScene::Outdoor) => A3959_MULTI_SCENE_MODES[1],
        Some(A3959MultiScene::Indoor) => A3959_MULTI_SCENE_MODES[2],
        None => A3959_MULTI_SCENE_CUSTOM,
    })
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
fn wind_noise_detected(state: &DeviceState) -> Option<bool> {
    if let Some(modes) = state.a3959_sound_modes() {
        return Some(modes.wind_noise_detected);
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
fn manual_noise_canceling_setting(state: &DeviceState) -> Option<Setting> {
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
fn manual_transparency_setting(state: &DeviceState) -> Option<Setting> {
    if let Some(level) = state.managed_sound_mode_value(ManagedSoundModeField::ManualTransparency) {
        return Some(i32_range(1, 5, 1, i32::from(level)));
    }
    let current = state.sound_mode_setting()?;
    (current.mode == SoundMode::Transparency && (1..=5).contains(&current.position))
        .then(|| i32_range(1, 5, 1, i32::from(6 - current.position)))
}

/// The legacy name of one reported P40i adaptive noise-canceling level.
fn adaptive_noise_canceling_code(level: u8) -> Option<String> {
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
fn extended_noise_canceling_modes(model: ModelDriver) -> Option<&'static [&'static str]> {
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

const NAMED_MANUAL_LEVELS: [&str; 3] = ["Weak", "Moderate", "Strong"];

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
const D1202_ADAPTIVE_LEVELS: [&str; 3] = ["Weak", "Moderate", "Strong"];

/// The managed sound-mode block's noise-canceling sub-modes, by model.
///
/// The packed A3035/A3062 registration calls its first sub-mode `Custom`, the
/// A3040 registration calls it `Manual`, and the D1202 family adds the
/// `MultiScene` scenario. The values are the models' own wire bytes.
fn managed_noise_canceling_modes(model: ModelDriver) -> Option<&'static [&'static str]> {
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
fn managed_option_value(options: &[&str], code: &str) -> Result<u8, CommandTranslationError> {
    options
        .iter()
        .position(|option| *option == code)
        .and_then(|index| u8::try_from(index).ok())
        .ok_or(CommandTranslationError)
}

/// The managed sound-mode block's transparency sub-modes, by model.
fn managed_transparency_modes(model: ModelDriver) -> Option<&'static [&'static str]> {
    match model {
        ModelDriver::A3040 => Some(&TALK_MODE_TRANSPARENCY_MODES),
        ModelDriver::D1202 | ModelDriver::D1202C => Some(&D1202_TRANSPARENCY_MODES),
        _ => None,
    }
}

fn is_dual_battery(model: ModelDriver) -> bool {
    matches!(
        model,
        ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
    )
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

fn easy_chat_wait_time_code(wait_time: EasyChatWaitTime) -> &'static str {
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

fn auto_power_off_setting(state: &DeviceState) -> Option<Setting> {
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
            localized_options: localized.into_iter().map(ToOwned::to_owned).collect(),
        },
        value: Cow::Borrowed(value),
    })
}

fn auto_power_off_command(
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

fn parse_a3959_noise_canceling_mode(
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

fn parse_a3959_multi_scene(code: &str) -> Result<A3959MultiScene, CommandTranslationError> {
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

fn parse_transparency_mode(code: &str) -> Result<TransparencyMode, CommandTranslationError> {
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
fn parse_extended_noise_canceling_mode(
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
fn parse_extended_multi_scene(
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
fn parse_transportation_mode(code: &str) -> Result<TransportationMode, CommandTranslationError> {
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
    use openscl4_models::ModelDriver;
    use openscl4_protocol::FrameDecoder;

    use super::*;
    use crate::settings::{Setting, SettingId};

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
                "/../core/data/a3954-pilot-state.bin"
            )),
        )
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
}
