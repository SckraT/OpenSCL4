use openscl4_models::{
    AUTO_POWER_OFF_COMMAND, AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff, AutoPowerOffSetting,
    Capabilities, DUAL_CONNECTIONS_WRITE_COMMAND, DecibelReadingRefreshRate, EqualizerSetting,
    GAMING_MODE_COMMAND, LDAC_COMMAND, LDAC_STATE_COMMAND, LIMIT_HIGH_VOLUME_COMMAND,
    LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, LOW_BATTERY_PROMPT_COMMAND, LimitHighVolume,
    ModelError, SOUND_MODE_COMMAND, SPATIAL_AUDIO_COMMAND, SpatialAudio, SpatialAudioWrite,
    TOUCH_TONE_COMMAND,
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
    /// Set the auto power off value on a device that reports it.
    SetAutoPowerOff(AutoPowerOffSetting),
    /// Enable or disable spatial audio on a device that reports it.
    SetSpatialAudio(SpatialAudioWrite),
    /// Enable or disable multipoint connections on a device that reports it.
    SetDualConnections(bool),
    /// Enable or disable LDAC on a device that reports the flag.
    SetLdac(bool),
    /// Enable or disable the touch tone on a device that reports the flag.
    SetTouchTone(bool),
    /// Enable or disable the low battery prompt on a device that reports the flag.
    SetLowBatteryPrompt(bool),
    /// Enable the high-volume limiter and set its limit and reading refresh rate.
    SetLimitHighVolume {
        /// Whether the limiter is enabled.
        enabled: bool,
        /// The limit in decibels.
        db_limit: u8,
        /// How often the reading is refreshed.
        refresh_rate: DecibelReadingRefreshRate,
    },
    /// Forget the remembered peer at a zero-based position of the confirmed list.
    ForgetPeer {
        /// Zero-based position in the confirmed dual-connections peer list.
        slot: u8,
    },
    /// Connect the listed peer at a zero-based position of the confirmed list.
    ///
    /// The legacy driver sends this command without waiting for a response and
    /// no measured acknowledgement contract exists for the family, so the
    /// session rejects it instead of reporting an unconfirmed result.
    ConnectPeer {
        /// Zero-based position in the confirmed dual-connections peer list.
        slot: u8,
    },
    /// Disconnect the listed peer at a zero-based position of the confirmed list.
    ///
    /// The legacy driver sends this command without waiting for a response and
    /// no measured acknowledgement contract exists for the family, so the
    /// session rejects it instead of reporting an unconfirmed result.
    DisconnectPeer {
        /// Zero-based position in the confirmed dual-connections peer list.
        slot: u8,
    },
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
            Self::SetSpatialAudio(_) if !capabilities.spatial_audio_write => {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
            Self::SetDualConnections(_) if !capabilities.dual_connections_write => {
                Err(ModelError::InvalidDualConnectionsWrite)
            }
            Self::ForgetPeer { .. } if !capabilities.dual_connections_peer_forget => {
                Err(ModelError::InvalidDualConnectionsPeer)
            }
            Self::ConnectPeer { .. } | Self::DisconnectPeer { .. }
                if !capabilities.dual_connections_peer_forget =>
            {
                Err(ModelError::InvalidDualConnectionsPeer)
            }
            // The legacy driver sends these two actions without a response and
            // no measured acknowledgement contract exists, so the session has
            // no way to distinguish an applied action from a lost one.
            Self::ConnectPeer { .. } | Self::DisconnectPeer { .. } => {
                Err(ModelError::UnconfirmedDualConnectionsPeer)
            }
            Self::SetLdac(_) if !capabilities.ldac_write => Err(ModelError::InvalidLdacWrite),
            Self::SetTouchTone(_) if !capabilities.touch_tone_write => {
                Err(ModelError::InvalidTouchToneWrite)
            }
            Self::SetLowBatteryPrompt(_) if !capabilities.low_battery_prompt_write => {
                Err(ModelError::InvalidLowBatteryPromptWrite)
            }
            Self::SetLimitHighVolume { .. } if !capabilities.limit_high_volume_write => {
                Err(ModelError::InvalidLimitHighVolumeWrite)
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

    /// Whether the fresh state can support this command's writes.
    ///
    /// The equalizer is unavailable while the earbuds are not connected to each
    /// other, so the check runs when the command is accepted and again on the
    /// fresh state read before the frame is sent.
    pub(crate) fn validate_state(self, state: DeviceState) -> Result<(), ModelError> {
        let writes_equalizer = match self {
            Self::ApplyQuickPreset(preset) => preset.equalizer.is_some(),
            _ => false,
        };
        if writes_equalizer && !state.equalizer_write_available() {
            return Err(ModelError::EqualizerUnavailable);
        }
        Ok(())
    }

    /// Whether accepting this command replaces a deferred live-equalizer value.
    pub(crate) fn replaces_pending_equalizer(self) -> bool {
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
    }
}

/// A requested write resolved against a fresh state response.
pub struct ResolvedWrite {
    /// The command to transmit, when it differs from the target's default.
    pub command: Option<[u8; 2]>,
    /// The command body to transmit.
    pub body: Vec<u8>,
    /// The second frame of a two-frame operation, sent after the first one
    /// before any confirmation is read.
    pub second_frame: Option<([u8; 2], [u8; 1])>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The value a read-back must report for a high-volume limiter write.
    pub expected_limit_high_volume: Option<LimitHighVolume>,
}

/// The confirmation path of a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// The device acknowledges the write with an empty response, then a state
    /// response is read back.
    Acknowledged,
    /// The write has no acknowledgement; a state response is read back directly.
    StateRead,
    /// The write has no acknowledgement; the dedicated request confirms the flag.
    Targeted([u8; 2]),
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
    /// A spatial audio change.
    SpatialAudio(SpatialAudioWrite),
    /// A multipoint enabled-flag change.
    DualConnections(bool),
    /// An LDAC flag change.
    Ldac(bool),
    /// A touch-tone flag change.
    TouchTone(bool),
    /// A low battery prompt flag change.
    LowBatteryPrompt(bool),
    /// A high-volume limiter change, written with two frames.
    LimitHighVolume {
        /// Whether the limiter is enabled.
        enabled: bool,
        /// The limit in decibels.
        db_limit: u8,
        /// How often the reading is refreshed.
        refresh_rate: DecibelReadingRefreshRate,
    },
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
            Self::SpatialAudio(_) => SPATIAL_AUDIO_COMMAND,
            Self::DualConnections(_) => DUAL_CONNECTIONS_WRITE_COMMAND,
            Self::Ldac(_) => LDAC_COMMAND,
            Self::TouchTone(_) => TOUCH_TONE_COMMAND,
            Self::LowBatteryPrompt(_) => LOW_BATTERY_PROMPT_COMMAND,
            Self::LimitHighVolume { .. } => LIMIT_HIGH_VOLUME_COMMAND,
            Self::Equalizer(_) => model.equalizer_command(),
        }
    }

    /// How the device reports the write's result.
    pub(crate) fn confirmation(self) -> Confirmation {
        match self {
            // The legacy driver writes these flags without waiting for a
            // response. LDAC is confirmed by the dedicated `01 7F` request;
            // the snapshot is the source of truth for the published state.
            Self::Ldac(_) => Confirmation::Targeted(LDAC_STATE_COMMAND),
            Self::TouchTone(_) | Self::LowBatteryPrompt(_) | Self::LimitHighVolume { .. } => {
                Confirmation::StateRead
            }
            _ => Confirmation::Acknowledged,
        }
    }

    /// The flag value the dedicated request must report, for a targeted write.
    pub(crate) fn targeted_expected(self) -> Option<bool> {
        match self {
            Self::Ldac(enabled) => Some(enabled),
            _ => None,
        }
    }

    /// Builds the write body from a fresh state response and its raw bytes.
    ///
    /// The equalizer write re-encodes the state's hear-id fields, so it needs the
    /// raw response next to the decoded one. The high-volume limiter resolves
    /// the two legacy frames from one fresh state.
    pub(crate) fn write_body(
        self,
        state: DeviceState,
        raw_state: &[u8],
    ) -> Result<ResolvedWrite, ModelError> {
        let mut resolved = ResolvedWrite {
            command: None,
            body: Vec::new(),
            second_frame: None,
            expected_auto_power_off: None,
            expected_limit_high_volume: None,
        };
        resolved.body = match self {
            Self::SoundMode(setting) => state.sound_mode_write(setting)?.bytes().to_vec(),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3028 | ModelDriver::A3029) =>
            {
                state.family_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::D1202 | ModelDriver::D1202C) =>
            {
                state.d1202_sound_mode_write(mode)?.to_vec()
            }
            Self::AmbientMode(mode) => state.ambient_sound_mode_write(mode)?.to_vec(),
            Self::GamingMode(enabled) => state.gaming_mode_write(enabled)?.to_vec(),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::SpatialAudio(write) => {
                let frame = state.spatial_audio_write(write, raw_state)?;
                resolved.command = Some(frame.command());
                frame.body().to_vec()
            }
            Self::DualConnections(enabled) => state.dual_connections_write(enabled)?.to_vec(),
            Self::Ldac(enabled) => state.ldac_write(enabled)?.to_vec(),
            Self::TouchTone(enabled) => state.touch_tone_write(enabled)?.to_vec(),
            Self::LowBatteryPrompt(enabled) => state.low_battery_prompt_write(enabled)?.to_vec(),
            Self::LimitHighVolume {
                enabled,
                db_limit,
                refresh_rate,
            } => {
                let write = state.limit_high_volume_write(LimitHighVolume {
                    enabled,
                    db_limit,
                    refresh_rate,
                })?;
                resolved.second_frame =
                    Some((LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, write.refresh_body()));
                resolved.expected_limit_high_volume = Some(write.expected());
                write.body().to_vec()
            }
            Self::Equalizer(setting) => {
                if !state.equalizer_write_available() {
                    return Err(ModelError::EqualizerUnavailable);
                }
                state.model.equalizer_write_body(setting, raw_state)?
            }
        };
        Ok(resolved)
    }

    /// Whether the confirmed state already carries this write's requested value.
    pub(crate) fn matches(
        self,
        state: DeviceState,
        expected_auto_power_off: Option<AutoPowerOff>,
        expected_limit_high_volume: Option<LimitHighVolume>,
    ) -> bool {
        match self {
            Self::SoundMode(setting) => state.sound_mode_setting() == Some(setting),
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected_auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::SpatialAudio(write) => {
                state.spatial_audio
                    == Some(SpatialAudio {
                        enabled: write.enabled,
                        mode: write.mode,
                    })
            }
            Self::DualConnections(enabled) => {
                state
                    .connection
                    .and_then(|settings| settings.dual_connections_enabled)
                    == Some(enabled)
            }
            Self::Ldac(enabled) => {
                state.connection.and_then(|settings| settings.ldac) == Some(enabled)
            }
            Self::TouchTone(enabled) => {
                state.connection.and_then(|settings| settings.touch_tone) == Some(enabled)
            }
            Self::LowBatteryPrompt(enabled) => {
                state
                    .connection
                    .and_then(|settings| settings.low_battery_prompt)
                    == Some(enabled)
            }
            Self::LimitHighVolume { .. } => expected_limit_high_volume.is_some_and(|expected| {
                state
                    .connection
                    .and_then(|settings| settings.limit_high_volume)
                    == Some(expected)
            }),
            Self::Equalizer(setting) => state.equalizer_matches(setting),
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
    /// The equalizer is unavailable while the earbuds are not paired to each other.
    #[error("the equalizer is unavailable while both earbuds are not connected")]
    EqualizerUnavailable,
    /// A gain in the live-equalizer curve is outside the writable range.
    #[error("equalizer gain is outside the writable range")]
    InvalidEqualizer,
    /// The legacy driver sends this peer action without a response, so the
    /// session has no measured acknowledgement contract to confirm it.
    #[error("peer action has no confirmation contract for this device")]
    UnconfirmedPeerAction,
    /// No complete peer list is confirmed for the current connection.
    #[error("the confirmed peer list is unavailable")]
    PeerListUnavailable,
    /// The requested position is outside the confirmed peer list.
    #[error("peer position {slot} is outside the confirmed list of {peers} peers")]
    PeerSlotOutOfRange {
        /// The requested zero-based position.
        slot: usize,
        /// Number of peers in the confirmed list.
        peers: usize,
    },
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
    /// The read-back did not match the requested spatial audio setting.
    #[error(
        "spatial audio did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SpatialAudioMismatch {
        /// The setting requested by the command.
        requested: SpatialAudioWrite,
        /// The spatial audio reported by the device.
        observed: Option<SpatialAudio>,
    },
    /// The read-back did not match the requested multipoint flag.
    #[error(
        "multipoint did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    DualConnectionsMismatch {
        /// The requested multipoint enabled flag.
        requested: bool,
        /// The multipoint flag reported by the device, if it reported one.
        observed: Option<bool>,
    },
    /// The dedicated LDAC request did not report the requested flag.
    #[error(
        "LDAC did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    LdacMismatch {
        /// The flag requested by the command.
        requested: bool,
        /// The last flag reported by the dedicated request.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested flag.
    #[error(
        "{flag} did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    FlagMismatch {
        /// The stable flag name.
        flag: &'static str,
        /// The flag requested by the command.
        requested: bool,
        /// The flag reported by the device, if it reported one.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested high-volume limiter value.
    #[error(
        "high-volume limiter did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    LimitHighVolumeMismatch {
        /// The value requested by the command.
        requested: Option<LimitHighVolume>,
        /// The value reported by the device, if it reported one.
        observed: Option<LimitHighVolume>,
    },
    /// No complete peer list is confirmed for the current connection.
    #[error("the confirmed peer list is unavailable")]
    PeerListUnavailable,
    /// The requested position is outside the confirmed peer list.
    #[error("peer position {slot} is outside the confirmed list of {peers} peers")]
    PeerSlotOutOfRange {
        /// The requested zero-based position.
        slot: usize,
        /// Number of peers in the confirmed list.
        peers: usize,
    },
    /// The peer list re-read after the forget command did not confirm the
    /// expected removal.
    #[error(
        "the peer list re-read did not confirm forgetting position {slot} (expected {expected} peers, observed {observed})"
    )]
    PeerListMismatch {
        /// The requested zero-based position.
        slot: usize,
        /// Number of peers the confirmed removal would leave.
        expected: usize,
        /// Number of peers the device reported in the re-read list.
        observed: usize,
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
