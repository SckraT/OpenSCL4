//! The driver variants selected from a checked identity response.

use crate::{
    A3116_AUTO_POWER_OFF_COMMAND, A3116_EQUALIZER_BANDS_COMMAND, A3909_BUTTON_ACTIONS,
    A3947_GAMING_MODE_COMMAND, A3954_AIR_PRESSURE, A3954_AMBIENT_SOUND_MODE_CYCLE,
    A3954_BUTTON_ACTIONS, A3954_CASE_BATTERY, A3954_CASE_FEATURES, A3954_CASE_FIRMWARE,
    A3954_CASE_LANGUAGE, A3954_DUAL_CONNECTIONS, A3954_EASY_CHAT_ENABLED,
    A3954_EASY_CHAT_WAIT_TIME, A3954_LDAC, A3954_LOW_BATTERY_PROMPT, A3954_SLIDE_DOWN_ACTIONS,
    A3954_SLIDE_UP_ACTIONS, A3954_SOUND_LEAK_COMPENSATION, A3954_SOUND_MODE, A3954_STATE_LENGTH,
    A3954_TWS_CONNECTED, A3954_WEARING_DETECTION, A3954SoundModeControls,
    A3957_GAMING_MODE_COMMAND, AUTO_POWER_OFF_COMMAND, AirPressure, AmbientNoiseCancelingMode,
    AmbientSoundModeCycle, BatteryLevels, Button, COMMON_BUTTON_ACTIONS,
    COMMON_BUTTON_ACTIONS_WITHOUT_SOUND_MODES, Capabilities, CaseFeatures, CaseLanguage,
    ChecksumKind, D1202_EQUALIZER_COMMAND, D1202_SINGLE_BUTTON_ACTIONS, DeviceState, DualButton,
    DualConnectionsPage, EQUALIZER_BANDS, EQUALIZER_COMMAND, EQUALIZER_WITH_DRC_COMMAND, EasyChat,
    EqualizerSetting, EqualizerWrite, ExtendedSoundModeSetting, FamilyButton, FirmwareVersion,
    GAMING_MODE_COMMAND, Gesture, ModelError, NoiseCancelingMode, STATE_COMMAND, SettingsSnapshot,
    SoundMode, SoundModeControls, SpatialAudioMode, SpatialAudioMusicMode, StereoEqualizer,
    TransparencyMode, WireRequests, a3004, a3005, a3027, a3028, a3031, a3033, a3035, a3040, a3062,
    a3116, a3909, a3926, a3930, a3931, a3933, a3936, a3944, a3945, a3947, a3948, a3949, a3951,
    a3952, a3953, a3954_auto_power_off, a3954_buttons, a3954_equalizer_channels,
    a3954_equalizer_write_body, a3954_limit_high_volume, a3954_spatial_audio,
    a3954_state_serial_is_recognized, a3955, a3957, a3959, a3968, battery_charging,
    battery_percent, d1202, d1301, decode_dual_connections_page, dual, dual_with_peers,
    equalizer_with_drc, host_device, optional_bool, registry, separate_identity,
};

/// A driver selected from a checked identity response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelDriver {
    /// Soundcore Q20i (A3004).
    A3004,
    /// Soundcore Q11i (A3005).
    A3005,
    /// Soundcore Life Q35 (A3027).
    A3027,
    /// Soundcore Q30 / Life Q30 (A3028).
    A3028,
    /// Soundcore Life Tune (A3029).
    A3029,
    /// Soundcore Life Tune Pro (A3030).
    A3030,
    /// Soundcore Vortex (A3031).
    A3031,
    /// Soundcore Life 2 Neo (A3033).
    A3033,
    /// Soundcore Space One (A3035).
    A3035,
    /// Soundcore Space Q45 (A3040).
    A3040,
    /// Soundcore Space One Pro.
    A3062,
    /// Soundcore Motion+ (A3116).
    A3116,
    /// Soundcore C30i (A3330).
    A3330,
    /// Soundcore AeroClip (A3388).
    A3388,
    /// Soundcore V20i (A3876).
    A3876,
    /// Soundcore Liberty 2 Pro.
    A3909,
    /// Soundcore Life Dot 2S.
    A3926,
    /// Soundcore Liberty 2 Pro+.
    A3930,
    /// Soundcore Life Dot 2 NC (A3931).
    A3931,
    /// Soundcore Life Note 3 (A3933).
    A3933,
    /// Soundcore Life A2 NC (A3935).
    A3935,
    /// Soundcore Life P3 (A3939).
    A3939,
    /// Soundcore Space A40.
    A3936,
    /// Soundcore Life P2 Mini.
    A3944,
    /// Soundcore Life Note 3S.
    A3945,
    /// Soundcore Liberty 4 NC.
    A3947,
    /// Soundcore A20i.
    A3948,
    /// Soundcore P20i, P25i and R50i.
    A3949,
    /// Soundcore Liberty Air 2 Pro.
    A3951,
    /// Soundcore Liberty 3 Pro.
    A3952,
    /// Soundcore Liberty 4.
    A3953,
    /// Soundcore Liberty 4 Pro.
    A3954,
    /// Soundcore P40i.
    A3955,
    /// Soundcore Liberty 5.
    A3957,
    /// Soundcore P30i.
    A3959,
    /// Soundcore Sport X20.
    A3968,
    /// Soundcore C50i (D1101).
    D1101,
    /// Soundcore P31i (D1202).
    D1202,
    /// Soundcore R60i NC (D1202C).
    D1202C,
    /// Soundcore Sleep A30 (D1301).
    D1301,
}

impl ModelDriver {
    /// Selects a driver from a validated identity response.
    pub fn identify(body: &[u8]) -> Result<Self, ModelError> {
        registry::identify_identity(body)
    }

    /// Returns the recorded connection metadata that selects this public code.
    ///
    /// Only the D1202 family needs it: both codes report the same state serial,
    /// so the recorded Soundcore RFCOMM service UUID is the discriminator.
    pub fn service_id(self) -> Option<[u8; 16]> {
        d1202::service_id(self)
    }

    /// Whether the model's state response reports whether the earbuds are
    /// connected to each other.
    ///
    /// Only a model that reports the status can gate an operation on it: a
    /// model without the status field cannot distinguish a confirmed connection
    /// from a missing one.
    pub const fn reports_tws_status(self) -> bool {
        matches!(self, Self::D1202 | Self::D1202C)
    }

