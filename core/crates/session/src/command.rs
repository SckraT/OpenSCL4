use openscl4_models::{
    A3116_VOICE_PROMPT_READ_COMMAND, AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff,
    AutoPowerOffSetting, BUTTON_CONFIGURATION_COMMAND, BUTTON_RESET_COMMAND, Button,
    ButtonExpectation, Capabilities, EqualizerSetting, GAMING_MODE_COMMAND, Gesture, ModelError,
    SOUND_MODE_COMMAND,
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
    /// Change one button gesture's action for the earbuds currently in use.
    ///
    /// The action id must be one the model's legacy action table offers. The
    /// write replaces the half of the action byte the reported TWS status
    /// selects and keeps the neighbouring half as the device reported it.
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
    /// Set the auto power off value on a device that reports its extra fields.
    SetAutoPowerOff(AutoPowerOffSetting),
    /// Set the reported volume on a model that carries it in its state.
    SetVolume(u8),
    /// Enable or disable voice prompts on a model with the targeted flag.
    SetVoicePrompt(bool),
    /// Power the device off. There is no readable state to confirm the result.
    PowerOff,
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
            Self::SetAmbientSoundMode(mode)
                if !capabilities.ambient_sound_mode_write || !model.supports_ambient_mode(mode) =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetGamingMode(_) if !capabilities.gaming_mode_write => {
                Err(ModelError::InvalidGamingModeWrite)
            }
            Self::SetButtonAction {
                button: _,
                gesture,
                action,
            } if !capabilities.button_configuration_write
                || !model.button_gesture_supported(gesture)
                || !model.button_action_supported(action) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::ResetButtons if !capabilities.button_reset => Err(ModelError::InvalidButtonReset),
            Self::SetAutoPowerOff(AutoPowerOffSetting::Enabled(index))
                if !capabilities.auto_power_off_write || index >= AUTO_POWER_OFF_DURATION_COUNT =>
            {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetAutoPowerOff(_) if !capabilities.auto_power_off_write => {
                Err(ModelError::InvalidAutoPowerOffWrite)
            }
            Self::SetVolume(volume)
                if !capabilities.volume_write || !model.volume_is_writable(volume) =>
            {
                Err(ModelError::InvalidVolumeWrite)
            }
            Self::SetVoicePrompt(_) if !capabilities.voice_prompt_write => {
                Err(ModelError::InvalidVoicePromptWrite)
            }
            Self::PowerOff if !capabilities.power_off => Err(ModelError::InvalidPowerOffAction),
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
            Self::PowerOff
            | Self::SetSoundMode(_)
            | Self::SetAmbientSoundMode(_)
            | Self::SetGamingMode(_)
            | Self::SetButtonAction { .. }
            | Self::ResetButtons
            | Self::SetAutoPowerOff(_)
            | Self::SetVolume(_)
            | Self::SetVoicePrompt(_)
            | Self::ApplyQuickPreset(_) => Ok(()),
        }
    }

    /// Whether accepting this command replaces a deferred live-equalizer value.
    pub(crate) fn replaces_pending_equalizer(self) -> bool {
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
    }

    /// Rejects a command the current confirmed state cannot confirm.
    ///
    /// The equalizer is unavailable with one earbud, and a button whose action
    /// would need the separate `04 83` enabled frame cannot be expressed by the
    /// one-write contract. The button and equalizer checks run again on the
    /// fresh state read before the write, because the state can change between
    /// the dispatch and the transmission.
    pub(crate) fn check_state(self, state: DeviceState) -> Result<(), DispatchError> {
        if self.requested_equalizer().is_some() && !state.equalizer_write_available() {
            return Err(DispatchError::EqualizerUnavailable);
        }
        match self {
            Self::SetButtonAction {
                button,
                gesture,
                action,
            } => match state.button_write(button, gesture, action) {
                Ok(_) => Ok(()),
                Err(ModelError::ButtonUnavailable) => Err(DispatchError::ButtonsUnavailable),
                // An unknown id is rejected by `validate` before any frame.
                Err(_) => Ok(()),
            },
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

/// A requested write resolved against a fresh state response.
pub struct ResolvedWrite {
    /// The wire requests to transmit, in order.
    pub requests: Vec<([u8; 2], Vec<u8>)>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The curve a read-back must report on each equalizer channel.
    pub expected_equalizer: Option<[Option<EqualizerSetting>; 2]>,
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
    /// A volume change.
    Volume(u8),
    /// A voice prompt flag change.
    VoicePrompt(bool),
    /// The power off action.
    PowerOff,
    /// An equalizer curve change.
    Equalizer(EqualizerSetting),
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
}

impl WriteTarget {
    /// Whether this write is an action without a readable confirmation.
    pub(crate) fn is_action(self) -> bool {
        matches!(self, Self::PowerOff)
    }

    /// The command whose response confirms the write.
    pub(crate) fn read_back_command(self, model: ModelDriver) -> [u8; 2] {
        match self {
            Self::VoicePrompt(_) => A3116_VOICE_PROMPT_READ_COMMAND,
            Self::SoundMode(_)
            | Self::AmbientMode(_)
            | Self::GamingMode(_)
            | Self::AutoPowerOff(_)
            | Self::Volume(_)
            | Self::PowerOff
            | Self::Equalizer(_)
            | Self::ButtonAction { .. }
            | Self::ResetButtons => model.state_command(),
        }
    }

    /// The equalizer curve this write changes, if it changes one.
    pub(crate) fn requested_equalizer(self) -> Option<EqualizerSetting> {
        match self {
            Self::Equalizer(setting) => Some(setting),
            _ => None,
        }
    }

    /// Builds the write requests from a fresh state response and its raw bytes.
    ///
    /// The equalizer write echoes the state's hear-id fields, so it needs the
    /// raw response next to the decoded one.
    pub(crate) fn write_body(
        self,
        state: DeviceState,
        raw_state: &[u8],
    ) -> Result<ResolvedWrite, ModelError> {
        let mut resolved = ResolvedWrite {
            requests: Vec::new(),
            expected_auto_power_off: None,
            expected_equalizer: None,
            expected_button: None,
        };
        let request = |command: [u8; 2], body: Vec<u8>| vec![(command, body)];
        resolved.requests = match self {
            Self::SoundMode(setting) => request(
                SOUND_MODE_COMMAND,
                state.sound_mode_write(setting)?.bytes().to_vec(),
            ),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3028 | ModelDriver::A3029) =>
            {
                request(
                    SOUND_MODE_COMMAND,
                    state.family_sound_mode_write(mode)?.to_vec(),
                )
            }
            Self::AmbientMode(mode) => {
                request(SOUND_MODE_COMMAND, state.ambient_sound_mode_write(mode)?)
            }
            Self::GamingMode(enabled) => request(
                GAMING_MODE_COMMAND,
                state.gaming_mode_write(enabled)?.to_vec(),
            ),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                request(write.command(), write.body().to_vec())
            }
            Self::Volume(volume) => {
                let (command, body) = state.volume_write(volume)?;
                request(command, body)
            }
            Self::VoicePrompt(enabled) => {
                let (command, body) = state.voice_prompt_write(enabled)?;
                request(command, body)
            }
            Self::PowerOff => {
                let (command, body) = state.power_off_request()?;
                request(command, body)
            }
            Self::Equalizer(setting) => {
                resolved.expected_equalizer =
                    Some(state.model.equalizer_expected_channels(setting));
                state.model.equalizer_write_requests(setting, raw_state)?
            }
            Self::ButtonAction {
                button,
                gesture,
                action,
            } => {
                let write = state.button_write(button, gesture, action)?;
                resolved.expected_button = Some(write.expected());
                request(BUTTON_CONFIGURATION_COMMAND, write.body().to_vec())
            }
            Self::ResetButtons => {
                state.button_reset()?;
                request(BUTTON_RESET_COMMAND, Vec::new())
            }
        };
        Ok(resolved)
    }

    /// Whether the confirmed state already carries this write's requested value.
    pub(crate) fn matches(
        self,
        state: DeviceState,
        expected_auto_power_off: Option<AutoPowerOff>,
        expected_equalizer: Option<[Option<EqualizerSetting>; 2]>,
        expected_button: Option<ButtonExpectation>,
    ) -> bool {
        match self {
            Self::SoundMode(setting) => state.sound_mode_setting() == Some(setting),
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected_auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::Volume(volume) => state.volume == Some(volume),
            Self::VoicePrompt(enabled) => state.voice_prompt == Some(enabled),
            Self::Equalizer(_) => {
                expected_equalizer.is_some_and(|expected| state.equalizer_matches(expected))
            }
            Self::ButtonAction { .. } => {
                expected_button.is_some_and(|expected| state.button_write_matches(expected))
            }
            // The power off action has no readable state; its acknowledgement
            // completes the command instead of a read-back.
            Self::PowerOff => false,
            // The reset has no readable setting and is accepted by the device
            // acknowledgement only; a state read never confirms it.
            Self::ResetButtons => false,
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
    /// The device acknowledged an action that has no readable confirmation.
    ///
    /// Only a received acknowledgement produces this outcome: a state read
    /// after a missed acknowledgement reports [`CommandError::Unconfirmed`].
    /// The snapshot is the last state confirmed before the action (a power
    /// off), or the fresh state read after the acknowledgement (a button reset).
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
    /// The confirmed TWS state does not admit an equalizer write.
    #[error("the equalizer is unavailable in the current TWS state")]
    EqualizerUnavailable,
    /// The confirmed state cannot support a single-frame button action write.
    #[error("the button action cannot be confirmed in the current device state")]
    ButtonsUnavailable,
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
    /// The read-back did not report the requested action in the changed half.
    #[error(
        "button action did not match the device read-back (button {button:?} {gesture:?}, requested {requested}, observed {observed:?})"
    )]
    ButtonActionMismatch {
        /// The earbud whose button was written.
        button: Button,
        /// The press gesture that was written.
        gesture: Gesture,
        /// The action id requested by the command.
        requested: u8,
        /// The action id reported for the changed half, if the state reports it.
        observed: Option<u8>,
    },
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
    /// The read-back did not match the requested volume.
    #[error(
        "volume did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    VolumeMismatch {
        /// The volume requested by the command.
        requested: u8,
        /// The volume reported by the device, if it reported one.
        observed: Option<u8>,
    },
    /// The targeted read-back did not match the requested voice prompt flag.
    #[error(
        "voice prompt did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    VoicePromptMismatch {
        /// The flag requested by the command.
        requested: bool,
        /// The flag reported by the device, if it reported one.
        observed: Option<bool>,
    },
    /// The power off action was not acknowledged by the device.
    #[error("power off was not acknowledged by the device")]
    PowerOffUnconfirmed,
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
