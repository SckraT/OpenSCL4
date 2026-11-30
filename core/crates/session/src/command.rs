use openscl4_models::{
    A3959MultiScene, A3959NoiseCancelingMode, A3959SoundModeSetting, AUTO_POWER_OFF_COMMAND,
    AutoPowerOff, AutoPowerOffSetting, BUTTON_COMMAND, BUTTON_RESET_COMMAND, Button,
    ButtonExpectation, Capabilities, EqualizerSetting, GAMING_MODE_COMMAND, ModelError,
    SOUND_MODE_COMMAND, StereoEqualizer, TOUCH_TONE_COMMAND, WEARING_DETECTION_COMMAND,
};

use crate::{DeviceState, ModelDriver, SessionError, SoundMode, SoundModeSetting};

/// Identifier for one accepted command in this session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandId(pub u64);

/// Enabled fields of one quick preset, applied as one confirmed operation.
///
/// A preset that changes the equalizer replaces earlier deferred live curves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QuickPresetValues {
    /// A positioned sound-mode change, for models that report a scale.
    pub sound_mode: Option<SoundModeSetting>,
    /// An ambient-mode change, for models without a scale.
    pub ambient_sound_mode: Option<SoundMode>,
    /// An equalizer curve change.
    pub equalizer: Option<EqualizerSetting>,
}

impl QuickPresetValues {
    /// The first enabled field in application order, with this field consumed.
    pub(crate) fn first_field(self, model: ModelDriver) -> Option<(WriteTarget, Self)> {
        if let Some(setting) = self.sound_mode {
            return Some((
                WriteTarget::SoundMode(setting),
                Self {
                    sound_mode: None,
                    ..self
                },
            ));
        }
        if let Some(mode) = self.ambient_sound_mode {
            return Some((
                WriteTarget::AmbientMode(mode),
                Self {
                    ambient_sound_mode: None,
                    ..self
                },
            ));
        }
        if let Some(requested) = self.equalizer {
            return Some((
                WriteTarget::Equalizer {
                    requested,
                    expected: model.equalizer_expected_state(requested),
                },
                Self {
                    equalizer: None,
                    ..self
                },
            ));
        }
        None
    }

    /// Whether an enabled sound-mode field needs a capability the model lacks.
    fn mode_unsupported(self, capabilities: Capabilities) -> bool {
        (self.sound_mode.is_some() && !capabilities.positioned_sound_mode_write)
            || (self.ambient_sound_mode.is_some() && !capabilities.ambient_sound_mode_write)
    }
}

/// A discrete operation accepted by the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionCommand {
    /// Set the sound mode and its position on the device's scale.
    SetSoundMode(SoundModeSetting),
    /// Set the ambient mode on a device without a position scale.
    SetAmbientSoundMode(SoundMode),
    /// Enable or disable gaming mode on a supported device.
    SetGamingMode(bool),
    /// Enable or disable touch tones on a supported device.
    SetTouchTone(bool),
    /// Enable or disable wearing detection on a supported device.
    SetWearingDetection(bool),
    /// Reset every button action to the device defaults.
    ///
    /// The action has no readable setting: only a device acknowledgement that
    /// matches the frame accepts it, and a missed acknowledgement is a typed
    /// [`CommandError::Unconfirmed`].
    ResetButtons,
    /// Set the A3959 noise-canceling sub-mode.
    SetNoiseCancelingMode(A3959NoiseCancelingMode),
    /// Set the A3959 manual noise-canceling strength (1-5).
    SetManualNoiseCanceling(u8),
    /// Set the A3959 adaptive noise-canceling sensitivity level (0-10).
    SetAdaptiveNoiseCancelingSensitivity(u8),
    /// Set the A3959 wind-noise suppression flag.
    SetWindNoiseSuppression(bool),
    /// Set the A3959 multi-scene noise-canceling scenario.
    SetMultiSceneNoiseCanceling(A3959MultiScene),
    /// Change one button's action for the earbuds currently in use.
    ///
    /// `None` disables the button, matching the measured disabled action.
    SetButtonAction {
        /// The button whose action changes.
        button: Button,
        /// The action id to apply, or none to disable the button.
        action: Option<u8>,
    },
    /// Set the auto power off value on a device that reports its extra fields.
    SetAutoPowerOff(AutoPowerOffSetting),
    /// Apply the enabled fields of one quick preset, one write at a time.
    ApplyQuickPreset(QuickPresetValues),
}