    /// Operations implemented in the new session for this model.
    pub const fn capabilities(self) -> Capabilities {
        Capabilities {
            positioned_sound_mode_write: matches!(self, Self::A3954),
            ambient_sound_mode_write: matches!(
                self,
                Self::A3004
                    | Self::A3027
                    | Self::A3030
                    | Self::A3031
                    | Self::A3028
                    | Self::A3029
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3957
                    | Self::A3959
                    | Self::A3947
                    | Self::A3955
                    | Self::A3968
                    | Self::D1202
                    | Self::D1202C
            ),
            ambient_noise_canceling_mode_write: matches!(
                self,
                Self::A3027
                    | Self::A3030
                    | Self::A3031
                    | Self::A3028
                    | Self::A3029
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3939
            ),
            ambient_transparency_mode_write: matches!(
                self,
                Self::A3931 | Self::A3933 | Self::A3935 | Self::A3939
            ),
            equalizer_write: matches!(
                self,
                Self::A3004
                    | Self::A3005
                    | Self::A3027
                    | Self::A3030
                    | Self::A3031
                    | Self::A3028
                    | Self::A3029
                    | Self::A3033
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3116
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3909
                    | Self::A3926
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3944
                    | Self::A3945
                    | Self::A3948
                    | Self::A3949
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::A3959
                    | Self::A3947
                    | Self::A3955
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            gaming_mode_write: matches!(
                self,
                Self::A3876
                    | Self::A3933
                    | Self::A3936
                    | Self::A3939
                    | Self::A3945
                    | Self::A3947
                    | Self::A3949
                    | Self::A3957
                    | Self::A3959
            ),
            auto_power_off_write: matches!(
                self,
                Self::A3005
                    | Self::A3028
                    | Self::A3029
                    | Self::A3031
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3116
                    | Self::A3876
                    | Self::A3931
                    | Self::A3935
                    | Self::A3936
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::A3959
                    | Self::A3947
                    | Self::A3955
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            case_battery: matches!(
                self,
                Self::A3330
                    | Self::A3388
                    | Self::A3933
                    | Self::A3939
                    | Self::A3945
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
            ),
            volume_write: matches!(self, Self::A3116),
            voice_prompt_write: matches!(
                self,
                Self::A3035 | Self::A3040 | Self::A3062 | Self::A3116 | Self::A3876
            ),
            power_off: matches!(self, Self::A3116),
            button_configuration_write: matches!(
                self,
                Self::A3035
                    | Self::A3040
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3909
                    | Self::A3926
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3944
                    | Self::A3945
                    | Self::A3947
                    | Self::A3948
                    | Self::A3949
                    | Self::A3955
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
                    | Self::D1301
            ),
            buttons_enabled_write: matches!(
                self,
                Self::A3330 | Self::A3388 | Self::D1101 | Self::D1301
            ),
            // The A3330 registers a second button table for the buttons pressed
            // during a call, written with its own `04 87` command.
            call_button_configuration_write: matches!(self, Self::A3330),
            // The A3909 driver registers the per-button setting but not the
            // reset module.
            button_reset: matches!(
                self,
                Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3926
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3945
                    | Self::A3947
                    | Self::A3948
                    | Self::A3949
                    | Self::A3955
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::A3959
                    | Self::D1202
                    | Self::D1202C
                    | Self::D1301
            ),
            // Only the A3035/A3040 family and the A3062 report the single
            // double-press configuration byte; the other button models have
            // per-button state.
            button_double_press_write: matches!(self, Self::A3035 | Self::A3040 | Self::A3062),
            colorful_lights: matches!(self, Self::A3876),
            colorful_lights_write: matches!(self, Self::A3876),
            volume_balance: matches!(self, Self::A3876),
            volume_balance_write: matches!(self, Self::A3876),
            ambient_sound_mode_cycle_write: matches!(
                self,
                Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3933
                    | Self::A3936
                    | Self::A3939
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
            ),
            limit_high_volume_write: matches!(
                self,
                Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3947
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::D1202
                    | Self::D1202C
            ),
            wearing_detection_write: matches!(
                self,
                Self::A3027
                    | Self::A3030
                    | Self::A3033
                    | Self::A3933
                    | Self::A3939
                    | Self::A3945
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
            ),
            // The family's shared layout reports and writes the touch-tone flag.
            touch_tone_write: matches!(
                self,
                Self::A3031
                    | Self::A3330
                    | Self::A3388
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3936
                    | Self::A3939
                    | Self::A3944
                    | Self::A3945
                    | Self::A3947
                    | Self::A3948
                    | Self::A3949
                    | Self::A3951
                    | Self::A3952
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1202
                    | Self::D1202C
            ),
            dual_connections_write: matches!(
                self,
                Self::A3005
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3936
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            dual_connections_peer_read: matches!(
                self,
                Self::A3005
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3936
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            dual_connections_peer_forget: matches!(
                self,
                Self::A3005
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3936
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            // The legacy drivers that register the shared dual-connections
            // module (the donor models and the paired family) send 0B 81/0B 82
            // without waiting for a response. The session confirms the addressed
            // PeerId from a fresh complete list; models without the module keep
            // the typed rejection.
            dual_connections_peer_connect: matches!(
                self,
                Self::A3005
                    | Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3876
                    | Self::A3936
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::A3968
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            ldac_write: matches!(
                self,
                Self::A3035
                    | Self::A3040
                    | Self::A3062
                    | Self::A3936
                    | Self::A3951
                    | Self::A3952
                    | Self::A3953
                    | Self::A3954
                    | Self::A3957
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
            ),
            auto_play_pause_write: matches!(self, Self::A3035 | Self::A3947),
            battery_alert_write: matches!(self, Self::A3035),
            low_battery_prompt_write: matches!(
                self,
                Self::A3040
                    | Self::A3062
                    | Self::A3330
                    | Self::A3388
                    | Self::A3947
                    | Self::A3953
                    | Self::A3954
                    | Self::A3955
                    | Self::A3957
                    | Self::A3959
                    | Self::D1101
                    | Self::D1202
                    | Self::D1202C
                    | Self::D1301
            ),
            wearing_tone_write: matches!(
                self,
                Self::A3947 | Self::A3952 | Self::A3953 | Self::A3957
            ),
            ambient_sound_prompt_write: matches!(self, Self::A3953),
            // The A3062 registers its own Dolby Audio and side tone flags.
            dolby_audio_write: matches!(self, Self::A3062),
            side_tone_write: matches!(self, Self::A3062),
            // The session can confirm writes of the spatial-audio controls.
            spatial_audio_write: matches!(
                self,
                Self::A3953 | Self::A3954 | Self::D1202 | Self::D1202C
            ),
            // The session can confirm writes of the spatial-audio content profile.
            spatial_audio_content_write: matches!(self, Self::A3953 | Self::A3954),
            // The session can confirm a playback-mode change: the A3953/A3954
            // through their content profile, the D1202 family through the same
            // control frame that enables the effect.
            spatial_audio_mode_write: matches!(
                self,
                Self::A3953 | Self::A3954 | Self::D1202 | Self::D1202C
            ),
            // The session can confirm writes of the A3954 case toggles.
            case_features_write: matches!(self, Self::A3954),
            // The A3947, A3954 and A3957 report the flag; the A3947 and A3957 use
            // the same 10 86 opcode while the A3954 uses 10 9A.
            sound_leak_compensation_write: matches!(self, Self::A3947 | Self::A3954 | Self::A3957),
            // The A3947 and A3959 report the top-level flag and the A3968 the
            // shared flag in its settings snapshot; all three use the same
            // legacy `02 86` command.
            surround_sound_write: matches!(self, Self::A3947 | Self::A3959 | Self::A3968),
            // Only the Liberty 4 NC registers the legacy touch-lock flag.
            touch_lock_write: matches!(self, Self::A3947),
            // The session can confirm writes of the A3954 case language.
            case_language_write: matches!(self, Self::A3954),
            // The session can confirm the A3954 Easy Chat fields from the state.
            easy_chat_write: matches!(self, Self::A3954),
            // The session can confirm writes of the earbud press sensitivity.
            press_sensitivity_write: matches!(self, Self::A3953),
            // The session can accept writes of a value the state does not report.
            immersive_experience_write: matches!(self, Self::A3955),
            // The session can confirm writes of the extended sound-mode sub-modes.
            extended_sound_mode_write: matches!(
                self,
                Self::A3936
                    | Self::A3947
                    | Self::A3952
                    | Self::A3953
                    | Self::A3955
                    | Self::A3957
                    | Self::A3968
            ),
            // The session can confirm the P40i ear-canal ANC write from the state.
            anc_personalized_to_ear_canal_write: matches!(self, Self::A3955),
            // The state reports a per-button enabled flag before the action byte.
            button_enabled_flags: matches!(self, Self::A3947),
            listening_mode_write: matches!(self, Self::D1301),
            default_listening_mode_write: matches!(self, Self::D1301),
            noise_canceling_write: matches!(self, Self::D1301),
            post_sleep_audio_write: matches!(self, Self::D1301),
            auto_switch_once_asleep_write: matches!(self, Self::D1301),
            // The legacy flag registration sends these prompt writes without
            // waiting for a response and confirms them from the bulk state.
            listening_mode_prompt_write: matches!(self, Self::D1301),
            noise_canceling_prompt_write: matches!(self, Self::D1301),
            incoming_calls_during_bluetooth_mode_write: matches!(self, Self::D1301),
            auto_power_off_prompt_write: matches!(self, Self::D1301),
            auto_stop_timer: matches!(self, Self::D1301),
            alarms: matches!(self, Self::D1301),
        }
    }

    /// Whether the legacy high-volume limiter handler accepts this decibel limit.
    ///
    /// The handler only accepts multiples of five inside 75..=100; the models
    /// that register the limiter share the rule.
    pub const fn high_volume_limit_is_writable(self, db_limit: u8) -> bool {
        self.capabilities().limit_high_volume_write
            && db_limit >= 75
            && db_limit <= 100
            && db_limit.is_multiple_of(5)
    }

    /// Whether the model's state stores the named extended sound-mode field.
    pub const fn supports_extended_sound_mode(self, setting: ExtendedSoundModeSetting) -> bool {
        match self {
            Self::A3947 => matches!(
                setting,
                ExtendedSoundModeSetting::Transparency(_)
                    | ExtendedSoundModeSetting::NoiseCanceling(
                        NoiseCancelingMode::Manual
                            | NoiseCancelingMode::Adaptive
                            | NoiseCancelingMode::Transportation,
                    )
                    | ExtendedSoundModeSetting::ManualNoiseCanceling(_)
                    | ExtendedSoundModeSetting::Transportation(_)
                    | ExtendedSoundModeSetting::WindNoiseSuppression(_)
                    | ExtendedSoundModeSetting::EnvironmentDetection(_)
            ),
            Self::A3955 => matches!(
                setting,
                ExtendedSoundModeSetting::Transparency(_)
                    | ExtendedSoundModeSetting::NoiseCanceling(
                        NoiseCancelingMode::Manual
                            | NoiseCancelingMode::Adaptive
                            | NoiseCancelingMode::MultiScene,
                    )
                    | ExtendedSoundModeSetting::ManualNoiseCanceling(_)
                    | ExtendedSoundModeSetting::MultiScene(_)
                    | ExtendedSoundModeSetting::WindNoiseSuppression(_)
            ),
            // The A3953 legacy registration exposes only the wind-noise
            // suppression toggle out of its six-byte sound-mode block; the
            // other sub-modes are preserved on write but were never selectable.
            Self::A3953 => {
                matches!(setting, ExtendedSoundModeSetting::WindNoiseSuppression(_))
            }
            Self::A3957 => a3957::supports_submode(setting),
            // The shared six-byte block of the A3936, A3952 and A3968 offers the
            // transparency and noise-canceling sub-modes, the named manual
            // strength (weak/moderate/strong) and the wind-suppression flag.
            Self::A3936 | Self::A3952 | Self::A3968 => matches!(
                setting,
                ExtendedSoundModeSetting::Transparency(_)
                    | ExtendedSoundModeSetting::NoiseCanceling(
                        NoiseCancelingMode::Manual | NoiseCancelingMode::Adaptive
                    )
                    | ExtendedSoundModeSetting::ManualNoiseCanceling(1..=3)
                    | ExtendedSoundModeSetting::WindNoiseSuppression(_)
            ),
            _ => false,
        }
    }

    /// Whether the model's state carries the packed sound-mode block.
    ///
    /// The A3035, A3040 and A3062 pack the manual and adaptive noise-canceling
    /// levels, the sub-mode bytes and the wind-suppression flag into the write
    /// body of their ambient sound mode.
    pub const fn has_packed_sound_modes(self) -> bool {
        matches!(self, Self::A3035 | Self::A3040 | Self::A3062)
    }

    /// Whether the model's state carries a managed sound-mode block.
    ///
    /// The packed families and the D1202 family report sub-modes as bytes with
    /// a typed write of their own; the other families either keep the block
    /// private without a command or publish a more specific layout.
    pub const fn has_managed_sound_modes(self) -> bool {
        self.has_packed_sound_modes() || matches!(self, Self::D1202 | Self::D1202C)
    }

    /// Returns the stable model code.
    pub const fn code(self) -> &'static str {
        match self {
            Self::A3004 => "A3004",
            Self::A3005 => "A3005",
            Self::A3027 => "A3027",
            Self::A3028 => "A3028",
            Self::A3029 => "A3029",
            Self::A3030 => "A3030",
            Self::A3031 => "A3031",
            Self::A3033 => "A3033",
            Self::A3035 => "A3035",
            Self::A3040 => "A3040",
            Self::A3062 => "A3062",
            Self::A3116 => "A3116",
            Self::A3330 => "A3330",
            Self::A3388 => "A3388",
            Self::A3876 => "A3876",
            Self::A3909 => "A3909",
            Self::A3926 => "A3926",
            Self::A3930 => "A3930",
            Self::A3931 => "A3931",
            Self::A3933 => "A3933",
            Self::A3935 => "A3935",
            Self::A3939 => "A3939",
            Self::A3936 => "A3936",
            Self::A3944 => "A3944",
            Self::A3945 => "A3945",
            Self::A3947 => "A3947",
            Self::A3948 => "A3948",
            Self::A3949 => "A3949",
            Self::A3951 => "A3951",
            Self::A3952 => "A3952",
            Self::A3953 => "A3953",
            Self::A3954 => "A3954",
            Self::A3955 => "A3955",
            Self::A3957 => "A3957",
            Self::A3959 => "A3959",
            Self::A3968 => "A3968",
            Self::D1101 => "D1101",
            Self::D1202 => "D1202",
            Self::D1202C => "D1202C",
            Self::D1301 => "D1301",
        }
    }

    /// The framing this model uses on the wire.
    ///
    /// The A3116 speaker sends and receives frames without the trailing
    /// additive checksum the other measured models use.
    pub const fn framing(self) -> ChecksumKind {
        match self {
            Self::A3116 => ChecksumKind::None,
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3947
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3955
            | Self::A3957
            | Self::A3959
            | Self::A3968
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => ChecksumKind::Suffix,
        }
    }

    /// Whether the model reads its firmware and serial through a separate
    /// `01 05` identity response instead of its state body.
    pub const fn has_separate_identity(self) -> bool {
        matches!(
            self,
            Self::A3031
                | Self::A3909
                | Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3935
                | Self::A3951
        )
    }

    /// Whether the model reports its LDAC flag with a separate `01 7F` request.
    pub const fn reads_ldac_state(self) -> bool {
        matches!(self, Self::A3930 | Self::A3951)
    }

    /// Whether the model uses one of the paired state layouts of
    /// [`dual_with_peers`].
    pub const fn has_paired_layout(self) -> bool {
        matches!(self, Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101)
    }

    /// The noise-canceling sub-modes the legacy driver registers for the shared
    /// four-byte ambient block.
    ///
    /// The build order is the legacy `AvailableSoundModes` table, not the wire
    /// order: `Transport` (0), `Indoor` (2) and `Outdoor` (1).
    pub const fn ambient_noise_canceling_modes(self) -> &'static [AmbientNoiseCancelingMode] {
        match self {
            Self::A3027 | Self::A3030 => a3027::AMBIENT_NOISE_CANCELING_MODES,
            Self::A3028 | Self::A3029 => a3028::AMBIENT_NOISE_CANCELING_MODES,
            Self::A3031 => a3031::AMBIENT_NOISE_CANCELING_MODES,
            Self::A3931 | Self::A3935 => a3931::AMBIENT_NOISE_CANCELING_MODES,
            Self::A3933 | Self::A3939 => a3933::AMBIENT_NOISE_CANCELING_MODES,
            _ => &[],
        }
    }

    /// Whether the legacy driver offers the given noise-canceling sub-mode.
    ///
    /// The parser accepts the fourth wire value (`Custom`) as a state value, but
    /// none of the models in this family registers it as a selectable setting.
    pub fn supports_ambient_noise_canceling_mode(self, mode: AmbientNoiseCancelingMode) -> bool {
        self.ambient_noise_canceling_modes().contains(&mode)
    }

    /// The transparency sub-modes the legacy driver registers for the shared
    /// four-byte ambient block.
    ///
    /// Only the A3931/A3935 and A3933/A3939 drivers register transparency
    /// sub-modes; the A3027, A3028, A3030 and A3031 drivers keep the legacy
    /// `transparency_modes` table empty, so a transparency selection is a typed
    /// refusal for them.
    pub const fn ambient_transparency_modes(self) -> &'static [TransparencyMode] {
        match self {
            Self::A3931 | Self::A3935 => a3931::AMBIENT_TRANSPARENCY_MODES,
            Self::A3933 | Self::A3939 => a3933::AMBIENT_TRANSPARENCY_MODES,
            _ => &[],
        }
    }

    /// Whether the legacy driver offers the given transparency sub-mode.
    pub fn supports_ambient_transparency_mode(self, mode: TransparencyMode) -> bool {
        self.ambient_transparency_modes().contains(&mode)
    }

    /// The shared six-byte sound-mode layout of a dual-battery model, if the
    /// model decodes one.
    pub const fn dual_sound_mode_layout(self) -> Option<&'static dual::DualLayout> {
        match self {
            Self::A3936 => Some(&a3936::LAYOUT),
            Self::A3952 => Some(&a3952::LAYOUT),
            Self::A3968 => Some(&a3968::LAYOUT),
            _ => None,
        }
    }

    /// Whether the model reports the six-byte dual-battery sound-mode block.
    pub const fn is_dual_sound_mode_layout(self) -> bool {
        matches!(self, Self::A3936 | Self::A3952 | Self::A3968)
    }

    /// Whether the model can select the given ambient sound mode.
    pub const fn supports_ambient_mode(self, mode: SoundMode) -> bool {
        match self {
            Self::A3004
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3952
            | Self::A3953
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1202
            | Self::D1202C => !matches!(mode, SoundMode::AirplaneMode),
            Self::A3930 => a3930::supports_ambient_mode(mode),
            Self::A3951 => a3951::supports_ambient_mode(mode),
            Self::A3005
            | Self::A3033
            | Self::A3116
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3954
            | Self::D1101
            | Self::D1301 => false,
        }
    }

    /// Returns the request and reply command for the initial state.
    pub const fn state_command(self) -> [u8; 2] {
        STATE_COMMAND
    }

    /// Number of equalizer bands carried in the model's curve.
    pub const fn equalizer_bands(self) -> usize {
        match self {
            Self::A3004 | Self::A3005 => equalizer_with_drc::BAND_COUNT,
            Self::A3027 | Self::A3030 | Self::A3031 => a3028::EQUALIZER_BAND_COUNT,
            Self::A3028 | Self::A3029 | Self::A3033 => a3028::EQUALIZER_BAND_COUNT,
            Self::D1202 | Self::D1202C => EQUALIZER_BANDS,
            Self::A3035 => a3035::EQUALIZER_BAND_COUNT,
            Self::A3040 => a3040::EQUALIZER_BAND_COUNT,
            Self::A3116 => a3116::EQUALIZER_BAND_COUNT,
            Self::A3909 | Self::A3926 | Self::A3930 | Self::A3951 => {
                separate_identity::EQUALIZER_BAND_COUNT
            }
            Self::A3931 | Self::A3935 => a3931::EQUALIZER_BAND_COUNT,
            Self::A3953 | Self::A3957 => a3953::VISIBLE_EQUALIZER_BANDS,
            Self::A3062
            | Self::A3947
            | Self::A3955
            | Self::A3933
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3952
            | Self::A3954
            | Self::A3959
            | Self::A3968
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::D1101
            | Self::D1301 => EQUALIZER_BANDS,
        }
    }

    /// The wire command for the model's equalizer write.
    ///
    /// The separate-identity family picks between the hear-id and no-hear-id
    /// commands from the state's age range; its resolved write carries the
    /// command it selected.
    pub const fn equalizer_command(self) -> [u8; 2] {
        match self {
            Self::A3004 | Self::A3005 => EQUALIZER_WITH_DRC_COMMAND,
            Self::A3027 | Self::A3030 | Self::A3031 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3028 | Self::A3029 | Self::A3033 | Self::A3945 => a3028::A3028_EQUALIZER_COMMAND,
            Self::A3944 | Self::A3948 | Self::A3959 => EQUALIZER_WITH_DRC_COMMAND,
            Self::A3116 => A3116_EQUALIZER_BANDS_COMMAND,
            Self::A3909 => a3909::A3909_EQUALIZER_COMMAND,
            Self::A3931 | Self::A3935 => a3931::EQUALIZER_COMMAND,
            Self::A3933 | Self::A3939 => a3933::EQUALIZER_COMMAND,
            Self::A3330 | Self::A3388 | Self::A3876 => [0x02, 0x83],
            Self::D1101 => [0x02, 0x81],
            Self::D1202 | Self::D1202C => D1202_EQUALIZER_COMMAND,
            Self::A3949 => a3949::EQUALIZER_COMMAND,
            Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3926
            | Self::A3930
            | Self::A3936
            | Self::A3951
            | Self::A3952
            | Self::A3968
            | Self::A3947
            | Self::A3955
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::D1301 => EQUALIZER_COMMAND,
        }
    }

    /// The wire command for the model's gaming-mode write.
    pub const fn gaming_mode_command(self) -> [u8; 2] {
        match self {
            Self::A3947 => A3947_GAMING_MODE_COMMAND,
            Self::A3957 => A3957_GAMING_MODE_COMMAND,
            _ => GAMING_MODE_COMMAND,
        }
    }

    /// Number of equalizer channels the model's write format carries.
    ///
    /// Every channel of a stereo format receives the requested curve, so a
    /// confirmation must compare them separately.
    pub const fn equalizer_write_channels(self) -> usize {
        match self {
            Self::A3947
            | Self::A3953
            | Self::A3954
            | Self::A3955
            | Self::A3957
            | Self::D1202
            | Self::D1202C => 2,
            Self::A3028 | Self::A3029 | Self::A3031 | Self::A3062 => 1,
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3116
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::A3952
            | Self::A3959
            | Self::A3968
            | Self::D1101
            | Self::D1301 => 1,
        }
    }

    /// The wire command for the model's auto power off write.
    pub const fn auto_power_off_command(self) -> [u8; 2] {
        match self {
            Self::A3116 => A3116_AUTO_POWER_OFF_COMMAND,
            Self::A3909 | Self::A3926 | Self::A3930 | Self::A3931 | Self::A3935 | Self::A3951 => {
                AUTO_POWER_OFF_COMMAND
            }
            Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3028
            | Self::A3029
            | Self::A3031
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3033
            | Self::A3004
            | Self::A3933
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => AUTO_POWER_OFF_COMMAND,
        }
    }

    /// Number of entries in the model's auto power off duration table.
    ///
    /// The A3028 family table is the half-hour table shared by the models that
    /// report the extra field pair; the A3116 and A3959 keep their own tables.
    pub const fn auto_power_off_duration_count(self) -> u8 {
        match self {
            Self::A3116 => a3116::AUTO_POWER_OFF_DURATION_COUNT,
            Self::D1202 | Self::D1202C => d1202::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3959 => a3959::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3931 | Self::A3935 => a3931::AUTO_POWER_OFF_DURATION_COUNT,
            Self::A3004
            | Self::A3027
            | Self::A3030
            | Self::A3033
            | Self::A3330
            | Self::A3388
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3933
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::D1301 => 0,
            Self::A3005
            | Self::A3028
            | Self::A3029
            | Self::A3031
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3876
            | Self::A3936
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101 => a3028::AUTO_POWER_OFF_DURATION_COUNT,
        }
    }

    /// Whether the shared curve fits this model's wire and write format.
    pub fn equalizer_is_writable(self, setting: EqualizerSetting) -> bool {
        if !self.capabilities().equalizer_write {
            return false;
        }
        if self == Self::A3909 {
            return a3909::equalizer_is_writable(setting);
        }
        setting.is_writable()
            && setting.volume_adjustments[self.equalizer_bands()..]
                .iter()
                .all(|gain| *gain == 0)
            && match self {
                Self::A3116 => a3116::equalizer_is_writable(setting),
                Self::A3004
                | Self::A3005
                | Self::A3027
                | Self::A3030
                | Self::A3031
                | Self::A3028
                | Self::A3029
                | Self::A3033
                | Self::A3035
                | Self::A3040
                | Self::A3062
                | Self::A3330
                | Self::A3388
                | Self::A3876
                | Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3933
                | Self::A3935
                | Self::A3936
                | Self::A3939
                | Self::A3944
                | Self::A3945
                | Self::A3948
                | Self::A3951
                | Self::A3952
                | Self::A3953
                | Self::A3957
                | Self::A3954
                | Self::A3959
                | Self::A3947
                | Self::A3955
                | Self::A3968
                | Self::D1101 => true,
                // The A3909 preset check returns above. The A3949 has no custom
                // preset in its legacy registration, so only the preset-table
                // curves are writable.
                Self::A3909 => true,
                Self::A3949 => a3949::is_legacy_preset(setting),
                Self::D1202 | Self::D1202C => true,
                Self::D1301 => false,
            }
    }

    /// Whether the requested volume is inside this model's range.
    pub const fn volume_is_writable(self, volume: u8) -> bool {
        matches!(self, Self::A3116) && volume <= a3116::VOLUME_MAX
    }

    /// The wire requests for the model's equalizer write.
    ///
    /// Most models send one frame. The A3116 sends the preset and the band
    /// block as two commands when both change.
    pub fn equalizer_write_requests(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<WireRequests, ModelError> {
        if !self.equalizer_is_writable(setting) {
            return Err(ModelError::InvalidEqualizerWrite);
        }
        match self {
            Self::A3116 => a3116::equalizer_write_requests(setting, state),
            _ => Ok(vec![self.equalizer_write(setting, state)?.into_parts()]),
        }
    }

    /// Whether the state reports one curve per earbud for the equalizer.
    pub const fn equalizer_reports_both_channels(self) -> bool {
        matches!(
            self,
            Self::A3876
                | Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3933
                | Self::A3935
                | Self::A3936
                | Self::A3939
                | Self::A3945
                | Self::A3951
                | Self::A3031
                | Self::A3952
                | Self::A3953
                | Self::A3954
                | Self::A3957
                | Self::A3968
        )
    }

    /// Whether the model writes and confirms two equalizer channels.
    ///
    /// A mono model writes one eight-band block. A stereo model writes the same
    /// curve to both channels, so a read-back must report both to confirm the
    /// write and a mismatch reports both channels.
    pub const fn equalizer_is_stereo(self) -> bool {
        matches!(
            self,
            Self::A3031 | Self::A3947 | Self::A3953 | Self::A3954 | Self::A3955 | Self::A3957
        )
    }

    /// Whether the legacy equalizer module gates writes on the TWS status.
    ///
    /// The shared family registration of the dual-state models and the
    /// separate-identity earbuds refuse equalizer writes while the earbuds are
    /// not connected to each other.
    pub const fn equalizer_requires_connected_earbuds(self) -> bool {
        matches!(
            self,
            Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3933
                | Self::A3935
                | Self::A3939
                | Self::A3944
                | Self::A3945
                | Self::A3947
                | Self::A3948
                | Self::A3949
                | Self::A3031
                | Self::A3951
                | Self::A3953
                | Self::A3954
                | Self::A3955
                | Self::A3957
                | Self::A3959
        )
    }

    /// Whether a matching acknowledgement is the only evidence for a write.
    ///
    /// A3909 reports the custom preset id without the requested band gains.
    pub fn equalizer_write_is_ack_only(self, setting: EqualizerSetting) -> bool {
        self == Self::A3909 && setting.preset_id == a3909::CUSTOM_PRESET_ID
    }

    /// The curve a fresh state must report on each equalizer channel.
    ///
    /// A model whose write carries two channels expects the same requested
    /// curve on both; a single-channel model leaves the second channel absent.
    pub fn equalizer_expected_channels(
        self,
        setting: EqualizerSetting,
    ) -> [Option<EqualizerSetting>; 2] {
        if !self.capabilities().equalizer_write {
            return [None; 2];
        }
        // The A3388 and D1101 legacy state models repeat the one measured curve
        // for the second channel, so a read-back reports it there; the repeated
        // value is not a second measurement but it is the value the state shows.
        if self == Self::A3909
            || self.equalizer_reports_both_channels()
            || matches!(
                self,
                Self::A3388 | Self::A3947 | Self::A3954 | Self::A3955 | Self::D1101
            )
            || matches!(self, Self::D1202 | Self::D1202C)
        {
            [Some(setting), Some(setting)]
        } else {
            [Some(setting), None]
        }
    }

    /// The equalizer channels a fresh read-back must report after writing
    /// `setting`.
    ///
    /// The A3945 registration writes the curve into two channels and reports
    /// both separately. The A3944, A3948 and A3959 layouts report one curve that
    /// the driver writes once. Every other driver confirms through the single
    /// decoded curve.
    pub fn equalizer_expected_state(self, setting: EqualizerSetting) -> StereoEqualizer {
        match self {
            // The family writes the requested curve into both channel blocks.
            Self::D1202 | Self::D1202C => StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            },
            Self::A3931 | Self::A3933 | Self::A3935 | Self::A3939 | Self::A3945 => {
                StereoEqualizer {
                    left: Some(setting),
                    right: Some(setting),
                }
            }
            Self::A3944 | Self::A3948 | Self::A3959 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            Self::A3031 => StereoEqualizer {
                left: Some(setting),
                right: Some(setting),
            },
            // The Liberty state may report one channel as the absent marker
            // before the first write, so only the first channel is required for
            // admission; the fresh read-back confirms both written channels.
            // The measured capture may report the second channel as the
            // absent marker before the first write, so only the first channel
            // is required for admission; the fresh read-back confirms both
            // written channels.
            Self::A3953 | Self::A3954 | Self::A3957 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            Self::A3027 | Self::A3030 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            // The A3949 reports one measured curve that the driver writes once.
            Self::A3949 => StereoEqualizer {
                left: Some(setting),
                right: None,
            },
            // The paired layouts confirm the measured channel only; a layout
            // that measures the second channel separately confirms both.
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => StereoEqualizer {
                left: Some(setting),
                right: dual_with_peers::layout(self)
                    .is_some_and(|layout| layout.equalizer_right_bands.is_some())
                    .then_some(setting),
            },
            _ => StereoEqualizer {
                left: None,
                right: None,
            },
        }
    }

    /// Whether the state reports the button, so a write can be confirmed.
    pub const fn button_supported(self, button: FamilyButton) -> bool {
        match self {
            // The A3954 reports the full measured layout, including the two
            // slide gestures of each earbud.
            Self::A3954 => true,
            // Liberty 4 exposes single, double and triple press only. Its
            // long-press bytes are present but are not configurable.
            Self::A3953 => button.index() < 6,
            // Liberty 5 reports all eight press gestures and no slide gestures.
            Self::A3957 => button.index() < 8,
            // The D1202 family registers the eight press gestures and no slide
            // gestures.
            Self::D1202 | Self::D1202C => button.index() < 8,
            Self::A3944 | Self::A3945 | Self::A3948 => matches!(
                button,
                FamilyButton::LeftSinglePress
                    | FamilyButton::RightSinglePress
                    | FamilyButton::LeftDoublePress
                    | FamilyButton::RightDoublePress
                    | FamilyButton::LeftLongPress
                    | FamilyButton::RightLongPress
            ),
            Self::A3947 | Self::A3955 | Self::A3959 => true,
            // The D1301 registration configures double and triple presses; it
            // has no single or long press entries.
            Self::D1301 => matches!(
                button,
                FamilyButton::LeftDoublePress
                    | FamilyButton::RightDoublePress
                    | FamilyButton::LeftTriplePress
                    | FamilyButton::RightTriplePress
            ),
            _ => false,
        }
    }

    /// The wire button id of this press kind for a model that writes buttons.
    pub const fn button_wire_id(self, button: FamilyButton) -> Option<u8> {
        if !self.button_supported(button) {
            return None;
        }
        match button {
            FamilyButton::LeftDoublePress | FamilyButton::RightDoublePress => Some(0),
            FamilyButton::LeftLongPress | FamilyButton::RightLongPress => Some(1),
            FamilyButton::LeftSinglePress | FamilyButton::RightSinglePress => Some(2),
            FamilyButton::LeftTriplePress | FamilyButton::RightTriplePress => Some(5),
            FamilyButton::LeftSlideUp | FamilyButton::RightSlideUp => Some(6),
            FamilyButton::LeftSlideDown | FamilyButton::RightSlideDown => Some(7),
        }
    }

    /// The action ids the model's legacy registration offers for this button.
    ///
    /// The A3944, A3945 and A3948 register
    /// `COMMON_ACTIONS_WITHOUT_SOUND_MODES`; the A3959 registers
    /// `COMMON_ACTIONS`, which also offers the ambient mode.
    pub fn family_button_actions(self, button: FamilyButton) -> Option<&'static [u8]> {
        if !self.button_supported(button) {
            return None;
        }
        match self {
            Self::A3954 => match button {
                FamilyButton::LeftSlideUp | FamilyButton::RightSlideUp => {
                    Some(A3954_SLIDE_UP_ACTIONS)
                }
                FamilyButton::LeftSlideDown | FamilyButton::RightSlideDown => {
                    Some(A3954_SLIDE_DOWN_ACTIONS)
                }
                _ => Some(A3954_BUTTON_ACTIONS),
            },
            Self::A3947 | Self::A3953 | Self::A3955 | Self::A3957 => {
                Some(&COMMON_BUTTON_ACTIONS[..])
            }
            // The D1202 registration offers the minimal table for single presses
            // and the shared table for the other gestures.
            Self::D1202 | Self::D1202C => match button {
                FamilyButton::LeftSinglePress | FamilyButton::RightSinglePress => {
                    Some(&D1202_SINGLE_BUTTON_ACTIONS[..])
                }
                _ => Some(&COMMON_BUTTON_ACTIONS[..]),
            },
            Self::A3959 => Some(&[0, 1, 2, 3, 4, 5, 6]),
            Self::A3944 | Self::A3945 | Self::A3948 => Some(&[0, 1, 2, 3, 5, 6]),
            // The D1301 registration has its own table without the ambient
            // sound mode or the voice-assistant action.
            Self::D1301 => Some(&d1301::BUTTON_ACTION_IDS[..]),
            _ => None,
        }
    }

    /// Whether the legacy registration derives availability from the action
    /// nibble instead of trusting the reported enabled flag.
    pub const fn family_button_ignores_enabled_flag(self) -> bool {
        // The D1301 registration has no enabled byte (`EnabledFlagKind::None`);
        // a disabled button is encoded as the sentinel action, like A3953/A3954.
        // The D1202 family registers the shared button module with
        // `EnabledFlagKind::None` too, so its disabled state is the sentinel.
        matches!(
            self,
            Self::A3953 | Self::A3954 | Self::D1202 | Self::D1202C | Self::D1301
        )
    }

    /// The legacy action ids the model's button registration offers.
    ///
    /// The A3909 has its own table without the ambient-sound-mode action, the
    /// A3930 registers the shared table without sound modes, and the A3926 and
    /// A3951 register `COMMON_ACTIONS`.
    pub fn button_actions(self) -> Option<&'static [u8]> {
        match self {
            Self::A3909 => Some(&A3909_BUTTON_ACTIONS[..]),
            Self::A3926 | Self::A3951 => Some(&COMMON_BUTTON_ACTIONS[..]),
            Self::A3931 | Self::A3933 | Self::A3935 | Self::A3939 => {
                Some(&COMMON_BUTTON_ACTIONS[..])
            }
            Self::A3930 => Some(&COMMON_BUTTON_ACTIONS_WITHOUT_SOUND_MODES[..]),
            // The A3949 legacy registration offers `COMMON_ACTIONS_WITHOUT_SOUND_MODES`
            // for every one of its six gestures.
            Self::A3949 => Some(&a3949::ACTION_IDS[..]),
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3116
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3936
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => None,
        }
    }

