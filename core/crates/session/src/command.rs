use openscl4_models::{
    AUTO_POWER_OFF_COMMAND, AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff, AutoPowerOffSetting,
    Capabilities, DeviceState, EqualizerChannels, EqualizerSetting, ModelError,
    PRESS_SENSITIVITY_COMMAND, SOUND_MODE_COMMAND, SPATIAL_AUDIO_COMMAND, SpatialAudioContentMode,
    SpatialAudioState, SpatialAudioWrite,
};

use crate::{ModelDriver, SessionError, SoundMode, SoundModeSetting};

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
    /// Set the spatial-audio controls on a device that reports them.
    ///
    /// The shared request carries the enabled flag and the model mode; the
    /// driver selects the wire command and preserves the model's content mode.
    SetSpatialAudio(SpatialAudioWrite),
    /// Set the content profile of the spatial-audio stage.
    ///
    /// This is a separate setting from the enabled flag and the stage mode; the
    /// driver keeps those from the fresh state and selects the wire command.
    SetSpatialAudioContent(SpatialAudioContentMode),
    /// Set the earbud press sensitivity on a device that reports it.
    SetPressSensitivity(u8),
    /// Apply the enabled fields of one quick preset, one write at a time.
    ApplyQuickPreset(QuickPresetValues),
}

