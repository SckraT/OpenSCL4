use openscl4_models::{
    AUTO_POWER_OFF_COMMAND, AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff, AutoPowerOffSetting,
    Capabilities, EqualizerSetting, GAMING_MODE_COMMAND, ModelError, SOUND_MODE_COMMAND,
    d1301::{
        self, Alarm, AutoStopTimer, AutoStopTimerSetting, D1301Setting, ListeningMode,
        PostSleepAudio,
    },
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

/// One requested alarm-list change.
///
/// The alarm list is not part of the confirmed device snapshot: a change is
/// confirmed by a fresh `14 01` list, and the result is the confirmed list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlarmChange {
    /// Create or replace one alarm record.
    Set(Alarm),
    /// Delete the alarm with this id.
    Delete(u8),
}

impl AlarmChange {
    /// The write command that carries this change.
    pub(crate) const fn command(self) -> [u8; 2] {
        match self {
            Self::Set(_) => d1301::SET_ALARM_COMMAND,
            Self::Delete(_) => d1301::DELETE_ALARM_COMMAND,
        }
    }

    /// The write body that carries this change.
    pub(crate) fn write_body(self) -> Vec<u8> {
        match self {
            Self::Set(alarm) => d1301::set_alarm_body(&alarm).to_vec(),
            Self::Delete(id) => d1301::delete_alarm_body(id).to_vec(),
        }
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
    /// Set the current listening mode of a D1301.
    SetListeningMode(ListeningMode),
    /// Set the listening mode a D1301 selects when it powers on.
    SetDefaultListeningMode(ListeningMode),
    /// Enable or disable the noise canceling flag of a D1301.
    SetNoiseCanceling(bool),
    /// Set the action a D1301 applies after it detects sleep.
    SetPostSleepAudio(PostSleepAudio),
    /// Enable or disable the post-sleep audio switch of a D1301.
    SetAutoSwitchOnceAsleep(bool),
    /// Read the auto-stop timer report of a D1301 (`15 03`).
    ReadAutoStopTimer,
    /// Read the alarm list of a D1301 (`14 01`).
    ReadAlarms,
    /// Write the auto-stop timer, confirmed by a fresh `15 03` report.
    SetAutoStopTimer(AutoStopTimerSetting),
    /// Create or replace one alarm, confirmed by a fresh `14 01` list.
    SetAlarm(Alarm),
    /// Delete the alarm with this id, confirmed by a fresh `14 01` list.
    DeleteAlarm(u8),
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
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
    }
}

/// A requested write resolved against a fresh state response.
pub struct ResolvedWrite {
    /// The command body to transmit.
    pub body: Vec<u8>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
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
    /// A D1301 sleep setting change.
    D1301(D1301Setting),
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
            Self::D1301(setting) => setting.command(),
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
            expected_auto_power_off: None,
        };
        resolved.body = match self {
            Self::SoundMode(setting) => state.sound_mode_write(setting)?.bytes().to_vec(),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3028 | ModelDriver::A3029) =>
            {
                state.family_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode) => state.ambient_sound_mode_write(mode)?.to_vec(),
            Self::GamingMode(enabled) => state.gaming_mode_write(enabled)?.to_vec(),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::D1301(setting) => {
                if !setting.is_reported(state) {
                    return Err(ModelError::InvalidSleepSettingWrite);
                }
                setting.write_body()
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
    ) -> bool {
        match self {
            Self::SoundMode(setting) => state.sound_mode_setting() == Some(setting),
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected_auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::D1301(setting) => setting.matches(state),
            Self::Equalizer(setting) => state.equalizer == Some(setting),
        }
    }
}

/// Outcome backed by a device response.
///
/// A state write is confirmed by the confirmed device snapshot. The D1301
/// timer and alarm list are separate targeted reads, so their confirmed values
/// travel with the outcome instead of widening the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    /// A read-back confirmed the requested value in the confirmed device state.
    Applied(DeviceState),
    /// The device reported this auto-stop timer state from `15 03`.
    AutoStopTimer(AutoStopTimer),
    /// The device reported this alarm list from `14 01`.
    Alarms(Vec<Alarm>),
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
    /// The read-back did not match the requested D1301 sleep setting.
    #[error(
        "sleep setting did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SleepSettingMismatch {
        /// The setting requested by the command.
        requested: D1301Setting,
        /// The same setting as the device reported it, if it reported one.
        observed: Option<D1301Setting>,
    },
    /// The `15 03` read did not arrive before its deadline.
    #[error("device read timed out: {0}")]
    ReadTimeout(SessionError),
    /// The fresh `15 03` report did not match the requested timer value.
    #[error(
        "auto stop timer did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    AutoStopTimerMismatch {
        /// The timer value requested by the command.
        requested: AutoStopTimerSetting,
        /// The timer state last reported by the device, if any arrived.
        observed: Option<AutoStopTimer>,
    },
    /// The fresh `14 01` list did not confirm the requested change.
    #[error(
        "alarm list did not confirm the requested change (requested {requested:?}, observed length {observed_len:?})"
    )]
    AlarmMismatch {
        /// The change requested by the command.
        requested: AlarmChange,
        /// The length of the last confirmed list, if any arrived.
        observed_len: Option<usize>,
    },
    /// The current alarm list cannot accept the requested change.
    #[error("alarm list cannot accept {requested:?} with {observed_len} records")]
    AlarmUnavailable {
        /// The change requested by the command.
        requested: AlarmChange,
        /// The length of the confirmed list.
        observed_len: usize,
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
