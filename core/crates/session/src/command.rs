use openscl4_models::{
    ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND, AUTO_POWER_OFF_COMMAND, AUTO_POWER_OFF_DURATION_COUNT,
    AutoPowerOff, AutoPowerOffSetting, BUTTON_COMMAND, BUTTON_ENABLED_COMMAND, Button,
    ButtonExpectation, Capabilities, EqualizerSetting, ExtendedSoundModeSetting,
    ExtendedSoundModes, IMMERSIVE_EXPERIENCE_COMMAND, ImmersiveExperience, ModelError,
    MultiSceneNoiseCanceling, NoiseCancelingMode, RESET_BUTTONS_COMMAND, SOUND_MODE_COMMAND,
    TransparencyMode, TransportationMode,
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
    /// Set a write-only action that the state does not report back.
    SetImmersiveExperience(ImmersiveExperience),
    /// Set the transparency sub-mode of the measured extended sound modes.
    SetTransparencyMode(TransparencyMode),
    /// Set the noise-canceling sub-mode.
    SetNoiseCancelingMode(NoiseCancelingMode),
    /// Set the manual noise-canceling level.
    SetManualNoiseCanceling(u8),
    /// Set the transportation scenario of the Liberty 4 NC.
    SetTransportationMode(TransportationMode),
    /// Set the multi-scene scenario of the P40i.
    SetMultiSceneNoiseCanceling(MultiSceneNoiseCanceling),
    /// Set the wind-noise suppression flag.
    SetWindNoiseSuppression(bool),
    /// Set the environment-detection flag of the Liberty 4 NC.
    SetEnvironmentDetection(bool),
    /// Set the P40i ear-canal ANC flag.
    SetAncPersonalizedToEarCanal(bool),
    /// Change one button's action; none disables the button.
    SetButtonAction {
        /// The button whose action changes.
        button: Button,
        /// The action id to apply, or none to disable the button.
        action: Option<u8>,
    },
    /// Reset every button action to the device defaults.
    ResetButtons,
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
            Self::SetAutoPowerOff(AutoPowerOffSetting::Enabled(index))
                if !capabilities.auto_power_off_write || index >= AUTO_POWER_OFF_DURATION_COUNT =>
            {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetAutoPowerOff(_) if !capabilities.auto_power_off_write => {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetImmersiveExperience(_) if !capabilities.immersive_experience_write => {
                Err(ModelError::InvalidImmersiveExperienceWrite)
            }
            Self::SetTransparencyMode(value) => {
                self.extended_submode(device, ExtendedSoundModeSetting::Transparency(value))
            }
            Self::SetNoiseCancelingMode(value) => {
                self.extended_submode(device, ExtendedSoundModeSetting::NoiseCanceling(value))
            }
            Self::SetManualNoiseCanceling(level) => self.extended_submode(
                device,
                ExtendedSoundModeSetting::ManualNoiseCanceling(level),
            ),
            Self::SetTransportationMode(value) => {
                self.extended_submode(device, ExtendedSoundModeSetting::Transportation(value))
            }
            Self::SetMultiSceneNoiseCanceling(value) => {
                self.extended_submode(device, ExtendedSoundModeSetting::MultiScene(value))
            }
            Self::SetWindNoiseSuppression(enabled) => self.extended_submode(
                device,
                ExtendedSoundModeSetting::WindNoiseSuppression(enabled),
            ),
            Self::SetEnvironmentDetection(enabled) => self.extended_submode(
                device,
                ExtendedSoundModeSetting::EnvironmentDetection(enabled),
            ),
            Self::SetAncPersonalizedToEarCanal(enabled) => device
                .anc_personalized_to_ear_canal_write(enabled)
                .map(|_| ()),
            Self::SetButtonAction { button, action } => {
                device.button_write(button, action).map(|_| ())
            }
            Self::ResetButtons => device.button_reset(),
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
            _ => Ok(()),
        }
    }

    /// Whether accepting this command replaces a deferred live-equalizer value.
    pub(crate) fn replaces_pending_equalizer(self) -> bool {
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
    }

    /// Validates one extended sound-mode field against the confirmed state.
    fn extended_submode(
        self,
        device: DeviceState,
        setting: ExtendedSoundModeSetting,
    ) -> Result<(), ModelError> {
        device.extended_submode_write(setting).map(|_| ())
    }
}

/// A requested write resolved against a fresh state response.
pub struct ResolvedWrite {
    /// The command body to transmit.
    pub body: Vec<u8>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The button status half a read-back must report for a button write.
    pub expected_button: Option<ButtonExpectation>,
    /// The second legacy frame of a two-frame button operation, when needed.
    pub secondary: Option<([u8; 2], [u8; 3])>,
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
    /// A write-only immersive-experience change.
    ImmersiveExperience(ImmersiveExperience),
    /// An equalizer curve change.
    Equalizer(EqualizerSetting),
    /// One extended sound-mode sub-mode change.
    ExtendedSoundMode(ExtendedSoundModeSetting),
    /// The P40i ear-canal ANC flag change.
    AncPersonalized(bool),
    /// One button's action change.
    ButtonAction {
        /// The button whose action changes.
        button: Button,
        /// The requested action id, or none to disable the button.
        action: Option<u8>,
    },
    /// The reset-buttons action.
    ResetButtons,
}

