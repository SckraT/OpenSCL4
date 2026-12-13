//! The implemented operations exposed by a model driver.

/// Implemented operations exposed by a model driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    /// The session can confirm writes of the sound mode and its scale position.
    pub positioned_sound_mode_write: bool,
    /// The session can confirm writes of the ambient mode without a scale position.
    pub ambient_sound_mode_write: bool,
    /// The session can confirm a noise-canceling sub-mode change of the shared
    /// four-byte ambient block, including the legacy ordered workaround.
    pub ambient_noise_canceling_mode_write: bool,
    /// The session can confirm a transparency sub-mode change of the shared
    /// four-byte ambient block.
    pub ambient_transparency_mode_write: bool,
    /// The session can confirm writes of the equalizer curve.
    pub equalizer_write: bool,
    /// The session can confirm writes of the gaming-mode flag.
    pub gaming_mode_write: bool,
    /// The session can confirm writes of the auto power off value.
    pub auto_power_off_write: bool,
    /// The state reports a charging-case battery level.
    pub case_battery: bool,
    /// The session can confirm writes of the reported volume.
    pub volume_write: bool,
    /// The session can confirm writes of the voice prompt flag.
    pub voice_prompt_write: bool,
    /// The session can accept the power off action.
    pub power_off: bool,
    /// The session can confirm a per-button action write.
    pub button_configuration_write: bool,
    /// The session can confirm a call-button action write of the A3330's
    /// second action table (`04 87`).
    pub call_button_configuration_write: bool,
    /// The session can confirm writes of the buttons-enabled flag.
    pub buttons_enabled_write: bool,
    /// The session can confirm the single double-press configuration byte the
    /// A3035/A3040 family reports. Other button models keep per-button state.
    pub button_double_press_write: bool,
    /// The session can request the reset-buttons action.
    pub button_reset: bool,
    /// The state reports the colorful-light settings.
    pub colorful_lights: bool,
    /// The session can confirm writes of the colorful-light settings.
    pub colorful_lights_write: bool,
    /// The state reports a volume balance value.
    pub volume_balance: bool,
    /// The session can confirm writes of the volume balance.
    pub volume_balance_write: bool,
    /// The session can confirm writes of the ambient sound mode cycle flags.
    pub ambient_sound_mode_cycle_write: bool,
    /// The session can confirm writes of the high-volume limiter.
    pub limit_high_volume_write: bool,
    /// The session can confirm writes of the wearing-detection flag.
    pub wearing_detection_write: bool,
    /// The session can confirm writes of the touch-tone flag.
    pub touch_tone_write: bool,
    /// The session can confirm writes of the dual-connections enabled flag.
    pub dual_connections_write: bool,
    /// The session can read the masked dual-connections peer list.
    pub dual_connections_peer_read: bool,
    /// The session can forget a peer and confirm it from a fresh list read.
    pub dual_connections_peer_forget: bool,
    /// The session can connect and disconnect a peer and confirm the action
    /// from the peer's flag on a fresh list read.
    ///
    /// The A3062, A3953, A3954 and A3957 admit these actions: their legacy
    /// drivers send `0B 81`/`0B 82` without waiting for a response, so the
    /// session confirms the action by re-reading the list and checking the
    /// addressed peer's connection flag. Every other peer-list model keeps
    /// rejecting the actions until the contract is confirmed on its own firmware.
    pub dual_connections_peer_connect: bool,
    /// The session can confirm writes of the LDAC flag.
    pub ldac_write: bool,
    /// The session can confirm writes of the auto play/pause flag.
    pub auto_play_pause_write: bool,
    /// The session can confirm writes of the battery notice flag.
    pub battery_alert_write: bool,
    /// The session can confirm writes of the low battery prompt flag.
    pub low_battery_prompt_write: bool,
    /// The session can confirm writes of the wearing-tone flag.
    pub wearing_tone_write: bool,
    /// The session can confirm writes of the A3953 ambient sound prompt flag.
    pub ambient_sound_prompt_write: bool,
    /// The session can confirm writes of the Dolby Audio flag.
    pub dolby_audio_write: bool,
    /// The session can confirm writes of the side tone flag.
    pub side_tone_write: bool,
    /// The session can confirm writes of the spatial-audio controls.
    pub spatial_audio_write: bool,
    /// The session can confirm writes of the spatial-audio content profile.
    pub spatial_audio_content_write: bool,
    /// The session can confirm a spatial-audio playback-mode change.
    ///
    /// The A3953/A3954 write the content profile with their own command; the
    /// D1202 family carries the mode in the same `10 81` frame that enables or
    /// disables the effect, so both write paths can confirm the reported mode.
    pub spatial_audio_mode_write: bool,
    /// The session can confirm writes of the case-feature toggles.
    pub case_features_write: bool,
    /// The session can confirm writes of the sound leak compensation flag.
    pub sound_leak_compensation_write: bool,
    /// The session can confirm writes of the surround sound flag.
    pub surround_sound_write: bool,
    /// The session can confirm writes of the touch lock flag.
    pub touch_lock_write: bool,
    /// The session can confirm writes of the case language.
    pub case_language_write: bool,
    /// The session can confirm writes of the Easy Chat enable flag and wait time.
    pub easy_chat_write: bool,
    /// The session can confirm writes of the earbud press sensitivity.
    pub press_sensitivity_write: bool,
    /// The session can accept writes of a value the state does not report.
    pub immersive_experience_write: bool,
    /// The session can confirm writes of the extended sound-mode sub-modes.
    pub extended_sound_mode_write: bool,
    /// The session can confirm the P40i ear-canal ANC write from the state.
    pub anc_personalized_to_ear_canal_write: bool,
    /// The state reports a per-button enabled flag before the action byte.
    pub button_enabled_flags: bool,
    /// The session can confirm writes of the current listening mode.
    pub listening_mode_write: bool,
    /// The session can confirm writes of the default listening mode.
    pub default_listening_mode_write: bool,
    /// The session can confirm writes of the noise canceling flag.
    pub noise_canceling_write: bool,
    /// The session can confirm writes of the post-sleep audio action.
    pub post_sleep_audio_write: bool,
    /// The session can confirm writes of the auto-switch-once-asleep flag.
    pub auto_switch_once_asleep_write: bool,
    /// The session can confirm writes of the D1301 listening-mode prompt flag.
    pub listening_mode_prompt_write: bool,
    /// The session can confirm writes of the D1301 noise-canceling prompt flag.
    pub noise_canceling_prompt_write: bool,
    /// The session can confirm writes of the D1301 incoming-calls flag.
    pub incoming_calls_during_bluetooth_mode_write: bool,
    /// The session can confirm writes of the D1301 auto-power-off prompt flag.
    pub auto_power_off_prompt_write: bool,
    /// The session can read and rewrite the auto-stop timer report.
    pub auto_stop_timer: bool,
    /// The session can read and rewrite the alarm list.
    pub alarms: bool,
}