    /// Whether the model's legacy button table offers an action id.
    pub fn button_action_supported(self, action: u8) -> bool {
        self.capabilities().button_configuration_write
            && self
                .button_actions()
                .is_some_and(|actions| actions.contains(&action))
    }

    /// Whether the paired layer's legacy table offers an action for one gesture.
    ///
    /// The A3330 and A3388 share `COMMON_ACTIONS_WITHOUT_SOUND_MODES` for every
    /// gesture, the A3876 offers `BUTTON_ACTIONS` for double, triple and long
    /// presses and `COMMON_ACTIONS_MINIMAL` for single presses, and the D1101
    /// offers `MULTI_PRESS_ACTIONS` for double and triple presses and
    /// `LONG_PRESS_ACTIONS` for long presses.
    pub fn paired_button_action_supported(
        self,
        button: Button,
        gesture: Gesture,
        action: u8,
    ) -> bool {
        self.capabilities().button_configuration_write
            && dual_with_peers::button_table_action_supported(self, button, gesture, action)
    }

    /// Whether the model registers the call-button table entry of one gesture.
    ///
    /// The A3330 legacy driver registers a second action table for the buttons
    /// pressed during a call: double and long presses of each side, written with
    /// the separate `04 87` command.
    pub fn call_button_supported(self, button: Button, gesture: Gesture) -> bool {
        self.capabilities().call_button_configuration_write
            && dual_with_peers::call_button_table_entry_supported(self, button, gesture)
    }

