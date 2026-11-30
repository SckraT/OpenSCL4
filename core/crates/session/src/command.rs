use openscl4_models::{
    AUTO_POWER_OFF_COMMAND, AutoPowerOff, AutoPowerOffSetting, BUTTON_CONFIGURATION_COMMAND,
    BUTTON_RESET_COMMAND, Button, ButtonExpectation, Capabilities, EqualizerSetting,
    GAMING_MODE_COMMAND, Gesture, ModelError, SOUND_MODE_COMMAND, SOUND_MODE_CYCLE_COMMAND,
    SoundModeCycle, StereoEqualizer, TOUCH_TONE_COMMAND, WEARING_DETECTION_COMMAND,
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
    /// Set the auto power off value on a device that reports its extra fields.
    SetAutoPowerOff(AutoPowerOffSetting),
    /// Change one button gesture's action for the earbuds currently in use.
    ///
    /// The action id must be one the model's legacy action table offers. The
    /// write changes the half of the action byte the reported TWS status
    /// selects and keeps the other half as the device reported it.
    SetButtonAction {
        /// The earbud whose button changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The action id from the model's legacy table.
        action: u8,
    },
    /// Reset every button action to the device defaults.
    ///
    /// The action has no readable setting: only a device acknowledgement that
    /// matches the frame accepts it, and a missed acknowledgement is a typed
    /// [`CommandError::Unconfirmed`].
    ResetButtons,
    /// Enable or disable the touch-tone flag.
    SetTouchTone(bool),
    /// Enable or disable wearing detection.
    SetWearingDetection(bool),
    /// Set which modes the button's ambient sound mode cycle includes.
    SetAmbientSoundModeCycle(SoundModeCycle),
    /// Apply the enabled fields of one quick preset, one write at a time.
    ApplyQuickPreset(QuickPresetValues),
}

