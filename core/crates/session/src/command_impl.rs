//! The `SessionCommand` implementation: admission checks and validation.

use openscl4_models::{
    A3959SoundModeSetting, AUTO_POWER_OFF_DURATION_COUNT, AmbientSoundModeCycleState,
    AutoPowerOffSetting, DeviceState, EqualizerSetting, ExtendedSoundModeSetting, ModelError,
    SoundMode,
};

#[cfg(doc)]
use crate::CommandError;
use crate::{DispatchError, SessionCommand};

impl SessionCommand {
    pub(crate) fn validate(self, device: DeviceState) -> Result<(), ModelError> {
        let model = device.model;
        let capabilities = model.capabilities();
        match self {
            Self::SetSoundModeStrength(setting)
                if !matches!(
                    setting.mode,
                    SoundMode::NoiseCanceling | SoundMode::Transparency
                ) =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetSoundMode(_) | Self::SetSoundModeStrength(_)
                if !capabilities.positioned_sound_mode_write =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetAirplaneMode(automatic) => device
                .a3954_airplane_mode_write(u8::from(automatic))
                .map(|_| ()),
            Self::SetAmbientSoundMode(mode)
                if !capabilities.ambient_sound_mode_write || !model.supports_ambient_mode(mode) =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetAmbientNoiseCancelingMode(mode)
                if !capabilities.ambient_noise_canceling_mode_write
                    || !model.supports_ambient_noise_canceling_mode(mode) =>
            {
                Err(ModelError::InvalidNoiseCancelingModeWrite)
            }
            Self::SetAmbientCustomNoiseCanceling(level) => device
                .ambient_custom_noise_canceling_write_steps(level)
                .map(|_| ()),
            // The managed block writes only the fields the confirmed state reports;
            // the body builder refuses a value outside the model's legacy range.
            Self::SetManagedSoundMode(write)
                if !model.has_managed_sound_modes()
                    || device.managed_sound_mode_value(write.field).is_none() =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetManagedSoundMode(_) => Ok(()),
            Self::SetGamingMode(_) if !capabilities.gaming_mode_write => {
                Err(ModelError::InvalidGamingModeWrite)
            }
            Self::SetButtonAction {
                button,
                gesture,
                action,
            }
            | Self::SetButtonActionForTws {
                button,
                gesture,
                action,
                ..
            } if !capabilities.button_configuration_write
                || (model.has_paired_layout()
                    && action.is_none_or(|action| {
                        !model.paired_button_action_supported(button, gesture, action)
                    }))
                || (!model.has_paired_layout()
                    && (!model.button_gesture_supported(gesture)
                        || action
                            .is_some_and(|action| !model.button_action_supported(action)))) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            // The call-button table of the A3330 is a second registration with
            // its own command; an entry or action outside it is refused before
            // any frame.
            Self::SetCallButtonAction {
                button,
                gesture,
                action,
            } if !model.call_button_supported(button, gesture)
                || action.is_some_and(|action| {
                    !model.call_button_action_supported(button, gesture, action)
                }) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::SetCallButtonAction {
                button,
                gesture,
                action,
            } => device
                .call_button_write(button, gesture, action)
                .map(|_| ()),
            Self::SetDualButtonAction { button, action }
                if !capabilities.button_configuration_write
                    || action.is_some_and(|action| {
                        !model.dual_button_action_supported(button, action)
                    }) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::SetFamilyButtonAction { button, action }
            | Self::SetFamilyButtonActionForTws { button, action, .. }
                if !capabilities.button_configuration_write
                    || model
                        .family_button_actions(button)
                        .is_none_or(|actions| action.is_some_and(|a| !actions.contains(&a))) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            // The action write is resolved against the confirmed state before
            // any frame, so an unrecognized TWS status or button block is a
            // typed refusal instead of a read the device cannot confirm.
            Self::SetFamilyButtonAction { button, action }
            | Self::SetFamilyButtonActionForTws { button, action, .. } => {
                device.family_button_write(button, action).map(|_| ())
            }
            Self::SetTouchTone(_) if !capabilities.touch_tone_write => {
                Err(ModelError::InvalidTouchToneWrite)
            }
            Self::SetNoiseCancelingMode(_)
            | Self::SetManualNoiseCanceling(_)
            | Self::SetAdaptiveNoiseCancelingSensitivity(_)
            | Self::SetWindNoiseSuppression(_)
            | Self::SetMultiSceneNoiseCanceling(_) => {
                let setting = self
                    .a3959_submode()
                    .expect("the arm lists every sub-mode command");
                device.a3959_submode_writes(setting).map(|_| ())
            }
            Self::ResetButtons if !capabilities.button_reset => Err(ModelError::InvalidButtonReset),
            Self::SetButtonsEnabled(_) if !capabilities.buttons_enabled_write => {
                Err(ModelError::InvalidButtonsEnabledWrite)
            }
            Self::SetColorfulLights(_) if !capabilities.colorful_lights_write => {
                Err(ModelError::InvalidColorfulLightsWrite)
            }
            Self::SetVolumeBalance(_) if !capabilities.volume_balance_write => {
                Err(ModelError::InvalidVolumeBalanceWrite)
            }
            Self::SetListeningMode(_) if !capabilities.listening_mode_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetDefaultListeningMode(_) if !capabilities.default_listening_mode_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetNoiseCanceling(_) if !capabilities.noise_canceling_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetPostSleepAudio(_) if !capabilities.post_sleep_audio_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetAutoSwitchOnceAsleep(_) if !capabilities.auto_switch_once_asleep_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetListeningModePrompt(_) if !capabilities.listening_mode_prompt_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetNoiseCancelingPrompt(_) if !capabilities.noise_canceling_prompt_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetIncomingCallsDuringBluetoothMode(_)
                if !capabilities.incoming_calls_during_bluetooth_mode_write =>
            {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetAutoPowerOffPrompt(_) if !capabilities.auto_power_off_prompt_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::ReadAutoStopTimer | Self::SetAutoStopTimer(_)
                if !capabilities.auto_stop_timer =>
            {
                Err(ModelError::InvalidSleepOperation)
            }
            Self::ReadAlarms | Self::SetAlarm(_) | Self::DeleteAlarm(_) if !capabilities.alarms => {
                Err(ModelError::InvalidSleepOperation)
            }
            Self::SetAutoStopTimer(setting) => setting.validate(),
            Self::SetAlarm(alarm) => alarm.validate_request(),
            Self::SetAutoPowerOff(AutoPowerOffSetting::Enabled(index))
                if !capabilities.auto_power_off_write || index >= AUTO_POWER_OFF_DURATION_COUNT =>
            {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetAutoPowerOff(_) if !capabilities.auto_power_off_write => {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetCaseFeatures(_) if !capabilities.case_features_write => {
                Err(ModelError::InvalidCaseFeaturesWrite)
            }
            Self::SetSpatialAudio(write)
                if !capabilities.spatial_audio_write
                    || device.spatial_audio.is_none()
                    || write
                        .mode
                        .is_some_and(|mode| !model.spatial_audio_modes().contains(&mode))
                    || write.music_mode.is_some_and(|music_mode| {
                        !model.spatial_audio_music_modes().contains(&music_mode)
                    }) =>
            {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
            Self::SetSpatialAudioContent(mode)
                if !capabilities.spatial_audio_content_write
                    || device.spatial_audio.is_none()
                    || !model.spatial_audio_modes().contains(&mode) =>
            {
                Err(ModelError::InvalidSpatialAudioContentWrite)
            }
            Self::SetSpatialAudioTracking(mode)
                if !capabilities.spatial_audio_write
                    || device.spatial_audio.is_none()
                    || !model.spatial_audio_music_modes().contains(&mode) =>
            {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
            Self::SetSoundLeakCompensation(_) if !capabilities.sound_leak_compensation_write => {
                Err(ModelError::InvalidSoundLeakCompensationWrite)
            }
            Self::SetCaseLanguage(_) if !capabilities.case_language_write => {
                Err(ModelError::InvalidCaseLanguageWrite)
            }
            // A one-field Easy Chat change writes both measured bytes, so a state
            // that does not report both of them cannot preserve the other field.
            Self::SetEasyChat(_) if !capabilities.easy_chat_write || device.easy_chat.is_none() => {
                Err(ModelError::InvalidEasyChatWrite)
            }
            Self::SetSurroundSound(_) if !capabilities.surround_sound_write => {
                Err(ModelError::InvalidSurroundSoundWrite)
            }
            Self::SetTouchLock(_) if !capabilities.touch_lock_write => {
                Err(ModelError::InvalidTouchLockWrite)
            }
            Self::SetPressSensitivity(value)
                if !capabilities.press_sensitivity_write
                    || device.press_sensitivity.is_none()
                    || value > 4 =>
            {
                Err(ModelError::InvalidPressSensitivityWrite)
            }
            Self::SetVolume(volume)
                if !capabilities.volume_write || !model.volume_is_writable(volume) =>
            {
                Err(ModelError::InvalidVolumeWrite)
            }
            Self::SetWearingDetection(_) if !capabilities.wearing_detection_write => {
                Err(ModelError::InvalidWearingDetectionWrite)
            }
            Self::SetButtonDoublePress(_) if !capabilities.button_double_press_write => {
                Err(ModelError::InvalidButtonConfigurationWrite)
            }
            Self::SetAmbientSoundModeCycle(_) if !capabilities.ambient_sound_mode_cycle_write => {
                Err(ModelError::InvalidAmbientSoundModeCycleWrite)
            }
            Self::SetLimitHighVolume { .. } | Self::SetLimitHighVolumeRefreshRate(_)
                if !capabilities.limit_high_volume_write =>
            {
                Err(ModelError::InvalidLimitHighVolumeWrite)
            }
            Self::SetWearingDetection(_) if !capabilities.wearing_detection_write => {
                Err(ModelError::InvalidWearingDetectionWrite)
            }
            Self::SetDualConnections(_) if !capabilities.dual_connections_write => {
                Err(ModelError::InvalidDualConnectionsWrite)
            }
            Self::ForgetPeer { .. } if !capabilities.dual_connections_peer_forget => {
                Err(ModelError::InvalidDualConnectionsPeer)
            }
            Self::RefreshPeers if !capabilities.dual_connections_peer_read => {
                Err(ModelError::InvalidDualConnectionsPeer)
            }
            Self::ConnectPeer { .. } | Self::DisconnectPeer { .. }
                if !capabilities.dual_connections_peer_connect =>
            {
                Err(ModelError::InvalidDualConnectionsPeer)
            }
            Self::ConnectPeer { .. } | Self::DisconnectPeer { .. } => Ok(()),
            Self::SetLdac(_) if !capabilities.ldac_write => Err(ModelError::InvalidLdacWrite),
            Self::SetAutoPlayPause(_) if !capabilities.auto_play_pause_write => {
                Err(ModelError::InvalidAutoPlayPauseWrite)
            }
            Self::SetBatteryAlert(_) if !capabilities.battery_alert_write => {
                Err(ModelError::InvalidBatteryAlertWrite)
            }
            Self::SetVoicePrompt(_) if !capabilities.voice_prompt_write => {
                Err(ModelError::InvalidVoicePromptWrite)
            }
            Self::PowerOff if !capabilities.power_off => Err(ModelError::InvalidPowerOffAction),
            Self::SetLowBatteryPrompt(_) if !capabilities.low_battery_prompt_write => {
                Err(ModelError::InvalidLowBatteryPromptWrite)
            }
            Self::SetWearingTone(_) if !capabilities.wearing_tone_write => {
                Err(ModelError::InvalidWearingToneWrite)
            }
            Self::SetAmbientSoundPrompt(_) if !capabilities.ambient_sound_prompt_write => {
                Err(ModelError::InvalidAmbientSoundPromptWrite)
            }
            Self::SetDolbyAudio(_) if !capabilities.dolby_audio_write => {
                Err(ModelError::InvalidDolbyAudioWrite)
            }
            Self::SetSideTone(_) if !capabilities.side_tone_write => {
                Err(ModelError::InvalidSideToneWrite)
            }
            Self::ApplyQuickPreset(preset) if preset.mode_unsupported(capabilities) => {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::ApplyQuickPreset(preset)
                if preset.equalizer.is_some_and(|setting| {
                    !device.equalizer_write_available() || !model.equalizer_is_writable(setting)
                }) =>
            {
                Err(ModelError::InvalidEqualizerWrite)
            }
            Self::SetA3909CustomPreset(_)
                if device.model != openscl4_models::ModelDriver::A3909 =>
            {
                Err(ModelError::InvalidEqualizerWrite)
            }
            Self::SetImmersiveExperience(_) if !capabilities.immersive_experience_write => {
                Err(ModelError::InvalidImmersiveExperienceWrite)
            }
            Self::SetTransparencyMode(value) => {
                if device.model.capabilities().ambient_transparency_mode_write {
                    device.ambient_transparency_write_steps(value).map(|_| ())
                } else {
                    device
                        .extended_submode_writes(ExtendedSoundModeSetting::Transparency(value))
                        .map(|_| ())
                }
            }
            Self::SetExtendedNoiseCancelingMode(value) => device
                .extended_submode_writes(ExtendedSoundModeSetting::NoiseCanceling(value))
                .map(|_| ()),
            Self::SetExtendedManualNoiseCanceling(level) => device
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(level))
                .map(|_| ()),
            Self::SetTransportationMode(value) => device
                .extended_submode_writes(ExtendedSoundModeSetting::Transportation(value))
                .map(|_| ()),
            Self::SetExtendedMultiSceneNoiseCanceling(value) => device
                .extended_submode_writes(ExtendedSoundModeSetting::MultiScene(value))
                .map(|_| ()),
            Self::SetExtendedWindNoiseSuppression(enabled) => device
                .extended_submode_writes(ExtendedSoundModeSetting::WindNoiseSuppression(enabled))
                .map(|_| ()),
            Self::SetEnvironmentDetection(enabled) => device
                .extended_submode_writes(ExtendedSoundModeSetting::EnvironmentDetection(enabled))
                .map(|_| ()),
            Self::SetAncPersonalizedToEarCanal(enabled) => device
                .anc_personalized_to_ear_canal_write(enabled)
                .map(|_| ()),
            Self::PowerOff
            | Self::SetSoundMode(_)
            | Self::SetSoundModeStrength(_)
            | Self::SetAmbientSoundMode(_)
            | Self::SetAmbientNoiseCancelingMode(_)
            | Self::SetGamingMode(_)
            | Self::SetButtonAction { .. }
            | Self::SetButtonActionForTws { .. }
            | Self::SetDualButtonAction { .. }
            | Self::SetTouchTone(_)
            | Self::ResetButtons
            | Self::SetButtonsEnabled(_)
            | Self::SetColorfulLights(_)
            | Self::SetVolumeBalance(_)
            | Self::SetAutoPowerOff(_)
            | Self::SetCaseFeatures(_)
            | Self::SetSpatialAudio(_)
            | Self::SetSpatialAudioContent(_)
            | Self::SetSpatialAudioTracking(_)
            | Self::SetSoundLeakCompensation(_)
            | Self::SetCaseLanguage(_)
            | Self::SetEasyChat(_)
            | Self::SetSurroundSound(_)
            | Self::SetPressSensitivity(_)
            | Self::SetButtonDoublePress(_)
            | Self::SetAmbientSoundModeCycle(_)
            | Self::SetLimitHighVolume { .. }
            | Self::SetLimitHighVolumeRefreshRate(_)
            | Self::SetWearingDetection(_)
            | Self::SetDualConnections(_)
            | Self::RefreshPeers
            | Self::ForgetPeer { .. }
            | Self::SetLdac(_)
            | Self::SetAutoPlayPause(_)
            | Self::SetBatteryAlert(_)
            | Self::SetVolume(_)
            | Self::SetVoicePrompt(_)
            | Self::SetLowBatteryPrompt(_)
            | Self::SetWearingTone(_)
            | Self::SetAmbientSoundPrompt(_)
            | Self::SetDolbyAudio(_)
            | Self::SetTouchLock(_)
            | Self::SetSideTone(_)
            | Self::SetImmersiveExperience(_)
            | Self::SetListeningMode(_)
            | Self::SetDefaultListeningMode(_)
            | Self::SetNoiseCanceling(_)
            | Self::SetPostSleepAudio(_)
            | Self::SetAutoSwitchOnceAsleep(_)
            | Self::SetListeningModePrompt(_)
            | Self::SetNoiseCancelingPrompt(_)
            | Self::SetIncomingCallsDuringBluetoothMode(_)
            | Self::SetAutoPowerOffPrompt(_)
            | Self::ReadAutoStopTimer
            | Self::ReadAlarms
            | Self::DiagnosticProbe(_)
            | Self::DeleteAlarm(_)
            | Self::ApplyQuickPreset(_)
            | Self::SetA3909CustomPreset(_) => Ok(()),
        }
    }

    /// Whether the current device state makes this command unavailable.
    ///
    /// A command rejected here completes with [`CommandError::Unavailable`]
    /// before any frame is sent, so the device setting is preserved. The same
    /// model checks run again on the fresh state read before the write, so a
    /// TWS state that changed after acceptance is refused as well.
    pub(crate) fn unavailable(self, state: DeviceState) -> bool {
        match self {
            Self::SetDualButtonAction { .. } => {
                // The written action half depends on the reported TWS state.
                state.tws_status.is_none() || state.dual_buttons.is_none()
            }
            Self::SetAmbientSoundModeCycle(_) => match state.ambient_sound_mode_cycle {
                Some(AmbientSoundModeCycleState::Tws { .. }) => state.tws_status.is_none(),
                Some(AmbientSoundModeCycleState::Shared(_)) => false,
                None => state.settings.ambient_sound_mode_cycle.is_none(),
            },
            _ => false,
        }
    }

    /// Whether accepting this command replaces a deferred live-equalizer value.
    pub(crate) fn replaces_pending_equalizer(self) -> bool {
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
    }

    /// The single-command A3959 sub-field this command changes, if any.
    pub(crate) const fn a3959_submode(self) -> Option<A3959SoundModeSetting> {
        match self {
            Self::SetNoiseCancelingMode(mode) => Some(A3959SoundModeSetting::NoiseCanceling(mode)),
            Self::SetManualNoiseCanceling(level) => {
                Some(A3959SoundModeSetting::ManualNoiseCanceling(level))
            }
            Self::SetAdaptiveNoiseCancelingSensitivity(level) => {
                Some(A3959SoundModeSetting::AdaptiveSensitivity(level))
            }
            Self::SetWindNoiseSuppression(enabled) => {
                Some(A3959SoundModeSetting::WindNoiseSuppression(enabled))
            }
            Self::SetMultiSceneNoiseCanceling(scene) => {
                Some(A3959SoundModeSetting::MultiScene(scene))
            }
            _ => None,
        }
    }

    /// Rejects a command the current confirmed state cannot confirm.
    ///
    /// The equalizer is unavailable with one earbud, and a button write needs a
    /// state that reports the changed half (and the enabled flag it enables).
    /// The button and equalizer checks run again on the fresh state read before
    /// the write, because the state can change between the dispatch and the
    /// transmission. The double-press configuration is also admitted by model:
    /// only the A3035/A3040 family reports the single configuration byte, so the
    /// command is rejected before it enters the queue on every other button
    /// model. An unrecognized wearing-detection byte refuses the write before
    /// the frame; the family layouts report an unknown byte as `None`.
    pub(crate) fn check_state(self, state: DeviceState) -> Result<(), DispatchError> {
        if self.requested_equalizer().is_some() && !state.equalizer_write_available() {
            return Err(DispatchError::EqualizerUnavailable);
        }
        if let Self::SetLdac(_) = self
            && state.model.capabilities().ldac_write
            && !state.ldac_write_available()
        {
            return Err(DispatchError::LdacUnavailable);
        }
        match self {
            Self::SetButtonDoublePress(_)
                if !state.model.capabilities().button_double_press_write =>
            {
                Err(DispatchError::UnsupportedButtonConfiguration)
            }
            Self::SetButtonAction {
                button,
                gesture,
                action,
            }
            | Self::SetButtonActionForTws {
                button,
                gesture,
                action,
                ..
            } => {
                if state.model.has_paired_layout() {
                    // A paired action outside the model's legacy table cannot be
                    // expressed by the one-write contract. A paired layout has
                    // no disabled sentinel in its action byte.
                    let Some(action) = action else {
                        return Err(DispatchError::ButtonsUnavailable);
                    };
                    state
                        .paired_button_write(button, gesture, action)
                        .map(|_| ())
                        .map_err(|_| DispatchError::ButtonsUnavailable)
                } else {
                    match state.button_write(button, gesture, action) {
                        Ok(_) => Ok(()),
                        Err(ModelError::ButtonUnavailable) => {
                            Err(DispatchError::ButtonsUnavailable)
                        }
                        // An unknown id is rejected by `validate` before any frame.
                        Err(_) => Ok(()),
                    }
                }
            }
            Self::SetFamilyButtonAction { button, action }
            | Self::SetFamilyButtonActionForTws { button, action, .. } => {
                match state.family_button_write(button, action) {
                    Ok(_) => Ok(()),
                    Err(ModelError::ButtonUnavailable) => Err(DispatchError::ButtonsUnavailable),
                    // A layout that reports no button block cannot confirm the
                    // write; the model capability alone does not prove the state.
                    Err(ModelError::InvalidButtonWrite)
                        if state.model.capabilities().button_configuration_write
                            && state.family_buttons.is_none() =>
                    {
                        Err(DispatchError::ButtonsUnavailable)
                    }
                    // An unknown id is rejected by `validate` before any frame.
                    Err(_) => Ok(()),
                }
            }
            Self::SetCallButtonAction {
                button,
                gesture,
                action,
            } => state
                .call_button_write(button, gesture, action)
                .map(|_| ())
                .map_err(|_| DispatchError::ButtonsUnavailable),
            Self::ResetButtons if state.model.has_paired_layout() => state
                .button_reset()
                .map_err(|_| DispatchError::ButtonsUnavailable),
            Self::SetColorfulLights(setting) => state
                .colorful_lights_write(setting)
                .map(|_| ())
                .map_err(|_| DispatchError::ColorfulLightsUnavailable),
            Self::SetVolumeBalance(balance) => state
                .volume_balance_write(balance)
                .map(|_| ())
                .map_err(|_| DispatchError::VolumeBalanceUnavailable),
            Self::SetWearingDetection(enabled) => match state.wearing_detection_write(enabled) {
                Ok(_) => Ok(()),
                // Only a model that registers the flag but reports a value the
                // decoder cannot confirm is refused here; a model without the
                // capability is rejected by `validate` as a typed model error.
                Err(ModelError::InvalidWearingDetectionWrite)
                    if state.model.capabilities().wearing_detection_write =>
                {
                    Err(DispatchError::WearingDetectionUnavailable)
                }
                Err(_) => Ok(()),
            },
            Self::SetTouchTone(enabled) => match state.touch_tone_write(enabled) {
                Ok(_) => Ok(()),
                // Only a model that registers the flag but reports a value the
                // decoder cannot confirm is refused here; a model without the
                // capability is rejected by `validate` as a typed model error.
                Err(ModelError::InvalidTouchToneWrite)
                    if state.model.capabilities().touch_tone_write =>
                {
                    Err(DispatchError::TouchToneUnavailable)
                }
                Err(_) => Ok(()),
            },
            Self::SetAmbientSoundModeCycle(_)
                if state.ambient_sound_mode_cycle.is_none()
                    && state.settings.ambient_sound_mode_cycle.is_none() =>
            {
                Err(DispatchError::AmbientSoundModeCycleUnavailable)
            }
            _ => Ok(()),
        }
    }

    /// The equalizer curve this command requests, if it requests one.
    pub(crate) fn requested_equalizer(self) -> Option<EqualizerSetting> {
        match self {
            Self::ApplyQuickPreset(preset) => preset.equalizer,
            _ => None,
        }
    }
}