    /// Whether the call-button table offers an action id for one gesture.
    pub fn call_button_action_supported(
        self,
        button: Button,
        gesture: Gesture,
        action: u8,
    ) -> bool {
        self.call_button_supported(button, gesture)
            && dual_with_peers::call_button_table_action_supported(self, button, gesture, action)
    }

    /// Whether the model's legacy registration carries this press gesture.
    ///
    /// The A3909 button setting lists only the double and long presses.
    pub const fn button_gesture_supported(self, gesture: Gesture) -> bool {
        match self {
            Self::A3909 => matches!(gesture, Gesture::Double | Gesture::Long),
            Self::A3926 | Self::A3930 | Self::A3951 => true,
            Self::A3931 | Self::A3933 | Self::A3935 | Self::A3939 => true,
            // The A3949 registration configures single, double and long presses.
            Self::A3949 => matches!(gesture, Gesture::Single | Gesture::Double | Gesture::Long),
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3116
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3936
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101
            | Self::D1202
            | Self::D1202C
            | Self::D1301 => false,
        }
    }

    /// Whether the action byte of this press gesture packs both TWS halves.
    ///
    /// The six-entry registrations parse the double and long presses with
    /// `ActionKind::TwsLowBits`; their single presses and every A3909 entry
    /// carry one action id. The A3949 state packs both halves for every one of
    /// its six gestures.
    pub const fn button_packs_action_halves(self, gesture: Gesture) -> bool {
        matches!(self, Self::A3949)
            || (matches!(
                self,
                Self::A3926
                    | Self::A3930
                    | Self::A3931
                    | Self::A3933
                    | Self::A3935
                    | Self::A3939
                    | Self::A3951
            ) && matches!(gesture, Gesture::Double | Gesture::Long))
    }

