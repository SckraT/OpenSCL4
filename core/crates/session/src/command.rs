use openscl4_models::{
    AUTO_POWER_OFF_COMMAND, AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff, AutoPowerOffSetting,
    BUTTON_CONFIGURATION_COMMAND, BUTTON_RESET_COMMAND, Button, ButtonExpectation, Capabilities,
    EqualizerSetting, GAMING_MODE_COMMAND, Gesture, ModelError, SOUND_MODE_COMMAND,
    TOUCH_TONE_COMMAND, WEARING_DETECTION_COMMAND,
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
    pub(crate) fn first_field(self) -> Option<(WriteTarget, Self)> {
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
        if let Some(setting) = self.equalizer {
            return Some((
                WriteTarget::Equalizer(setting),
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
    /// Enable or disable wearing detection on a model that reports the flag.
    SetWearingDetection(bool),
    /// Enable or disable the touch tone on a supported device.
    SetTouchTone(bool),
    /// Change one button gesture's action for the earbuds currently in use.
    ///
    /// The operation is admitted only for a model whose legacy driver registers
    /// the button setting. No pilot model does: the A3031 legacy driver parses
    /// the six statuses read-only, so its command is refused with a typed
    /// [`ModelError::InvalidButtonWrite`] before a frame. When admitted, the
    /// action id must be one the model's legacy table offers; the write changes
    /// the half of the action byte the reported TWS status selects and keeps the
    /// other half as the device reported it.
    SetButtonAction {
        /// The earbud whose button changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The action id from the model's legacy action table.
        action: u8,
    },
    /// Reset every button action to the device defaults.
    ///
    /// The operation is admitted only for a model whose legacy driver registers
    /// the reset module. No pilot model does: the A3031 legacy driver registers
    /// neither button setting, so its reset is refused with a typed
    /// [`ModelError::InvalidButtonReset`] before a frame. When admitted, the
    /// action has no readable setting: only a device acknowledgement that
    /// matches the frame accepts it, and a missed acknowledgement is a typed
    /// [`CommandError::Unconfirmed`].
    ResetButtons,
    /// Apply the enabled fields of one quick preset, one write at a time.
    ApplyQuickPreset(QuickPresetValues),
}

impl SessionCommand {
    /// Whether the command can be accepted against the current confirmed state.
    ///
    /// Capabilities select the operations a model implements. A confirmed state
    /// additionally decides whether the requested fields are available now: an
    /// equalizer write needs a reported curve on every written channel, and the
    /// TWS-dependent legacy equalizer is unavailable while an earbud is
    /// disconnected. All requested preset fields are checked before the first
    /// field is written, so an unavailable field cannot leave a partial preset.
    pub(crate) fn validate(self, state: DeviceState) -> Result<(), ModelError> {
        let model = state.model;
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
                if !capabilities.auto_power_off_write || index >= AUTO_POWER_OFF_DURATION_COUNT =>
            {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetAutoPowerOff(_) if !capabilities.auto_power_off_write => {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetWearingDetection(_) if !capabilities.wearing_detection_write => {
                Err(ModelError::InvalidWearingDetectionWrite)
            }
            Self::SetTouchTone(_) if !capabilities.touch_tone_write => {
                Err(ModelError::InvalidTouchToneWrite)
            }
            Self::SetTouchTone(enabled) => state.touch_tone_write(enabled).map(|_| ()),
            Self::SetButtonAction { .. } if !capabilities.button_configuration_write => {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::SetButtonAction {
                button,
                gesture,
                action,
            } => state.button_write(button, gesture, action).map(|_| ()),
            Self::ResetButtons if !capabilities.button_reset => Err(ModelError::InvalidButtonReset),
            Self::ApplyQuickPreset(preset) if preset.mode_unsupported(capabilities) => {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::ApplyQuickPreset(preset)
                if preset.equalizer.is_some_and(|setting| {
                    !model.equalizer_is_writable(setting) || !state.equalizer_write_available()
                }) =>
            {
                Err(ModelError::InvalidEqualizerWrite)
            }
            _ => Ok(()),
        }
    }

    /// Whether accepting this command replaces a deferred live-equalizer value.
    pub(crate) fn replaces_pending_equalizer(self) -> bool {
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
    }
}

/// A requested write resolved against a fresh state response.
pub struct ResolvedWrite {
    /// The command body to transmit.
    pub body: Vec<u8>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The half of the button action byte a read-back must report.
    pub expected_button_action: Option<ButtonExpectation>,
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
    /// A wearing-detection flag change.
    WearingDetection(bool),
    /// A touch-tone flag change.
    TouchTone(bool),
    /// One button gesture's action change.
    ButtonAction {
        /// The earbud whose button changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The requested action id from the model's legacy table.
        action: u8,
    },
    /// The reset-buttons action, confirmed by the device acknowledgement.
    ResetButtons,
    /// An equalizer curve change.
    Equalizer(EqualizerSetting),
}

impl WriteTarget {
    /// The wire command that carries this write for the selected model.
    pub(crate) fn command(self, model: ModelDriver) -> [u8; 2] {
        match self {
            Self::SoundMode(_) | Self::AmbientMode(_) => SOUND_MODE_COMMAND,
            Self::GamingMode(_) => GAMING_MODE_COMMAND,
            Self::AutoPowerOff(_) => AUTO_POWER_OFF_COMMAND,
            Self::WearingDetection(_) => WEARING_DETECTION_COMMAND,
            Self::TouchTone(_) => TOUCH_TONE_COMMAND,
            Self::ButtonAction { .. } => BUTTON_CONFIGURATION_COMMAND,
            Self::ResetButtons => BUTTON_RESET_COMMAND,
            Self::Equalizer(_) => model.equalizer_command(),
        }
    }

    /// Whether the legacy driver expects a same-command acknowledgement.
    ///
    /// The flag writes of the shared write pipeline are sent without waiting for
    /// a response and confirmed by the next state read; every other measured
    /// write has a captured acknowledgement.
    pub(crate) fn expects_ack(self) -> bool {
        !matches!(self, Self::WearingDetection(_) | Self::TouchTone(_))
    }

    /// Whether an empty acknowledgement completes this target without a value
    /// read-back. Only actions that have no measured post-action state use it.
    pub(crate) fn confirms_with_ack(self) -> bool {
        matches!(self, Self::ResetButtons)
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
            expected_button_action: None,
        };
        resolved.body = match self {
            Self::SoundMode(setting) => state.sound_mode_write(setting)?.bytes().to_vec(),
            Self::AmbientMode(mode)
                if matches!(
                    state.model,
                    ModelDriver::A3027
                        | ModelDriver::A3030
                        | ModelDriver::A3028
                        | ModelDriver::A3029
                        | ModelDriver::A3031
                ) =>
            {
                state.sound_modes_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode) => state.ambient_sound_mode_write(mode)?.to_vec(),
            Self::GamingMode(enabled) => state.gaming_mode_write(enabled)?.to_vec(),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::WearingDetection(enabled) => state.wearing_detection_write(enabled)?.to_vec(),
            Self::TouchTone(enabled) => state.touch_tone_write(enabled)?.to_vec(),
            Self::ButtonAction {
                button,
                gesture,
                action,
            } => {
                let write = state.button_write(button, gesture, action)?;
                resolved.expected_button_action = Some(write.expected());
                write.body().to_vec()
            }
            Self::ResetButtons => {
                state.button_reset()?;
                Vec::new()
            }
            Self::Equalizer(setting) => state.model.equalizer_write_body(setting, raw_state)?,
        };
        Ok(resolved)
    }

    /// Whether the confirmed state already carries this write's requested value.
    ///
    /// A stereo equalizer write needs the requested curve on both channels; a
    /// single confirmed channel does not confirm the write. A button write
    /// compares the half of the action byte that the write changed.
    pub(crate) fn matches(
        self,
        state: DeviceState,
        expected_auto_power_off: Option<AutoPowerOff>,
        expected_button_action: Option<ButtonExpectation>,
    ) -> bool {
        match self {
            Self::SoundMode(setting) => state.sound_mode_setting() == Some(setting),
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected_auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::WearingDetection(enabled) => state.wearing_detection == Some(enabled),
            Self::TouchTone(enabled) => state.touch_tone == Some(enabled),
            Self::ButtonAction { .. } => expected_button_action
                .is_some_and(|expected| state.button_action(expected) == Some(expected.action())),
            // The reset action has no measured post-reset state; its outcome is
            // confirmed by the device acknowledgement instead.
            Self::ResetButtons => true,
            Self::Equalizer(setting) => state.equalizer_matches(setting),
        }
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
    /// The current device state cannot confirm an equalizer write.
    #[error("the equalizer is unavailable in the current device state")]
    EqualizerUnavailable,
    /// A gain in the live-equalizer curve is outside the writable range.
    #[error("equalizer gain is outside the writable range")]
    InvalidEqualizer,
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
        /// The curve reported for the first channel, if it reported one.
        observed: Option<EqualizerSetting>,
    },
    /// The equalizer field of a model that confirms both stereo channels.
    #[error(
        "equalizer (requested {requested:?}, observed left {observed_left:?}, observed right {observed_right:?})"
    )]
    StereoEqualizer {
        /// The curve requested by the preset field.
        requested: EqualizerSetting,
        /// The curve reported for the first channel.
        observed_left: Option<EqualizerSetting>,
        /// The curve reported for the second channel.
        observed_right: Option<EqualizerSetting>,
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
    /// The device reported a different wearing-detection flag at the confirmation deadline.
    #[error(
        "wearing detection did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    WearingDetectionMismatch {
        /// The requested flag.
        requested: bool,
        /// The last flag reported by the device.
        observed: Option<bool>,
    },
    /// The device reported a different touch-tone flag at the confirmation deadline.
    #[error(
        "touch tone did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    TouchToneMismatch {
        /// The requested flag.
        requested: bool,
        /// The last flag reported by the device, if it reported a recognized one.
        observed: Option<bool>,
    },
    /// The device reported a different button action at the confirmation deadline.
    #[error(
        "button action did not match the device read-back (requested {requested} for {} {}, observed {observed:?})",
        button.code(),
        gesture.code()
    )]
    ButtonMismatch {
        /// The earbud whose button was written.
        button: Button,
        /// The press gesture that was written.
        gesture: Gesture,
        /// The action id that was requested.
        requested: u8,
        /// The action id the written half reports, if it reports a recognized one.
        observed: Option<u8>,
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
    /// A quick-preset field did not confirm; fields confirmed before it stay
    /// applied in the confirmed snapshot.
    #[error("quick preset stopped at a field that did not match the read-back: {field}")]
    PresetMismatch {
        /// The field that did not confirm, with the requested and observed values.
        field: PresetFieldMismatch,
        /// The snapshot with every field confirmed before the failure. It is
        /// boxed because the snapshot is larger than the other failure payloads.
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
        /// The snapshot from the confirmation of the last completed field. It is
        /// boxed because the snapshot is larger than the other failure payloads.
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