impl SessionCommand {
    pub(crate) fn validate(self, device: DeviceState) -> Result<(), ModelError> {
        let model = device.model;
        let capabilities = model.capabilities();
        match self {
            Self::SetSoundMode(_) if !capabilities.positioned_sound_mode_write => {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetAmbientSoundMode(_) if !capabilities.ambient_sound_mode_write => {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetGamingMode(_) if !capabilities.gaming_mode_write => {
                Err(ModelError::InvalidGamingModeWrite)
            }
            Self::SetTouchTone(_) if !capabilities.touch_tone_write => {
                Err(ModelError::InvalidTouchToneWrite)
            }
            Self::SetWearingDetection(_) if !capabilities.wearing_detection_write => {
                Err(ModelError::InvalidWearingDetectionWrite)
            }
            Self::ResetButtons if !capabilities.button_reset => Err(ModelError::InvalidButtonReset),
            Self::SetButtonAction { button, action }
                if !capabilities.button_configuration_write
                    || model
                        .button_actions(button)
                        .is_none_or(|actions| action.is_some_and(|a| !actions.contains(&a))) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::SetAutoPowerOff(AutoPowerOffSetting::Enabled(index))
                if !capabilities.auto_power_off_write
                    || index >= model.auto_power_off_duration_count() =>
            {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetAutoPowerOff(_) if !capabilities.auto_power_off_write => {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::ApplyQuickPreset(preset) if preset.mode_unsupported(capabilities) => {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::ApplyQuickPreset(preset)
                if preset
                    .equalizer
                    .is_some_and(|setting| !model.equalizer_is_writable(setting)) =>
            {
                Err(ModelError::InvalidEqualizerWrite)
            }
            Self::SetNoiseCancelingMode(_)
            | Self::SetManualNoiseCanceling(_)
            | Self::SetAdaptiveNoiseCancelingSensitivity(_)
            | Self::SetWindNoiseSuppression(_)
            | Self::SetMultiSceneNoiseCanceling(_) => {
                let setting = self
                    .a3959_submode()
                    .expect("the arm lists every sub-mode command");
                device.a3959_submode_write(setting).map(|_| ())
            }
            _ => Ok(()),
        }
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

    /// Whether accepting this command replaces a deferred live-equalizer value.
    pub(crate) fn replaces_pending_equalizer(self) -> bool {
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
    }

    /// Rejects a command the current confirmed state cannot confirm.
    ///
    /// The shared client availability rules hide the equalizer while only one
    /// earbud is connected, so the command must not reach the device. The checks
    /// run again on the fresh state read before the write, because the pair can
    /// separate in between.
    pub(crate) fn check_state(self, state: DeviceState) -> Result<(), DispatchError> {
        match self {
            Self::ApplyQuickPreset(preset) => {
                let Some(requested) = preset.equalizer else {
                    return Ok(());
                };
                if !state.model.capabilities().equalizer_write {
                    return Ok(());
                }
                let expected = state.model.equalizer_expected_state(requested);
                if !state.equalizer_write_available() || !state.reports_equalizer_channels(expected)
                {
                    return Err(DispatchError::EqualizerUnavailable);
                }
                Ok(())
            }
            Self::SetButtonAction { button, action } => match state.button_write(button, action) {
                Ok(_) => Ok(()),
                Err(ModelError::ButtonUnavailable) => Err(DispatchError::ButtonUnavailable),
                Err(_) => Ok(()),
            },
            Self::SetWearingDetection(enabled) => match state.wearing_detection_write(enabled) {
                Ok(_) => Ok(()),
                Err(ModelError::InvalidWearingDetectionWrite) => {
                    Err(DispatchError::WearingDetectionUnavailable)
                }
                Err(_) => Ok(()),
            },
            _ => Ok(()),
        }
    }
}

/// A requested write resolved against a fresh state response.
pub struct ResolvedWrite {
    /// The command body to transmit.
    pub body: Vec<u8>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The value a read-back must report for a button write.
    pub expected_button: Option<ButtonExpectation>,
}

/// One in-flight device write: a discrete command, one field of a quick preset,
/// or a coalesced live-equalizer value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteTarget {
    /// A positioned sound-mode change.
    SoundMode(SoundModeSetting),
    /// An ambient-mode change without a scale.
    AmbientMode(SoundMode),
    /// A gaming-mode flag change.
    GamingMode(bool),
    /// A touch-tone flag change.
    TouchTone(bool),
    /// A wearing-detection flag change.
    WearingDetection(bool),
    /// The reset-buttons action, accepted by the device acknowledgement only.
    ResetButtons,
    /// One A3959 sound-mode sub-field change.
    A3959Submode(A3959SoundModeSetting),
    /// One button's action change.
    ButtonAction {
        /// The button whose action changes.
        button: Button,
        /// The requested action id, or none to disable the button.
        action: Option<u8>,
    },
    /// An auto power off value change.
    AutoPowerOff(AutoPowerOffSetting),
    /// A stereo equalizer curve change and the result each channel must report.
    Equalizer {
        /// The curve requested by the caller.
        requested: EqualizerSetting,
        /// The curve a fresh read-back must report on the channels the driver
        /// reports, or `None` on a channel the driver does not report.
        expected: StereoEqualizer,
    },
}

impl WriteTarget {
    /// The wire command that carries this write for the selected model.
    pub(crate) fn command(self, model: ModelDriver) -> [u8; 2] {
        match self {
            Self::SoundMode(_) | Self::AmbientMode(_) => SOUND_MODE_COMMAND,
            Self::GamingMode(_) => GAMING_MODE_COMMAND,
            Self::TouchTone(_) => TOUCH_TONE_COMMAND,
            Self::WearingDetection(_) => WEARING_DETECTION_COMMAND,
            Self::ResetButtons => BUTTON_RESET_COMMAND,
            Self::A3959Submode(_) => SOUND_MODE_COMMAND,
            Self::ButtonAction { .. } => BUTTON_COMMAND,
            Self::AutoPowerOff(_) => AUTO_POWER_OFF_COMMAND,
            Self::Equalizer { .. } => model.equalizer_command(),
        }
    }

    /// Builds the write body from a fresh state response and its raw bytes.
    ///
    /// The equalizer write echoes the state's hear-id fields, so it needs the
    /// raw response next to the decoded one.
    pub(crate) fn write_body(
        self,
        state: DeviceState,
        raw_state: &[u8],
    ) -> Result<ResolvedWrite, ModelError> {
        let mut resolved = ResolvedWrite {
            body: Vec::new(),
            expected_auto_power_off: None,
            expected_button: None,
        };
        resolved.body = match self {
            Self::SoundMode(setting) => state.sound_mode_write(setting)?.bytes().to_vec(),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3028 | ModelDriver::A3029) =>
            {
                state.family_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode) if state.model == ModelDriver::A3959 => {
                state.a3959_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode) => state.ambient_sound_mode_write(mode)?.to_vec(),
            Self::GamingMode(enabled) => state.gaming_mode_write(enabled)?.to_vec(),
            Self::TouchTone(enabled) => state.touch_tone_write(enabled)?.to_vec(),
            Self::WearingDetection(enabled) => state.wearing_detection_write(enabled)?.to_vec(),
            Self::ResetButtons => {
                state.button_reset()?;
                Vec::new()
            }
            Self::A3959Submode(setting) => state.a3959_submode_write(setting)?.to_vec(),
            Self::ButtonAction { button, action } => {
                let write = state.button_write(button, action)?;
                resolved.expected_button = Some(write.expected());
                write.body().to_vec()
            }
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::Equalizer { requested, .. } => {
                state.model.equalizer_write_body(requested, raw_state)?
            }
        };
        Ok(resolved)
    }

    /// Whether the fresh state can support this write before any frame is sent.
    ///
    /// The shared client rules hide the equalizer and refuse button changes that
    /// would need a second frame while the fresh state no longer supports them.
    pub(crate) fn write_admission(self, state: DeviceState) -> Option<ModelError> {
        match self {
            Self::Equalizer { expected, .. } => {
                if !state.equalizer_write_available() || !state.reports_equalizer_channels(expected)
                {
                    return Some(ModelError::EqualizerUnavailable);
                }
                None
            }
            Self::ButtonAction { button, action } => state.button_write(button, action).err(),
            Self::TouchTone(enabled) => state.touch_tone_write(enabled).err(),
            Self::WearingDetection(enabled) => state.wearing_detection_write(enabled).err(),
            Self::ResetButtons => state.button_reset().err(),
            Self::A3959Submode(setting) => state.a3959_submode_write(setting).err(),
            _ => None,
        }
    }

    /// Whether the confirmed state already carries this write's requested value.
    pub(crate) fn matches(
        self,
        state: DeviceState,
        expected_auto_power_off: Option<AutoPowerOff>,
        expected_button: Option<ButtonExpectation>,
    ) -> bool {
        match self {
            Self::SoundMode(setting) => state.sound_mode_setting() == Some(setting),
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::TouchTone(enabled) => state.touch_tone == Some(enabled),
            Self::WearingDetection(enabled) => state.wearing_detection == Some(enabled),
            // The reset has no measured post-reset state; only the device
            // acknowledgement accepts it, so a read-back never confirms it.
            Self::ResetButtons => false,
            Self::A3959Submode(setting) => state.a3959_submode_matches(setting),
            Self::ButtonAction { .. } => {
                expected_button.is_some_and(|expected| state.button_write_matches(expected))
            }
            Self::AutoPowerOff(_) => expected_auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::Equalizer { expected, .. }
                if expected.left.is_some() || expected.right.is_some() =>
            {
                expected
                    .left
                    .is_none_or(|left| state.equalizer_left == Some(left))
                    && expected
                        .right
                        .is_none_or(|right| state.equalizer_right == Some(right))
            }
            // Models with one decoded curve confirm through that curve.
            Self::Equalizer { requested, .. } => state.equalizer == Some(requested),
        }
    }

    /// Whether an empty acknowledgement completes this target without a value
    /// read-back. Only actions that have no measured post-action state use it.
    pub(crate) fn confirms_with_ack(self) -> bool {
        matches!(self, Self::ResetButtons)
    }
}

/// Outcome backed by a device response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    /// A read-back confirmed the requested value.
    Applied(DeviceState),
    /// The device acknowledged an action that has no readable setting.
    ///
    /// Only a received acknowledgement produces this outcome: a state read
    /// after a missed acknowledgement reports
    /// [`CommandError::Unconfirmed`] instead.
    ///
    /// The snapshot is the fresh state read after the acknowledgement.
    Accepted(DeviceState),
}

/// Failure to accept a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DispatchError {
    /// The session has not completed its initial state read.
    #[error("session is not ready")]
    NotReady,
    /// The bounded command queue is full.
    #[error("session command queue is full")]
    QueueFull,
    /// The session is closing or has ended.
    #[error("session closed")]
    Closed,
    /// The device identity or state is not recognized; only safe reads are available.
    #[error("device is read-only: its identity or state is not recognized")]
    ReadOnly,
    /// The connected model does not support equalizer writes.
    #[error("the connected model does not support equalizer writes")]
    UnsupportedEqualizer,
    /// A gain in the live-equalizer curve is outside the writable range.
    #[error("equalizer gain is outside the writable range")]
    InvalidEqualizer,
    /// The confirmed state cannot report an equalizer write: only one earbud is
    /// connected, or a channel the write changes is not reported.
    #[error("the equalizer cannot be confirmed in the current device state")]
    EqualizerUnavailable,
    /// The confirmed button state needs a second frame the one-write contract
    /// cannot confirm.
    #[error("the button change cannot be confirmed in the current device state")]
    ButtonUnavailable,
    /// The confirmed state does not report a recognized wearing-detection flag,
    /// so the write cannot be confirmed and is refused before the frame.
    #[error("the wearing-detection flag is not a recognized device value")]
    WearingDetectionUnavailable,
}

/// One quick-preset field whose read-back did not match the request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PresetFieldMismatch {
    /// The positioned sound-mode field.
    #[error("sound mode (requested {requested:?}, observed {observed:?})")]
    SoundMode {
        /// The mode requested by the preset field.
        requested: SoundModeSetting,
        /// The mode and position reported by the device.
        observed: SoundModeSetting,
    },
    /// The ambient-mode field.
    #[error("ambient mode (requested {requested:?}, observed {observed:?})")]
    AmbientMode {
        /// The mode requested by the preset field.
        requested: SoundMode,
        /// The mode reported by the device.
        observed: SoundMode,
    },
    /// The equalizer field.
    #[error("equalizer (requested {requested:?}, observed {observed:?})")]
    Equalizer {
        /// The curve requested by the preset field.
        requested: EqualizerSetting,
        /// The curve reported by the device, if it reported one.
        observed: Option<EqualizerSetting>,
    },
}

/// Failure of an accepted command.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    /// The device reported a different gaming-mode flag at the confirmation deadline.
    #[error(
        "gaming mode did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    GamingModeMismatch {
        /// The requested flag.
        requested: bool,
        /// The last flag reported by the device.
        observed: Option<bool>,
    },
    /// The command expired before it could be sent.
    #[error("session command expired in the queue")]
    QueueTimeout,
    /// The requested device value could not be encoded.
    #[error(transparent)]
    Model(#[from] ModelError),
    /// The read-back did not match the requested auto power off value.
    #[error(
        "auto power off did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    AutoPowerOffMismatch {
        /// The value requested by the command.
        requested: AutoPowerOffSetting,
        /// The value reported by the device, if it reported a recognized one.
        observed: Option<AutoPowerOff>,
    },
    /// The read-back did not match the requested mode or position.
    #[error(
        "sound mode did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    ModeMismatch {
        /// The mode requested by the command.
        requested: SoundModeSetting,
        /// The mode and position reported by the device.
        observed: SoundModeSetting,
    },
    /// The read-back did not match the requested mode on a device without a scale.
    #[error(
        "ambient sound mode did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    AmbientModeMismatch {
        /// The mode requested by the command.
        requested: SoundMode,
        /// The mode reported by the device.
        observed: SoundMode,
    },
    /// The read-back did not match the requested touch-tone flag.
    #[error(
        "touch tone did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    TouchToneMismatch {
        /// The requested flag.
        requested: bool,
        /// The last flag reported by the device.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested wearing-detection flag.
    #[error(
        "wearing detection did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    WearingDetectionMismatch {
        /// The requested flag.
        requested: bool,
        /// The last flag reported by the device.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested A3959 sound-mode sub-field.
    #[error(
        "sound mode sub-field did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SoundModeSettingMismatch {
        /// The sub-field requested by the command.
        requested: A3959SoundModeSetting,
        /// The sub-field value reported by the device, if it reported one.
        observed: Option<A3959SoundModeSetting>,
    },
    /// The read-back did not match the requested button action.
    #[error(
        "button action did not match the device read-back (button {}, requested {requested:?}, observed {observed:?})",
        button.code()
    )]
    ButtonMismatch {
        /// The button that was written.
        button: Button,
        /// The action requested for the button, or none for disabled.
        requested: Option<u8>,
        /// The effective action reported by the device, or none for disabled.
        observed: Option<u8>,
    },
    /// A quick-preset field did not confirm; fields confirmed before it stay
    /// applied in the confirmed snapshot.
    #[error("quick preset stopped at a field that did not match the read-back: {field}")]
    PresetMismatch {
        /// The field that did not confirm, with the requested and observed values.
        field: PresetFieldMismatch,
        /// The snapshot with every field confirmed before the failure.
        ///
        /// Boxed so the typed failure does not inflate every command result with
        /// the full device snapshot.
        confirmed: Box<DeviceState>,
    },
    /// A preset stopped after confirming at least one field.
    #[error("quick preset interrupted: {error}")]
    PresetInterrupted {
        /// Why the next field could not complete.
        #[source]
        error: SessionError,
        /// Whether the unfinished write may have reached the device.
        may_have_written: bool,
        /// The snapshot from the confirmation of the last completed field.
        confirmed: Box<DeviceState>,
    },
    /// The device link was lost before the command could be confirmed.
    #[error("device disconnected")]
    Disconnected,
    /// The write may have reached the device before confirmation was interrupted.
    #[error("device write could not be confirmed: {0}")]
    Unconfirmed(SessionError),
    /// An error ended the session before the write was attempted.
    #[error(transparent)]
    Session(#[from] SessionError),
}

/// Confirmed result for an accepted command.
pub type CommandResult = Result<CommandOutcome, CommandError>;