    /// Whether the model's button entries carry an enabled flag byte.
    ///
    /// The A3909 registration uses `EnabledFlagKind::None`: its disabled button
    /// is encoded as the sentinel action and a single `04 81` re-enables it.
    pub const fn button_reports_enabled_flag(self) -> bool {
        matches!(
            self,
            Self::A3926
                | Self::A3930
                | Self::A3931
                | Self::A3933
                | Self::A3935
                | Self::A3939
                | Self::A3951
        )
    }

    /// The action ids the legacy registration offers for one dual-battery button.
    ///
    /// A3936 and A3968 expose only the documented minimal set on the single
    /// press; A3952 offers the common set on every press kind.
    pub fn dual_button_actions(self, button: DualButton) -> &'static [u8] {
        const MINIMAL: [u8; 5] = [0, 1, 2, 3, 6];
        const COMMON: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
        const WITH_GAME_MODE: [u8; 8] = [0, 1, 2, 3, 4, 5, 6, 9];
        match self {
            Self::A3936 => {
                if button.is_single_press() {
                    &MINIMAL
                } else {
                    &WITH_GAME_MODE
                }
            }
            Self::A3952 => &COMMON,
            Self::A3968 => {
                if button.is_single_press() {
                    &MINIMAL
                } else {
                    &COMMON
                }
            }
            _ => &[],
        }
    }

    /// Whether the legacy registration offers an action for one dual-battery
    /// button.
    pub fn dual_button_action_supported(self, button: DualButton, action: u8) -> bool {
        self.capabilities().button_configuration_write
            && self.dual_button_actions(button).contains(&action)
    }

    /// Whether a button change also needs the separate enabled-flag command.
    ///
    /// A3936 and A3952 report a per-button enabled byte, so a disabled button
    /// needs the `04 83` write in addition to the `04 81` action write.
    pub const fn button_enabled_flags(self) -> bool {
        matches!(self, Self::A3936 | Self::A3952 | Self::A3947)
    }

    /// The playback modes the model's spatial-audio setting accepts.
    pub const fn spatial_audio_modes(self) -> &'static [SpatialAudioMode] {
        const LIBERTY: [SpatialAudioMode; 2] = [SpatialAudioMode::Music, SpatialAudioMode::Movie];
        const LIBERTY_PRO: [SpatialAudioMode; 4] = [
            SpatialAudioMode::Music,
            SpatialAudioMode::Podcast,
            SpatialAudioMode::Movie,
            SpatialAudioMode::Gaming,
        ];
        const D1202: [SpatialAudioMode; 3] = [
            SpatialAudioMode::Music,
            SpatialAudioMode::Movie,
            SpatialAudioMode::Gaming,
        ];
        match self {
            Self::A3953 => &LIBERTY,
            Self::A3954 => &LIBERTY_PRO,
            Self::D1202 | Self::D1202C => &D1202,
            _ => &[],
        }
    }

    /// The stage variants the model's spatial-audio controls carry.
    pub const fn spatial_audio_music_modes(self) -> &'static [SpatialAudioMusicMode] {
        const BOTH: [SpatialAudioMusicMode; 2] = [
            SpatialAudioMusicMode::Fixed,
            SpatialAudioMusicMode::HeadTracking,
        ];
        match self {
            Self::A3953 | Self::A3954 => &BOTH,
            _ => &[],
        }
    }

    /// Decodes the state response for the selected model.
    pub fn decode_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        if dual_with_peers::layout(self).is_some() {
            return dual_with_peers::decode_state(self, body);
        }
        match self {
            Self::A3004 => a3004::decode_state(self, body),
            Self::A3005 => a3005::decode_state(self, body),
            Self::A3027 | Self::A3030 => a3027::decode_state(self, body),
            Self::A3028 | Self::A3029 => a3028::decode_state(self, body),
            Self::A3031 => a3031::decode_state(body),
            Self::A3033 => a3033::decode_state(self, body),
            Self::A3035 => a3035::decode_state(body),
            Self::A3040 => a3040::decode_state(body),
            Self::A3062 => a3062::decode_state(body),
            Self::A3116 => a3116::decode_state(self, body),
            Self::A3909 => a3909::decode_state(body),
            Self::A3926 => a3926::decode_state(body),
            Self::A3930 => a3930::decode_state(body),
            Self::A3931 | Self::A3935 => a3931::decode_state(self, body),
            Self::A3933 | Self::A3939 => a3933::decode_state(self, body),
            Self::A3936 => a3936::decode_state(body),
            Self::A3944 => a3944::decode_state(body),
            Self::A3945 => a3945::decode_state(body),
            Self::A3947 => a3947::decode_state(body),
            Self::A3948 => a3948::decode_state(body),
            Self::D1202 | Self::D1202C => d1202::decode_state(self, body),
            Self::D1301 => d1301::decode_state(body),
            Self::A3949 => a3949::decode_state(body),
            Self::A3951 => a3951::decode_state(body),
            Self::A3952 => a3952::decode_state(body),
            Self::A3953 => a3953::decode_state(body),
            Self::A3954 => self.decode_a3954_state(body),
            Self::A3955 => a3955::decode_state(body),
            Self::A3957 => a3957::decode_state(body),
            Self::A3959 => a3959::decode_state(body),
            Self::A3968 => a3968::decode_state(body),
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => {
                dual_with_peers::decode_state(self, body)
            }
        }
    }

    /// Decodes one `0B 01` peer-list page for a model that reports the list.
    ///
    /// The page container is shared by the models that register the legacy
    /// dual-connections module — the A3035/A3040 family and the A3005 — so the
    /// page, list and opaque command body are one shared type for all of them. A
    /// model without that module rejects the body.
    pub fn decode_dual_connections_page(
        self,
        body: &[u8],
    ) -> Result<DualConnectionsPage, ModelError> {
        if self.capabilities().dual_connections_peer_read {
            decode_dual_connections_page(body)
        } else {
            Err(ModelError::InvalidDualConnectionsPage)
        }
    }

    /// Decodes a state response only when it has this pilot's measured layout.
    ///
    /// The general decoder accepts trailing data for diagnostics and future
    /// layouts; a write is admitted only from the confirmed state formats. An
    /// A3954 state also needs the measured serial evidence used for redaction,
    /// and the A3004, A3005, A3028 family, the A3033, the A3116 and the
    /// A3035/A3040 need the serial that selects their public code. The
    /// separate-identity family has no serial in its state: its model comes from
    /// the `01 05` identity response, and the confirmed layout only has to match
    /// that model's measured body lengths.
    pub fn decode_confirmed_state(self, body: &[u8]) -> Option<DeviceState> {
        if matches!(self, Self::D1202 | Self::D1202C) {
            // Both codes share one measured layout and one state serial, so the
            // confirmed layout — not the serial's model number — admits a write.
            return d1202::has_confirmed_layout(body)
                .then(|| d1202::decode_state(self, body).ok())
                .flatten();
        }
        if dual_with_peers::layout(self).is_some() {
            return dual_with_peers::has_confirmed_layout(self, body)
                .then(|| dual_with_peers::decode_state(self, body).ok())
                .flatten();
        }
        let layout_matches = match self {
            Self::A3004 => a3004::has_confirmed_layout(body),
            Self::A3005 => a3005::has_confirmed_layout(body),
            Self::A3027 | Self::A3030 => a3027::has_confirmed_layout(body),
            Self::A3028 | Self::A3029 => a3028::has_confirmed_layout(body),
            Self::A3031 => a3031::has_confirmed_layout(body),
            Self::A3033 => a3033::has_confirmed_layout(body),
            Self::A3035 => a3035::has_confirmed_layout(body),
            Self::A3040 => a3040::has_confirmed_layout(body),
            Self::A3062 => body.len() == a3062::STATE_LENGTH,
            Self::A3116 => a3116::has_confirmed_layout(body),
            Self::A3909 => a3909::has_confirmed_layout(body),
            Self::A3926 => a3926::has_confirmed_layout(body),
            Self::A3930 => a3930::has_confirmed_layout(body),
            Self::A3931 | Self::A3935 => a3931::has_confirmed_layout(body),
            Self::A3933 | Self::A3939 => a3933::has_confirmed_layout(body),
            Self::A3936 => a3936::has_confirmed_layout(body),
            Self::A3944 => a3944::has_confirmed_layout(body),
            Self::A3945 => a3945::has_confirmed_layout(body),
            Self::A3947 => body.len() == a3947::STATE_LENGTH,
            Self::A3948 => a3948::has_confirmed_layout(body),
            Self::D1301 => d1301::has_confirmed_layout(body),
            Self::A3949 => body.len() == a3949::STATE_LENGTH,
            Self::A3951 => a3951::has_confirmed_layout(body),
            Self::A3952 => a3952::has_confirmed_layout(body),
            Self::A3953 => a3953::has_confirmed_layout(body),
            Self::A3954 => body.len() == A3954_STATE_LENGTH,
            Self::A3955 => body.len() == a3955::STATE_LENGTH,
            Self::A3957 => a3957::has_confirmed_layout(body),
            Self::A3959 => a3959::has_confirmed_layout(body),
            Self::A3968 => a3968::has_confirmed_layout(body),
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => {
                dual_with_peers::has_confirmed_layout(self, body)
            }
            Self::D1202 | Self::D1202C => d1202::has_confirmed_layout(body),
        };
        let serial_matches = match self {
            Self::A3004 => a3004::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3005 => a3005::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3027 | Self::A3030 => {
                a3027::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3028 | Self::A3029 => {
                a3028::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3033 => a3033::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3035 => a3035::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3040 => a3040::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3116 => a3116::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3933 | Self::A3939 => {
                a3933::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
            Self::A3936 => a3936::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3944 => a3944::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3945 => a3945::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3947 => a3947::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3948 => a3948::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3952 => a3952::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3953 => a3953::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3957 => a3957::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3959 => a3959::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3968 => a3968::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::A3954 => a3954_state_serial_is_recognized(body),
            Self::A3955 => a3955::state_serial(body).is_ok_and(|serial| serial.identifies(self)),
            Self::D1202 | Self::D1202C => false,
            Self::A3931 | Self::A3935 => true,
            Self::A3031
            | Self::A3062
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3949
            | Self::A3951
            | Self::D1301 => true,
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => {
                dual_with_peers::state_serial(body).is_ok_and(|serial| serial.identifies(self))
            }
        };
        (layout_matches && serial_matches)
            .then(|| self.decode_state(body).ok())
            .flatten()
    }

    /// Extra state reads the model needs after its bulk state response.
    ///
    /// The A3116 reads its voice prompt flag separately when its firmware
    /// supports the targeted command; the returned reads run before the
    /// session reports the state as confirmed.
    pub fn post_state_reads(self, state: &DeviceState) -> Vec<[u8; 2]> {
        match self {
            Self::A3116 => a3116::post_state_reads(state),
            Self::D1202 | Self::D1202C => Vec::new(),
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101
            | Self::D1301 => Vec::new(),
        }
    }

    /// Applies one of the extra state reads to the decoded state.
    pub fn apply_state_read(
        self,
        state: &mut DeviceState,
        command: [u8; 2],
        body: &[u8],
    ) -> Result<(), ModelError> {
        match self {
            Self::A3116 => a3116::apply_state_read(state, command, body),
            Self::D1202 | Self::D1202C => Err(ModelError::IncompleteState),
            Self::A3004
            | Self::A3005
            | Self::A3027
            | Self::A3030
            | Self::A3031
            | Self::A3028
            | Self::A3029
            | Self::A3033
            | Self::A3035
            | Self::A3040
            | Self::A3062
            | Self::A3330
            | Self::A3388
            | Self::A3876
            | Self::A3909
            | Self::A3926
            | Self::A3930
            | Self::A3931
            | Self::A3933
            | Self::A3935
            | Self::A3936
            | Self::A3939
            | Self::A3944
            | Self::A3945
            | Self::A3948
            | Self::A3949
            | Self::A3951
            | Self::A3952
            | Self::A3953
            | Self::A3954
            | Self::A3957
            | Self::A3959
            | Self::A3947
            | Self::A3955
            | Self::A3968
            | Self::D1101
            | Self::D1301 => Err(ModelError::IncompleteState),
        }
    }

    fn decode_a3954_state(self, body: &[u8]) -> Result<DeviceState, ModelError> {
        if body.len() < A3954_STATE_LENGTH {
            return Err(ModelError::IncompleteState);
        }
        let battery = BatteryLevels {
            device: None,
            left: battery_percent(body[2], 100, 0)?,
            right: battery_percent(body[3], 100, 0)?,
            case: battery_percent(body[A3954_CASE_BATTERY], 10, 1)?,
        };
        let tws_connected = optional_bool(body[A3954_TWS_CONNECTED]);
        let sound_mode = SoundMode::decode(body[A3954_SOUND_MODE])?;
        // The legacy driver marks the curve unavailable until both earbuds are
        // connected; a write then must be rejected before transmission.
        let (equalizer_left, equalizer_right) = if tws_connected == Some(true) {
            a3954_equalizer_channels(body)
        } else {
            (None, None)
        };
        Ok(DeviceState {
            extended_sound_modes: None,
            anc_personalized_to_ear_canal: None,
            model: self,
            battery,
            battery_charging: None,
            battery_charging_left: Some(battery_charging(body[4])),
            battery_charging_right: Some(battery_charging(body[5])),
            volume: None,
            sound_mode: Some(sound_mode),
            sound_mode_controls: Some(SoundModeControls::A3954(A3954SoundModeControls {
                position: body[A3954_SOUND_MODE + 1],
                airplane_mode: body[A3954_SOUND_MODE + 2],
                wind_noise_suppression: body[A3954_SOUND_MODE + 3] & 1 != 0,
            })),
            equalizer: equalizer_left.or(equalizer_right),
            equalizer_left,
            equalizer_right,
            tws_connected,
            host_device: host_device(body),
            buttons: None,
            family_buttons: a3954_buttons(body),
            touch_tone: None,
            side_tone: None,
            tws_status: None,
            dual_buttons: None,
            ambient_sound_mode_cycle: None,
            gaming_mode: None,
            auto_power_off: a3954_auto_power_off(body),
            case_features: CaseFeatures::decode(&body[A3954_CASE_FEATURES]),
            spatial_audio: a3954_spatial_audio(body),
            sound_leak_compensation: optional_bool(body[A3954_SOUND_LEAK_COMPENSATION]),
            surround_sound: None,
            touch_lock: None,
            case_language: CaseLanguage::decode(body[A3954_CASE_LANGUAGE]),
            easy_chat: EasyChat::from_wire(
                body[A3954_EASY_CHAT_ENABLED],
                body[A3954_EASY_CHAT_WAIT_TIME],
            ),
            air_pressure: Some(AirPressure::from_hundredths(body[A3954_AIR_PRESSURE])),
            press_sensitivity: None,
            ldac: None,
            voice_prompt: None,
            wearing_detection: optional_bool(body[A3954_WEARING_DETECTION]),
            dual_connections: optional_bool(body[A3954_DUAL_CONNECTIONS]),
            listening_mode: None,
            default_listening_mode: None,
            noise_canceling: None,
            sleep_audio: None,
            firmware_device: None,
            firmware_left: FirmwareVersion::parse(&body[6..11])?,
            firmware_right: FirmwareVersion::parse(&body[11..16])?,
            firmware_case: FirmwareVersion::parse(&body[A3954_CASE_FIRMWARE])?,
            settings: SettingsSnapshot {
                ambient_sound_mode_cycle: Some(AmbientSoundModeCycle::decode(
                    body[A3954_AMBIENT_SOUND_MODE_CYCLE],
                )),
                limit_high_volume: a3954_limit_high_volume(body),
                ldac: optional_bool(body[A3954_LDAC]),
                low_battery_prompt: optional_bool(body[A3954_LOW_BATTERY_PROMPT]),
                ..SettingsSnapshot::default()
            },
            paired: None,
        })
    }

    /// Builds the driver's measured equalizer write from a fresh state response.
    ///
    /// The A3062 write echoes the state's hear-id fields with hear-id disabled,
    /// so the requested curve is the one in effect. The A3028 family and the
    /// A3033 write only eight bands and have no hear-id block. The A3004 and
    /// A3005 write the ten-band curve followed by its DRC block. The A3116 needs
    /// two frames and is served by [`Self::equalizer_write_requests`] instead.
    pub fn equalizer_write(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<EqualizerWrite, ModelError> {
        match self {
            Self::A3004 | Self::A3005 => Ok(EqualizerWrite::new(
                EQUALIZER_WITH_DRC_COMMAND,
                equalizer_with_drc::write_body(setting)?,
            )),
            Self::A3027 | Self::A3030 => Ok(EqualizerWrite::new(
                a3028::A3028_EQUALIZER_COMMAND,
                a3027::equalizer_write_body(setting, state)?,
            )),
            Self::A3028 | Self::A3029 => a3028::equalizer_write(setting, state),
            Self::A3031 => Ok(EqualizerWrite::new(
                a3028::A3028_EQUALIZER_COMMAND,
                a3031::equalizer_write_body(setting, state)?,
            )),
            Self::A3033 => Ok(EqualizerWrite::new(
                a3028::A3028_EQUALIZER_COMMAND,
                a3033::equalizer_write_body(setting)?,
            )),
            Self::A3035 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3035::equalizer_write_body(setting, state)?,
            )),
            Self::A3040 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3040::equalizer_write_body(setting, state)?,
            )),
            Self::A3062 => a3062::equalizer_write(setting, state),
            Self::A3909 => a3909::equalizer_write(setting),
            Self::A3926 => a3926::equalizer_write(setting, state),
            Self::A3930 => a3930::equalizer_write(setting, state),
            Self::A3931 | Self::A3935 => Ok(EqualizerWrite::new(
                a3931::EQUALIZER_COMMAND,
                a3931::equalizer_write_body(setting, state)?,
            )),
            Self::A3933 | Self::A3939 => Ok(EqualizerWrite::new(
                a3933::EQUALIZER_COMMAND,
                a3933::equalizer_write_body(setting, state)?,
            )),
            Self::A3936 => dual::equalizer_write(setting, state, &a3936::LAYOUT, true),
            Self::A3951 => a3951::equalizer_write(setting, state),
            Self::A3953 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3953::equalizer_write_body(setting, state)?,
            )),
            Self::A3957 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3957::equalizer_write_body(setting, state)?,
            )),
            // The A3952 legacy registration does not force hear-id support, so a
            // state whose age-range byte is absent selects the `03 86` format.
            Self::A3952 => dual::equalizer_write(setting, state, &a3952::LAYOUT, false),
            Self::A3968 => dual::equalizer_write(setting, state, &a3968::LAYOUT, true),
            Self::A3944 => Ok(EqualizerWrite::new(
                EQUALIZER_WITH_DRC_COMMAND,
                a3944::equalizer_write_body(setting, state)?,
            )),
            Self::A3945 => Ok(EqualizerWrite::new(
                a3028::A3028_EQUALIZER_COMMAND,
                a3945::equalizer_write_body(setting, state)?,
            )),
            Self::A3948 => Ok(EqualizerWrite::new(
                EQUALIZER_WITH_DRC_COMMAND,
                a3948::equalizer_write_body(setting, state)?,
            )),
            Self::A3959 => Ok(EqualizerWrite::new(
                EQUALIZER_WITH_DRC_COMMAND,
                a3959::equalizer_write_body(setting, state)?,
            )),
            Self::A3954 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3954_equalizer_write_body(setting, state)?,
            )),
            Self::A3947 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3947::equalizer_write_body(setting, state)?,
            )),
            Self::A3955 => Ok(EqualizerWrite::new(
                EQUALIZER_COMMAND,
                a3955::equalizer_write_body(setting, state)?,
            )),
            Self::A3949 => Ok(EqualizerWrite::new(
                a3949::EQUALIZER_COMMAND,
                a3949::equalizer_write_body(setting, state)?,
            )),
            Self::D1202 | Self::D1202C => Ok(EqualizerWrite::new(
                D1202_EQUALIZER_COMMAND,
                d1202::equalizer_write_body(setting, state)?,
            )),
            Self::A3116 | Self::D1301 => Err(ModelError::InvalidEqualizerWrite),
            Self::A3330 | Self::A3388 | Self::A3876 | Self::D1101 => Ok(EqualizerWrite::new(
                self.equalizer_command(),
                dual_with_peers::equalizer_write_body(self, setting)?,
            )),
        }
    }

    /// Builds the model's measured equalizer wire body.
    ///
    /// This is the body-only view of [`Self::equalizer_write`] used by the
    /// model-level tests.
    pub fn equalizer_write_body(
        self,
        setting: EqualizerSetting,
        state: &[u8],
    ) -> Result<Vec<u8>, ModelError> {
        self.equalizer_write(setting, state)
            .map(|write| write.into_parts().1)
    }
}