impl SessionCommand {
    pub(crate) fn validate(self, state: DeviceState) -> Result<(), ModelError> {
        let capabilities = state.model.capabilities();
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
            Self::SetSpatialAudio(_) if !capabilities.spatial_audio_write => {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
            Self::SetSpatialAudioContent(_)
                if !capabilities.spatial_audio_content_write || state.spatial_audio.is_none() =>
            {
                Err(ModelError::InvalidSpatialAudioContentWrite)
            }
            Self::SetPressSensitivity(value)
                if !capabilities.press_sensitivity_write || value > 4 =>
            {
                Err(ModelError::InvalidPressSensitivityWrite)
            }
            Self::ApplyQuickPreset(preset) if preset.mode_unsupported(capabilities) => {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::ApplyQuickPreset(preset)
                if preset
                    .equalizer
                    .is_some_and(|setting| !state.model.equalizer_is_writable(setting)) =>
            {
                Err(ModelError::InvalidEqualizerWrite)
            }
            Self::ApplyQuickPreset(preset)
                if preset.equalizer.is_some() && !state.equalizer_write_available() =>
            {
                Err(ModelError::EqualizerUnavailable)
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
    /// The command the driver selected, when it differs from the target's own.
    pub command: Option<[u8; 2]>,
    /// The command body to transmit.
    pub body: Vec<u8>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The controls a read-back must report for a content-profile write.
    pub expected_spatial_audio: Option<SpatialAudioState>,
    /// The curve each equalizer channel must report after the write.
    pub expected_equalizer: Option<EqualizerChannels>,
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
    /// A spatial-audio controls change.
    SpatialAudio(SpatialAudioWrite),
    /// A spatial-audio content-profile change.
    SpatialAudioContent(SpatialAudioContentMode),
    /// A press sensitivity change.
    PressSensitivity(u8),
    /// An equalizer curve change.
    Equalizer(EqualizerSetting),
}

impl WriteTarget {
    /// The wire command that carries this write for the selected model.
    ///
    /// A driver may select a different command in [`ResolvedWrite::command`].
    pub(crate) fn command(self, model: ModelDriver) -> [u8; 2] {
        match self {
            Self::SoundMode(_) | Self::AmbientMode(_) => SOUND_MODE_COMMAND,
            Self::GamingMode(_) => model.gaming_mode_command(),
            Self::AutoPowerOff(_) => AUTO_POWER_OFF_COMMAND,
            Self::SpatialAudio(_) | Self::SpatialAudioContent(_) => SPATIAL_AUDIO_COMMAND,
            Self::PressSensitivity(_) => PRESS_SENSITIVITY_COMMAND,
            Self::Equalizer(_) => model.equalizer_command(),
        }
    }

    /// Whether this write changes the equalizer and therefore needs it available.
    pub(crate) fn requires_equalizer(self) -> bool {
        matches!(self, Self::Equalizer(_))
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
            command: None,
            body: Vec::new(),
            expected_auto_power_off: None,
            expected_spatial_audio: None,
            expected_equalizer: None,
        };
        resolved.body = match self {
            Self::SoundMode(setting) => state.sound_mode_write(setting)?.bytes().to_vec(),
            Self::AmbientMode(mode) => state.ambient_sound_mode_write(mode)?,
            Self::GamingMode(enabled) => state.gaming_mode_write(enabled)?.to_vec(),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::SpatialAudio(write) => {
                let write = state.spatial_audio_write(write)?;
                resolved.command = Some(write.command());
                write.body().to_vec()
            }
            Self::SpatialAudioContent(content) => {
                let write = state.spatial_audio_content_write(content)?;
                resolved.expected_spatial_audio = Some(write.expected());
                write.body().to_vec()
            }
            Self::PressSensitivity(value) => state.press_sensitivity_write(value)?.to_vec(),
            Self::Equalizer(setting) => {
                let write = state.equalizer_write_body(setting, raw_state)?;
                resolved.expected_equalizer = Some(write.expected());
                write.body().to_vec()
            }
        };
        Ok(resolved)
    }

    /// Whether the confirmed state already carries this write's requested value.
    ///
    /// An equalizer write is confirmed only when every channel the model wrote
    /// reports the expected curve.
    pub(crate) fn matches(
        self,
        state: DeviceState,
        expected_auto_power_off: Option<AutoPowerOff>,
        expected_spatial_audio: Option<SpatialAudioState>,
        expected_equalizer: Option<EqualizerChannels>,
    ) -> bool {
        match self {
            Self::SoundMode(setting) => state.sound_mode_setting() == Some(setting),
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected_auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::SpatialAudio(write) => state.spatial_audio.is_some_and(|observed| {
                observed.enabled == write.enabled && observed.mode == write.mode
            }),
            Self::SpatialAudioContent(_) => {
                expected_spatial_audio.is_some_and(|expected| state.spatial_audio == Some(expected))
            }
            Self::PressSensitivity(value) => state.press_sensitivity == Some(value),
            Self::Equalizer(_) => {
                expected_equalizer.is_some_and(|expected| expected.matches(state))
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
    /// The equalizer cannot be written while the earbuds are not paired.
    #[error("the equalizer is unavailable in the reported connection state")]
    EqualizerUnavailable,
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
    ///
    /// The compact report names the preset of each channel and whether it
    /// matched the expected curve, so a partial stereo response is attributable
    /// without carrying both full curves in every command error.
    #[error(
        "equalizer (requested preset {requested:04X}; first channel {left:?} matched {left_matched}; second channel {right:?} matched {right_matched})"
    )]
    Equalizer {
        /// The preset requested by the write.
        requested: u16,
        /// The preset reported by the first channel, if it reported one.
        left: Option<u16>,
        /// The preset reported by the second channel, if it reported one.
        right: Option<u16>,
        /// Whether the first channel matched its expected curve.
        left_matched: bool,
        /// Whether the second channel matched its expected curve.
        right_matched: bool,
    },
}

/// Failure of an accepted command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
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
    /// The read-back did not match the requested spatial-audio controls.
    #[error(
        "spatial audio did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SpatialAudioMismatch {
        /// The controls requested by the command.
        requested: SpatialAudioWrite,
        /// The controls reported by the device, if it reported recognized ones.
        observed: Option<SpatialAudioState>,
    },
    /// The read-back did not match the requested spatial-audio content profile.
    #[error(
        "spatial audio content did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SpatialAudioContentMismatch {
        /// The content profile requested by the command.
        requested: SpatialAudioContentMode,
        /// The controls reported by the device, if it reported recognized ones.
        observed: Option<SpatialAudioState>,
    },
    /// The read-back did not match the requested press sensitivity.
    #[error(
        "press sensitivity did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    PressSensitivityMismatch {
        /// The value requested by the command.
        requested: u8,
        /// The value reported by the device, if it reported a recognized one.
        observed: Option<u8>,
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
        confirmed: DeviceState,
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
        confirmed: DeviceState,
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
