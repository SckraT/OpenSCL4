use openscl4_models::{
    A3954_BUTTON_COMMAND, A3954_RESET_BUTTONS_COMMAND, A3954Button, AUTO_POWER_OFF_COMMAND,
    AUTO_POWER_OFF_DURATION_COUNT, AutoPowerOff, AutoPowerOffSetting, ButtonActionExpectation,
    CASE_FEATURES_COMMAND, CASE_LANGUAGE_COMMAND, Capabilities, CaseFeatures, CaseLanguage,
    DUAL_CONNECTIONS_COMMAND, EqualizerSetting, GAMING_MODE_COMMAND, ModelError,
    SOUND_LEAK_COMPENSATION_COMMAND, SOUND_MODE_COMMAND, SPATIAL_AUDIO_COMMAND, SpatialAudio,
    SpatialAudioMusicMode, SpatialAudioWrite, StereoEqualizer,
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
    /// Set the case-feature toggles on a model that reports them.
    SetCaseFeatures(CaseFeatures),
    /// Set the earbud spatial-audio controls on a model that reports them.
    SetSpatialAudio(SpatialAudioWrite),
    /// Change the spatial-audio tracking control of a model that reports it.
    ///
    /// The tracking byte is part of the measured spatial-audio controls. A
    /// change while spatial audio is off first enables it with the requested
    /// tracking and then disables it again, as the legacy handler does.
    SetSpatialAudioTracking(SpatialAudioMusicMode),
    /// Change one button's action for the earbuds currently in use.
    ///
    /// `action` is an id from the model's legacy action table; `None` disables
    /// the button. The action is written to the half of the packed byte that
    /// the TWS status selects at the time the frame is built.
    SetButtonAction {
        /// The button whose action changes.
        button: A3954Button,
        /// The action id to apply, or none to disable the button.
        action: Option<u8>,
    },
    /// Reset all button actions to the device defaults.
    ///
    /// The device acknowledgement is the only confirmation; there is no
    /// measured post-reset state value.
    ResetButtons,
    /// Enable or disable simultaneous connections to two devices.
    SetDualConnections(bool),
    /// Forget the remembered peer at a zero-based position of the confirmed list.
    ForgetPeer {
        /// Zero-based position in the confirmed dual-connections peer list.
        slot: u8,
    },
    /// Connect the listed peer at a zero-based position of the confirmed list.
    ///
    /// The legacy driver sends this command without waiting for a response and
    /// no measured acknowledgement contract exists, so the session rejects it
    /// instead of reporting an unconfirmed result.
    ConnectPeer {
        /// Zero-based position in the confirmed dual-connections peer list.
        slot: u8,
    },
    /// Disconnect the listed peer at a zero-based position of the confirmed list.
    ///
    /// The legacy driver sends this command without waiting for a response and
    /// no measured acknowledgement contract exists, so the session rejects it
    /// instead of reporting an unconfirmed result.
    DisconnectPeer {
        /// Zero-based position in the confirmed dual-connections peer list.
        slot: u8,
    },
    /// Enable or disable sound leak compensation on a model that reports the flag.
    SetSoundLeakCompensation(bool),
    /// Set the charging-case language on a model that reports it.
    SetCaseLanguage(CaseLanguage),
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
            Self::SetCaseFeatures(_) if !capabilities.case_features_write => {
                Err(ModelError::InvalidCaseFeaturesWrite)
            }
            Self::SetSpatialAudio(_) if !capabilities.spatial_audio_write => {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
            Self::SetSpatialAudioTracking(_) if !capabilities.spatial_audio_write => {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
            Self::SetButtonAction { .. } if !capabilities.button_configuration_write => {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::SetButtonAction { button, action }
                if action.is_some_and(|action| !model.button_action_supported(button, action)) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::ResetButtons if !capabilities.button_reset => Err(ModelError::InvalidButtonReset),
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
            Self::SetSoundLeakCompensation(_) if !capabilities.sound_leak_compensation_write => {
                Err(ModelError::InvalidSoundLeakCompensationWrite)
            }
            Self::SetCaseLanguage(_) if !capabilities.case_language_write => {
                Err(ModelError::InvalidCaseLanguageWrite)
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

    /// Whether the command writes the equalizer, whose availability depends on
    /// the current state (both earbuds connected on the legacy models).
    pub(crate) fn requires_equalizer(self) -> bool {
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
    }
}

/// The values a fresh read-back must report for one write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExpectedValues {
    /// The auto power off value, for a write that changes it.
    pub auto_power_off: Option<AutoPowerOff>,
    /// The spatial-audio controls, for a write that changes them.
    pub spatial_audio: Option<SpatialAudio>,
    /// The stereo equalizer curve, for a write that changes it.
    pub equalizer: Option<StereoEqualizer>,
    /// The half of a button action byte a read-back must report, for a button
    /// write.
    pub button_action: Option<ButtonActionExpectation>,
}

/// A requested write resolved against a fresh state response.
pub struct ResolvedWrite {
    /// The command that carries the write for the selected model.
    pub command: [u8; 2],
    /// The command body to transmit.
    pub body: Vec<u8>,
    /// The values a read-back must report.
    pub expected: ExpectedValues,
    /// One further confirmed write the same command requires after this one.
    pub follow_up: Option<WriteTarget>,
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
    /// A case-feature toggle change.
    CaseFeatures(CaseFeatures),
    /// An earbud spatial-audio control change.
    SpatialAudio(SpatialAudioWrite),
    /// A spatial-audio tracking control change.
    SpatialAudioTracking(SpatialAudioMusicMode),
    /// One button's action change.
    ButtonAction {
        /// The button whose action changes.
        button: A3954Button,
        /// The requested action id, or none to disable the button.
        action: Option<u8>,
    },
    /// The reset-buttons action.
    ResetButtons,
    /// A dual-connections enable flag change.
    DualConnections(bool),
    /// A sound leak compensation flag change.
    SoundLeakCompensation(bool),
    /// A charging-case language change.
    CaseLanguage(CaseLanguage),
    /// An equalizer curve change.
    Equalizer(EqualizerSetting),
}

impl WriteTarget {
    /// The default wire command for this write on the selected model.
    ///
    /// A driver can resolve a different command for the same request; the
    /// resolved command is the one that is transmitted and acknowledged.
    pub(crate) fn command(self, model: ModelDriver) -> [u8; 2] {
        match self {
            Self::SoundMode(_) | Self::AmbientMode(_) => SOUND_MODE_COMMAND,
            Self::GamingMode(_) => GAMING_MODE_COMMAND,
            Self::AutoPowerOff(_) => AUTO_POWER_OFF_COMMAND,
            Self::CaseFeatures(_) => CASE_FEATURES_COMMAND,
            Self::SpatialAudio(_) => SPATIAL_AUDIO_COMMAND,
            Self::SpatialAudioTracking(_) => SPATIAL_AUDIO_COMMAND,
            Self::ButtonAction { .. } => A3954_BUTTON_COMMAND,
            Self::ResetButtons => A3954_RESET_BUTTONS_COMMAND,
            Self::DualConnections(_) => DUAL_CONNECTIONS_COMMAND,
            Self::SoundLeakCompensation(_) => SOUND_LEAK_COMPENSATION_COMMAND,
            Self::CaseLanguage(_) => CASE_LANGUAGE_COMMAND,
            Self::Equalizer(_) => model.equalizer_command(),
        }
    }

    /// Builds the write body from a fresh state response and its raw bytes.
    ///
    /// The equalizer and spatial-audio writes echo the state's hear-id fields
    /// and choose their command from the driver, so they need the raw response
    /// next to the decoded one. A spatial-audio change that also asks for a new
    /// mode resolves to the enable write and keeps the disable as its
    /// follow-up, because the legacy disable path carries no mode.
    pub(crate) fn write_body(
        self,
        state: DeviceState,
        raw_state: &[u8],
    ) -> Result<ResolvedWrite, ModelError> {
        let mut resolved = ResolvedWrite {
            command: self.command(state.model),
            body: Vec::new(),
            expected: ExpectedValues::default(),
            follow_up: None,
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
                resolved.expected.auto_power_off = Some(write.expected());
                write.body().to_vec()
            }
            Self::CaseFeatures(setting) => state.case_features_write(setting)?.to_vec(),
            Self::SpatialAudio(setting) => {
                // The legacy disable resends the equalizer, which carries no
                // mode; a requested mode change is applied first with the
                // enable command, resolved against the same fresh state. The
                // whole request is refused before transmission when the state
                // cannot resend a confirmed curve.
                let (first, follow_up) = match state.spatial_audio {
                    Some(current)
                        if !setting.enabled
                            && current.mode != setting.mode
                            && state.equalizer_write_available() =>
                    {
                        (
                            SpatialAudioWrite {
                                enabled: true,
                                mode: setting.mode,
                            },
                            Some(setting),
                        )
                    }
                    _ => (setting, None),
                };
                let write = state.spatial_audio_write(first, raw_state)?;
                resolved.command = write.command;
                resolved.expected.spatial_audio = Some(write.expected);
                resolved.follow_up = follow_up.map(WriteTarget::SpatialAudio);
                write.body
            }
            Self::SpatialAudioTracking(tracking) => {
                // While spatial audio is on, the tracking byte is part of the
                // measured `10 81` controls. While it is off, the legacy
                // handler first enables spatial audio with the requested
                // tracking and then disables it by resending the equalizer, so
                // the disable is resolved as the follow-up write. The whole
                // transition is refused before transmission when the state
                // cannot resend a confirmed curve.
                let (first, follow_up) = match state.spatial_audio {
                    Some(current) if !current.enabled && current.music_mode != tracking => {
                        if !state.equalizer_write_available() {
                            return Err(ModelError::InvalidSpatialAudioWrite);
                        }
                        (
                            state.spatial_audio_enable_with_tracking(tracking)?,
                            Some(Self::SpatialAudio(SpatialAudioWrite {
                                enabled: false,
                                mode: current.mode,
                            })),
                        )
                    }
                    _ => (
                        state.spatial_audio_tracking_write(tracking, raw_state)?,
                        None,
                    ),
                };
                resolved.command = first.command;
                resolved.expected.spatial_audio = Some(first.expected);
                resolved.follow_up = follow_up;
                first.body
            }
            Self::ButtonAction { button, action } => {
                let write = state.button_write(button, action)?;
                resolved.expected.button_action = Some(write.expected());
                write.body().to_vec()
            }
            Self::ResetButtons => {
                state.button_reset()?;
                Vec::new()
            }
            Self::DualConnections(enabled) => state.dual_connections_write(enabled)?.to_vec(),
            Self::SoundLeakCompensation(enabled) => {
                state.sound_leak_compensation_write(enabled)?.to_vec()
            }
            Self::CaseLanguage(language) => state.case_language_write(language)?.to_vec(),
            Self::Equalizer(setting) => {
                // The fresh response decides whether the curve is available at
                // all; a TWS change after acceptance rejects the write here.
                resolved.expected.equalizer = Some(state.equalizer_write_expected(setting)?);
                state.model.equalizer_write_body(setting, raw_state)?
            }
        };
        Ok(resolved)
    }

    /// Whether the confirmed state already carries this write's requested value.
    pub(crate) fn matches(self, state: DeviceState, expected: ExpectedValues) -> bool {
        match self {
            Self::SoundMode(setting) => state.sound_mode_setting() == Some(setting),
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected
                .auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::CaseFeatures(setting) => state.case_features == Some(setting),
            Self::SpatialAudio(_) => expected
                .spatial_audio
                .is_some_and(|expected| state.spatial_audio == Some(expected)),
            Self::SpatialAudioTracking(_) => expected
                .spatial_audio
                .is_some_and(|expected| state.spatial_audio == Some(expected)),
            Self::ButtonAction { .. } => expected
                .button_action
                .is_some_and(|expected| state.button_action(expected) == Some(expected.action())),
            // The reset action has no measured post-reset state; its outcome is
            // confirmed by the device acknowledgement only.
            Self::ResetButtons => true,
            Self::DualConnections(enabled) => state.dual_connections == Some(enabled),
            Self::SoundLeakCompensation(enabled) => state.sound_leak_compensation == Some(enabled),
            Self::CaseLanguage(language) => state.case_language == Some(language),
            Self::Equalizer(_) => expected.equalizer.is_some_and(|expected| {
                expected.left.is_some()
                    && state.equalizer_left == expected.left
                    && state.equalizer_right == expected.right
            }),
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
    /// after its deadline refreshes the snapshot but does not confirm the
    /// action. The snapshot is the fresh state read after the acknowledgement.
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
    /// The confirmed peer list is not available, so a position cannot be resolved.
    #[error("the dual connections peer list is unavailable")]
    PeerListUnavailable,
    /// The requested position is outside the confirmed peer list.
    #[error("peer position {slot} is outside the confirmed list of {peers} peers")]
    PeerSlotOutOfRange {
        /// The requested zero-based position.
        slot: usize,
        /// Number of peers in the confirmed list.
        peers: usize,
    },
    /// The legacy driver sends this peer action without a response, so the
    /// session has no measured acknowledgement contract to confirm it.
    #[error("peer action has no confirmation contract for this device")]
    UnconfirmedPeerAction,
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
        /// The first confirmed channel reported by the device; the typed
        /// error's `confirmed` snapshot carries both measured channels.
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
    /// The read-back did not match the requested case-feature toggles.
    #[error(
        "case features did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    CaseFeaturesMismatch {
        /// The toggles requested by the command.
        requested: CaseFeatures,
        /// The toggles reported by the device, if it reported recognized ones.
        observed: Option<CaseFeatures>,
    },
    /// The read-back did not match the requested spatial-audio controls.
    #[error(
        "spatial audio did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SpatialAudioMismatch {
        /// The controls requested by the command.
        requested: SpatialAudioWrite,
        /// The controls reported by the device, if it reported recognized ones.
        observed: Option<SpatialAudio>,
    },
    /// The read-back did not match the requested tracking control.
    #[error(
        "spatial audio tracking did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SpatialAudioTrackingMismatch {
        /// The tracking control requested by the command.
        requested: SpatialAudioMusicMode,
        /// The tracking control reported by the device, if it reported one.
        observed: Option<SpatialAudioMusicMode>,
    },
    /// The read-back did not match the requested button action.
    #[error(
        "button action did not match the device read-back (button {}, requested {requested:?}, observed {observed:?})",
        button.code()
    )]
    ButtonMismatch {
        /// The button that was written.
        button: A3954Button,
        /// The action requested for the button, or none for disabled.
        requested: Option<u8>,
        /// The action reported by the device, or none for disabled.
        observed: Option<u8>,
    },
    /// The read-back did not match the requested dual-connections flag.
    #[error(
        "dual connections did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    DualConnectionsMismatch {
        /// The flag requested by the command.
        requested: bool,
        /// The flag reported by the device, if it reported a recognized one.
        observed: Option<bool>,
    },
    /// A fresh peer-list read did not show the expected remaining peers.
    #[error(
        "peer list did not confirm the removal (position {slot}, expected {expected} peers, observed {observed})"
    )]
    PeerListMismatch {
        /// The forgotten zero-based position.
        slot: usize,
        /// Number of peers expected after the removal.
        expected: usize,
        /// Number of peers reported by the fresh list.
        observed: usize,
    },
    /// The read-back did not match the requested sound leak compensation flag.
    #[error(
        "sound leak compensation did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    SoundLeakCompensationMismatch {
        /// The flag requested by the command.
        requested: bool,
        /// The flag reported by the device, if it reported a recognized one.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested case language.
    #[error(
        "case language did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    CaseLanguageMismatch {
        /// The language requested by the command.
        requested: CaseLanguage,
        /// The language reported by the device, if it reported a recognized one.
        observed: Option<CaseLanguage>,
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