impl SessionCommand {
    pub(crate) fn validate(self, model: ModelDriver) -> Result<(), ModelError> {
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
            Self::SetAutoPowerOff(AutoPowerOffSetting::Enabled(index))
                if !capabilities.auto_power_off_write
                    || index >= model.auto_power_off_duration_count() =>
            {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetAutoPowerOff(_) if !capabilities.auto_power_off_write => {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetButtonAction { action, .. }
                if !capabilities.button_configuration_write
                    || !model.button_action_supported(action) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::ResetButtons if !capabilities.button_reset => Err(ModelError::InvalidButtonReset),
            Self::SetTouchTone(_) if !capabilities.touch_tone_write => {
                Err(ModelError::InvalidTouchToneWrite)
            }
            Self::SetWearingDetection(_) if !capabilities.wearing_detection_write => {
                Err(ModelError::InvalidWearingDetectionWrite)
            }
            Self::SetAmbientSoundModeCycle(_) if !capabilities.ambient_sound_mode_cycle_write => {
                Err(ModelError::InvalidAmbientSoundModeCycleWrite)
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
            _ => Ok(()),
        }
    }

    /// Whether accepting this command replaces a deferred live-equalizer value.
    pub(crate) fn replaces_pending_equalizer(self) -> bool {
        self.requested_equalizer().is_some()
    }

    /// The equalizer curve this command requests, if it requests one.
    pub(crate) fn requested_equalizer(self) -> Option<EqualizerSetting> {
        match self {
            Self::ApplyQuickPreset(preset) => preset.equalizer,
            _ => None,
        }
    }

    /// Rejects a command the current confirmed state cannot confirm.
    ///
    /// The legacy `*_tws` equalizer registration makes the setting unavailable
    /// while the earbuds are not connected to each other, and a stereo write
    /// also needs a state that reports both of its channels. The check runs
    /// again on the fresh state read before the write, because the pair can
    /// separate in between.
    pub(crate) fn check_state(self, state: DeviceState) -> Result<(), DispatchError> {
        if let Some(requested) = self.requested_equalizer()
            && state.model.capabilities().equalizer_write
        {
            let expected = state.model.equalizer_expected_state(requested);
            if !state.equalizer_write_available() || !state.reports_equalizer_channels(expected) {
                return Err(DispatchError::EqualizerUnavailable);
            }
        }
        match self {
            Self::SetButtonAction {
                button,
                gesture,
                action,
            } => state
                .button_write(button, gesture, action)
                .map(|_| ())
                .map_err(|_| DispatchError::ButtonsUnavailable),
            Self::ResetButtons => state
                .button_reset()
                .map_err(|_| DispatchError::ButtonsUnavailable),
            Self::SetTouchTone(_) if state.touch_tone.is_none() => {
                Err(DispatchError::TouchToneUnavailable)
            }
            Self::SetWearingDetection(_) if state.wearing_detection.is_none() => {
                Err(DispatchError::WearingDetectionUnavailable)
            }
            Self::SetAmbientSoundModeCycle(_) if state.ambient_sound_mode_cycle.is_none() => {
                Err(DispatchError::AmbientSoundModeCycleUnavailable)
            }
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
    /// The action half a read-back must report for a button write.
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
    /// An auto power off value change.
    AutoPowerOff(AutoPowerOffSetting),
    /// One button's action change.
    ButtonAction {
        /// The earbud whose button changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The requested action id.
        action: u8,
    },
    /// The reset-buttons action, accepted by the device acknowledgement only.
    ResetButtons,
    /// A touch-tone flag change.
    TouchTone(bool),
    /// A wearing-detection flag change.
    WearingDetection(bool),
    /// An ambient sound mode cycle change.
    AmbientSoundModeCycle(SoundModeCycle),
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
            Self::AutoPowerOff(_) => AUTO_POWER_OFF_COMMAND,
            Self::ButtonAction { .. } => BUTTON_CONFIGURATION_COMMAND,
            Self::ResetButtons => BUTTON_RESET_COMMAND,
            Self::TouchTone(_) => TOUCH_TONE_COMMAND,
            Self::WearingDetection(_) => WEARING_DETECTION_COMMAND,
            Self::AmbientSoundModeCycle(_) => SOUND_MODE_CYCLE_COMMAND,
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
            Self::AmbientMode(mode) if state.model == ModelDriver::A3062 => {
                state.a3062_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode) => state.ambient_sound_mode_write(mode)?.to_vec(),
            Self::GamingMode(enabled) => state.gaming_mode_write(enabled)?.to_vec(),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::ButtonAction {
                button,
                gesture,
                action,
            } => {
                let write = state.button_write(button, gesture, action)?;
                resolved.expected_button = Some(write.expected());
                write.body().to_vec()
            }
            Self::ResetButtons => {
                state.button_reset()?;
                Vec::new()
            }
            Self::TouchTone(enabled) => state.touch_tone_write(enabled)?.to_vec(),
            Self::WearingDetection(enabled) => state.wearing_detection_write(enabled)?.to_vec(),
            Self::AmbientSoundModeCycle(cycle) => {
                state.ambient_sound_mode_cycle_write(cycle)?.to_vec()
            }
            Self::Equalizer { requested, .. } => {
                state.model.equalizer_write_body(requested, raw_state)?
            }
        };
        Ok(resolved)
    }

    /// Whether the fresh state can support this write, before any frame is sent.
    ///
    /// The equalizer is unavailable with one earbud, and a stereo write needs a
    /// state that reports every channel it changes.
    pub(crate) fn write_admission(self, state: DeviceState) -> Option<ModelError> {
        match self {
            Self::Equalizer { expected, .. } => {
                if !state.equalizer_write_available() || !state.reports_equalizer_channels(expected)
                {
                    return Some(ModelError::EqualizerUnavailable);
                }
                None
            }
            Self::ButtonAction {
                button,
                gesture,
                action,
            } => state.button_write(button, gesture, action).err(),
            Self::ResetButtons => state.button_reset().err(),
            Self::TouchTone(enabled) => state.touch_tone_write(enabled).err(),
            Self::WearingDetection(enabled) => state.wearing_detection_write(enabled).err(),
            Self::AmbientSoundModeCycle(cycle) => state.ambient_sound_mode_cycle_write(cycle).err(),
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
            Self::AutoPowerOff(_) => expected_auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::ButtonAction { .. } => {
                expected_button.is_some_and(|expected| expected.matches(state))
            }
            // The reset has no readable setting and is accepted by the
            // acknowledgement only; a state read never confirms it.
            Self::ResetButtons => false,
            Self::TouchTone(enabled) => state.touch_tone == Some(enabled),
            Self::WearingDetection(enabled) => state.wearing_detection == Some(enabled),
            Self::AmbientSoundModeCycle(cycle) => state.ambient_sound_mode_cycle == Some(cycle),
            // Every channel the write changes must report the requested curve.
            // The single-channel families confirm through the first channel.
            Self::Equalizer { expected, .. } => {
                expected
                    .left
                    .is_none_or(|left| state.equalizer_left == Some(left))
                    && expected
                        .right
                        .is_none_or(|right| state.equalizer_right == Some(right))
            }
        }
    }

    /// Whether only a matching empty acknowledgement accepts this target.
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
    /// after a missed acknowledgement reports [`CommandError::Unconfirmed`].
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
    /// The confirmed state cannot report an equalizer write: the earbuds are not
    /// connected to each other, or a channel the write changes is not reported.
    #[error("the equalizer cannot be confirmed in the current device state")]
    EqualizerUnavailable,
    /// The confirmed state cannot report a button action write.
    #[error("the button cannot be confirmed in the current device state")]
    ButtonsUnavailable,
    /// The confirmed state does not report the touch-tone flag.
    #[error("the touch-tone flag is not reported by the current device state")]
    TouchToneUnavailable,
    /// The confirmed state does not report the wearing-detection flag.
    #[error("the wearing-detection flag is not reported by the current device state")]
    WearingDetectionUnavailable,
    /// The confirmed state does not report the ambient sound mode cycle.
    #[error("the ambient sound mode cycle is not reported by the current device state")]
    AmbientSoundModeCycleUnavailable,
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
    /// The read-back did not report the requested action in the changed half.
    #[error(
        "button action did not match the device read-back (button {button:?} {gesture:?}, requested {requested}, observed {observed:?})"
    )]
    ButtonActionMismatch {
        /// The button the command wrote.
        button: Button,
        /// The press gesture the command wrote.
        gesture: Gesture,
        /// The action id requested by the command.
        requested: u8,
        /// The action id reported for the changed half, if the state reports it.
        observed: Option<u8>,
    },
    /// The read-back did not match the requested touch-tone flag.
    #[error(
        "touch tone did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    TouchToneMismatch {
        /// The flag requested by the command.
        requested: bool,
        /// The flag reported by the device, if it reported a recognized one.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested wearing-detection flag.
    #[error(
        "wearing detection did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    WearingDetectionMismatch {
        /// The flag requested by the command.
        requested: bool,
        /// The flag reported by the device, if it reported a recognized one.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested ambient sound mode cycle.
    #[error(
        "ambient sound mode cycle did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    AmbientSoundModeCycleMismatch {
        /// The cycle requested by the command.
        requested: SoundModeCycle,
        /// The cycle reported by the device, if it reported a recognized one.
        observed: Option<SoundModeCycle>,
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
    /// The device did not confirm the command.
    ///
    /// A write may have reached the device without its read-back matching, or a
    /// device action without a readable setting may have missed its
    /// acknowledgement. Such a command is never reported as applied.
    #[error("device action could not be confirmed: {0}")]
    Unconfirmed(SessionError),
    /// An error ended the session before the write was attempted.
    #[error(transparent)]
    Session(#[from] SessionError),
}

/// Confirmed result for an accepted command.
pub type CommandResult = Result<CommandOutcome, CommandError>;