impl WriteTarget {
    /// The wire command that carries this write for the selected model.
    pub(crate) fn command(self, model: ModelDriver) -> [u8; 2] {
        match self {
            Self::SoundMode(_) | Self::AmbientMode(_) => SOUND_MODE_COMMAND,
            Self::GamingMode(_) => model.gaming_mode_command(),
            Self::AutoPowerOff(_) => AUTO_POWER_OFF_COMMAND,
            Self::ImmersiveExperience(_) => IMMERSIVE_EXPERIENCE_COMMAND,
            Self::Equalizer(_) => model.equalizer_command(),
            Self::ExtendedSoundMode(_) => SOUND_MODE_COMMAND,
            Self::AncPersonalized(_) => ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND,
            Self::ButtonAction { .. } => BUTTON_COMMAND,
            Self::ResetButtons => RESET_BUTTONS_COMMAND,
        }
    }

    /// Whether the device confirms this write with an acknowledgement only.
    ///
    /// The measured P40i state does not report the immersive experience, so a
    /// matching acknowledgement is the confirmation the legacy driver accepts.
    pub(crate) fn is_ack_only(self) -> bool {
        matches!(self, Self::ImmersiveExperience(_))
    }

    /// Whether a matching acknowledgement is required and no value is compared.
    ///
    /// The button reset has no measured post-reset state; the legacy driver
    /// accepts the action from the matching acknowledgement and then refreshes
    /// the state.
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
            expected_button: None,
            secondary: None,
        };
        resolved.body = match self {
            Self::SoundMode(setting) => state.sound_mode_write(setting)?.bytes().to_vec(),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3028 | ModelDriver::A3029) =>
            {
                state.family_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3947 | ModelDriver::A3955) =>
            {
                state.extended_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode) => state.ambient_sound_mode_write(mode)?.to_vec(),
            Self::GamingMode(enabled) => state.gaming_mode_write(enabled)?.to_vec(),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::ImmersiveExperience(experience) => {
                state.immersive_experience_write(experience)?.to_vec()
            }
            Self::ExtendedSoundMode(setting) => state.extended_submode_write(setting)?.to_vec(),
            Self::AncPersonalized(enabled) => {
                state.anc_personalized_to_ear_canal_write(enabled)?.to_vec()
            }
            Self::ButtonAction { button, action } => {
                let write = state.button_write(button, action)?;
                resolved.expected_button = Some(write.expected());
                resolved.secondary = write.enabled().map(|body| (BUTTON_ENABLED_COMMAND, body));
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
            // An acknowledgement-only write never reaches read-back confirmation.
            Self::ImmersiveExperience(_) => false,
            // A stereo write needs both channels to report the requested curve.
            Self::Equalizer(setting) => state.equalizer_matches(setting),
            Self::ExtendedSoundMode(setting) => state.extended_submode_matches(setting),
            Self::AncPersonalized(enabled) => state.anc_personalized_to_ear_canal_matches(enabled),
            Self::ButtonAction { button, .. } => {
                expected_button.is_some_and(|expected| state.button_write_matches(button, expected))
            }
            // The reset has no expected post-reset value; the acknowledgement
            // confirms it and the following state read publishes the snapshot.
            Self::ResetButtons => true,
        }
    }
}

/// Outcome backed by a device response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    /// A read-back confirmed the requested value.
    Applied(DeviceState),
    /// The device acknowledged a write whose value its state does not report.
    ///
    /// The snapshot is the last confirmed state at acceptance; no fresh
    /// read-back exists for this action.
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
    /// The equalizer is unavailable in the reported TWS state.
    #[error("the equalizer is unavailable while the earbuds are not both connected")]
    UnavailableEqualizer,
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
    /// The read-back did not match the requested extended sub-mode value.
    #[error(
        "extended sound mode did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    ExtendedSoundModeMismatch {
        /// The sub-mode requested by the command.
        requested: ExtendedSoundModeSetting,
        /// The extended fields reported by the device, if it reported them.
        observed: Option<ExtendedSoundModes>,
    },
    /// The read-back did not match the requested ear-canal ANC flag.
    #[error(
        "ear-canal ANC did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    AncPersonalizedMismatch {
        /// The requested flag.
        requested: bool,
        /// The flag reported by the device, if it reported one.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested button action.
    #[error(
        "button action did not match the device read-back (button {button:?}, requested {requested:?}, observed {observed:?})"
    )]
    ButtonMismatch {
        /// The button that was written.
        button: Button,
        /// The requested action id, or none to disable the button.
        requested: Option<u8>,
        /// The action reported for the written TWS half, if one was reported.
        observed: Option<u8>,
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
