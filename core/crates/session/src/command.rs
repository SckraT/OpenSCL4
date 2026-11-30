use openscl4_models::{
    AUTO_POWER_OFF_COMMAND, AUTO_POWER_OFF_DURATION_COUNT, AmbientSoundModeCycle, AutoPowerOff,
    AutoPowerOffSetting, BUTTON_CONFIGURATION_COMMAND, Button, ButtonStatus, Capabilities,
    EqualizerSetting, GAMING_MODE_COMMAND, ModelError, SOUND_MODE_COMMAND,
    SOUND_MODE_CYCLE_COMMAND, SoundModeCycle,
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
    /// Change one button's action for the earbuds currently in use.
    ///
    /// The action id must be one the model's legacy registration offers:
    /// A3952 accepts `{0, 1, 2, 3, 4, 5, 6}` for every press kind, while
    /// A3936 and A3968 accept `{0, 1, 2, 3, 4, 5, 6}` on double and long
    /// presses and `{0, 1, 2, 3, 6}` on single presses (A3936 also offers `9`
    /// on double and long presses). `None` disables the button on a model whose
    /// legacy action marks a disabled button with `0x0F`; a model with a
    /// separate enabled byte is refused.
    SetButtonAction {
        /// The button whose action changes.
        button: Button,
        /// The action id to apply, or none to disable the button.
        action: Option<u8>,
    },
    /// Set the ambient sound mode cycle for the currently reported TWS state.
    ///
    /// A model with one shared cycle replaces it. A model with separate TWS
    /// cycles changes the variant of the currently reported TWS state and keeps
    /// the other variant as the device reported it.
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
                if !capabilities.auto_power_off_write || index >= AUTO_POWER_OFF_DURATION_COUNT =>
            {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetAutoPowerOff(_) if !capabilities.auto_power_off_write => {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetButtonAction { button, action }
                if !capabilities.button_configuration_write
                    || action
                        .is_some_and(|action| !model.button_action_supported(button, action)) =>
            {
                Err(ModelError::InvalidButtonWrite)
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

    /// Whether the current device state makes this command unavailable.
    ///
    /// A command rejected here completes with [`CommandError::Unavailable`]
    /// before any frame is sent, so the device setting is preserved. The same
    /// model checks run again on the fresh state read before the write, so a
    /// TWS state that changed after acceptance is refused as well.
    pub(crate) fn unavailable(self, state: DeviceState) -> bool {
        match self {
            Self::SetButtonAction { .. } => {
                // The action half depends on the reported TWS state.
                state.tws_status.is_none() || state.buttons.is_none()
            }
            Self::SetAmbientSoundModeCycle(_) => match state.ambient_sound_mode_cycle {
                None => true,
                Some(AmbientSoundModeCycle::Tws { .. }) => state.tws_status.is_none(),
                Some(AmbientSoundModeCycle::Shared(_)) => false,
            },
            _ => false,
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
    /// The wire command for `body`, when the model chooses it from the state.
    pub command: Option<[u8; 2]>,
    /// A second frame that completes the same operation, with its command.
    pub follow_up: Option<([u8; 2], [u8; 3])>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The button status a read-back must report for a button write.
    pub expected_button: Option<ButtonStatus>,
    /// The cycle a read-back must report for an ambient sound mode cycle write.
    pub expected_cycle: Option<AmbientSoundModeCycle>,
    /// The second equalizer channel a read-back must report for a stereo write.
    pub expected_equalizer_right: Option<EqualizerSetting>,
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
        /// The button whose action changes.
        button: Button,
        /// The requested action id, or none to disable the button.
        action: Option<u8>,
    },
    /// An ambient sound mode cycle change.
    AmbientSoundModeCycle(SoundModeCycle),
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
            Self::ButtonAction { .. } => BUTTON_CONFIGURATION_COMMAND,
            Self::AmbientSoundModeCycle(_) => SOUND_MODE_CYCLE_COMMAND,
            Self::Equalizer(_) => model.equalizer_command(),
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
            command: None,
            follow_up: None,
            expected_auto_power_off: None,
            expected_button: None,
            expected_cycle: None,
            expected_equalizer_right: None,
        };
        resolved.body = match self {
            Self::SoundMode(setting) => state.sound_mode_write(setting)?.bytes().to_vec(),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3028 | ModelDriver::A3029) =>
            {
                state.family_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode)
                if matches!(
                    state.model,
                    ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
                ) =>
            {
                state.dual_sound_mode_write(mode)?
            }
            Self::AmbientMode(mode) => state.ambient_sound_mode_write(mode)?.to_vec(),
            Self::GamingMode(enabled) => state.gaming_mode_write(enabled)?.to_vec(),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::ButtonAction { button, action } => {
                let write = state.button_write(button, action)?;
                resolved.command = Some(write.command);
                resolved.follow_up = write.follow_up.map(|frame| (frame.command, frame.body));
                resolved.expected_button = Some(write.expected);
                write.body.to_vec()
            }
            Self::AmbientSoundModeCycle(cycle) => {
                let write = state.ambient_sound_mode_cycle_write(cycle)?;
                resolved.expected_cycle = Some(write.expected);
                write.body.to_vec()
            }
            Self::Equalizer(setting) => {
                let body = state.model.equalizer_write_body(setting, raw_state)?;
                if state.model.equalizer_write_is_stereo() {
                    resolved.expected_equalizer_right = Some(setting);
                }
                body
            }
        };
        Ok(resolved)
    }

    /// Whether the confirmed state already carries this write's requested value.
    pub(crate) fn matches(
        self,
        state: DeviceState,
        expected_auto_power_off: Option<AutoPowerOff>,
        expected_button: Option<ButtonStatus>,
        expected_cycle: Option<AmbientSoundModeCycle>,
        expected_equalizer_right: Option<EqualizerSetting>,
    ) -> bool {
        match self {
            Self::SoundMode(setting) => state.sound_mode_setting() == Some(setting),
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected_auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::ButtonAction { button, .. } => expected_button
                .is_some_and(|expected| state.button_write_matches(button, expected) == Some(true)),
            Self::AmbientSoundModeCycle(_) => expected_cycle
                .is_some_and(|expected| state.ambient_sound_mode_cycle_matches(expected)),
            Self::Equalizer(setting) => {
                state.equalizer == Some(setting)
                    && expected_equalizer_right
                        .is_none_or(|right| state.equalizer_right == Some(right))
            }
        }
    }
}

/// Outcome backed by a device response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    /// A read-back confirmed the requested value.
    Applied(DeviceState),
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
    /// The read-back did not match the requested button action.
    #[error(
        "button action did not match the device read-back (button {button:?}, requested {requested:?}, observed {observed:?})"
    )]
    ButtonMismatch {
        /// The button whose action was requested.
        button: Button,
        /// The requested action id, or none for a disable request.
        requested: Option<u8>,
        /// The action reported by the device, if it reported a recognized one.
        observed: Option<u8>,
    },
    /// The read-back did not report the expected ambient sound mode cycle.
    #[error(
        "ambient sound mode cycle did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    AmbientSoundModeCycleMismatch {
        /// The cycle requested by the command.
        requested: SoundModeCycle,
        /// The cycle reported by the device, if it reported a recognized one.
        observed: Option<AmbientSoundModeCycle>,
    },
    /// The current device state makes the requested setting unavailable.
    #[error("the requested setting is unavailable in the current device state")]
    Unavailable,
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
