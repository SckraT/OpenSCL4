use openscl4_diagnostics::{ProbeId, ProbeResult};
use openscl4_models::{
    A3062_LOW_BATTERY_PROMPT_COMMAND, A3116_VOICE_PROMPT_READ_COMMAND,
    A3947_SOUND_LEAK_COMPENSATION_COMMAND, A3947_TOUCH_LOCK_COMMAND,
    A3957_SOUND_LEAK_COMPENSATION_COMMAND, A3959MultiScene, A3959NoiseCancelingMode,
    A3959SoundModeSetting, AMBIENT_SOUND_PROMPT_COMMAND, ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND,
    AUTO_PLAY_PAUSE_COMMAND, AUTO_POWER_OFF_DURATION_COUNT, AmbientNoiseCancelingMode,
    AmbientSoundModeCycle, AmbientSoundModeCycleState, AutoPowerOff, AutoPowerOffSetting,
    AutoStopTimer, AutoStopTimerSetting, BATTERY_PROMPT_COMMAND, BUTTON_CONFIGURATION_COMMAND,
    BUTTON_ENABLED_COMMAND, BUTTON_RESET_COMMAND, BUTTONS_ENABLED_COMMAND, Button, ButtonAction,
    ButtonExpectation, CALL_BUTTON_CONFIGURATION_COMMAND, CASE_FEATURES_COMMAND,
    CASE_LANGUAGE_COMMAND, Capabilities, CaseFeatures, CaseLanguage, ColorfulLightsSetting,
    ColorfulLightsWrite, DOLBY_AUDIO_COMMAND, DUAL_CONNECTIONS_COMMAND, DoublePressConfiguration,
    DualButton, DualButtonStatus, EASY_CHAT_COMMAND, EasyChat, EasyChatSetting, EqualizerSetting,
    ExtendedSoundModeSetting, ExtendedSoundModes, ExtendedSubmodeControls, FamilyButton,
    FamilyButtonExpectation, Gesture, IMMERSIVE_EXPERIENCE_COMMAND, ImmersiveExperience,
    LDAC_COMMAND, LDAC_STATE_COMMAND, LIMIT_HIGH_VOLUME_COMMAND,
    LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND, LOW_BATTERY_PROMPT_COMMAND, LimitHighVolume,
    ListeningMode, ManagedSoundModeWrite, ModelError, MultiSceneNoiseCanceling, NoiseCancelingMode,
    PRESS_SENSITIVITY_COMMAND, PairedButtonExpectation, PeerId, PostSleepAudio, SIDE_TONE_COMMAND,
    SOUND_LEAK_COMPENSATION_COMMAND, SOUND_MODE_COMMAND, SOUND_MODE_CYCLE_COMMAND,
    SURROUND_SOUND_COMMAND, SpatialAudioCommand, SpatialAudioMode, SpatialAudioMusicMode,
    SpatialAudioState, SpatialAudioWrite, TOUCH_TONE_COMMAND, TransparencyMode, TransportationMode,
    VOICE_PROMPT_COMMAND, VOLUME_BALANCE_COMMAND, VolumeBalanceWrite, VolumeLimitRefreshRate,
    WEARING_DETECTION_COMMAND, WEARING_TONE_COMMAND, WireRequest,
    d1301::{self, Alarm, D1301Setting},
};

use crate::{DeviceState, ModelDriver, SessionError, SoundMode, SoundModeSetting};

/// Identifier for one accepted command in this session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommandId(pub u64);

/// Enabled fields of one quick preset, processed as one operation.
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
    /// Change strength only if the fresh pre-read still reports the selected mode.
    SetSoundModeStrength(SoundModeSetting),
    /// Change one field of the model's managed sound-mode block.
    ///
    /// The packed A3035/A3040/A3062 families and the D1202 family report their
    /// sub-modes in the `06 81` body; the session echoes every field the request
    /// does not change from the fresh complete state and confirms the requested
    /// value with the read-back.
    SetManagedSoundMode(ManagedSoundModeWrite),
    /// Set the ambient mode on a device without a position scale.
    SetAmbientSoundMode(SoundMode),
    /// Change the noise-canceling sub-mode of the shared four-byte ambient block.
    ///
    /// The legacy modifier temporarily switches the ambient mode to noise
    /// canceling when the requested sub-mode changes while the device reports
    /// Normal or Transparency, so the resolved write is up to three `06 81`
    /// frames. Each frame is acknowledged by the device, and the fresh state
    /// read-back after the last frame confirms the requested sub-mode with the
    /// reported ambient mode restored. A request for the reported sub-mode
    /// resolves to no frame and is confirmed by the fresh pre-read.
    SetAmbientNoiseCancelingMode(AmbientNoiseCancelingMode),
    /// Enable or disable gaming mode on a supported device.
    SetGamingMode(bool),
    /// Change one button gesture's action for the earbuds currently in use.
    ///
    /// The action id must be one the model's legacy action table offers. The
    /// write replaces the half of the action byte the reported TWS status
    /// selects and keeps the neighbouring half as the device reported it.
    /// A button the state reports disabled is enabled by the legacy two-frame
    /// sequence as one command: the `04 81` action frame, then the `04 83`
    /// enabled flag. `None` disables the button: a registration without an
    /// enabled flag encodes the disabled action in that same half, while the
    /// enabled-flag registration changes the other side of the press kind in
    /// the same user action and refuses the one-command write.
    SetButtonAction {
        /// The earbud whose button changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The action id from the model's legacy table, or none to disable it.
        action: Option<u8>,
    },
    /// Change a button action only while the fresh state selects the requested TWS half.
    SetButtonActionForTws {
        /// The earbud whose button changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The action id from the model's legacy table, or none to disable it.
        action: Option<u8>,
        /// The TWS state that selects the intended action half.
        tws_connected: bool,
    },
    /// Change one call-button action of the A3330's second legacy table.
    ///
    /// The table carries the double and long press of each side, written with
    /// the separate `04 87` command. `None` disables the entry with the legacy
    /// `0xF` marker. The write replaces the half the reported TWS status selects
    /// and keeps the neighbouring half as the device reported it. A gesture
    /// outside the table or an action id the table does not offer is refused
    /// before any frame.
    SetCallButtonAction {
        /// The earbud whose call button changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The action id from the call table, or none to disable the entry.
        action: Option<u8>,
    },
    /// Reset every button action to the device defaults.
    ///
    /// The action has no readable setting: only a device acknowledgement that
    /// matches the frame accepts it, and a missed acknowledgement is a typed
    /// [`CommandError::Unconfirmed`].
    ResetButtons,
    /// Enable or disable the button controls on a paired model.
    SetButtonsEnabled(bool),
    /// Change one colorful-light field of a model that reports the settings.
    SetColorfulLights(ColorfulLightsSetting),
    /// Set the volume balance of a model that reports the value.
    SetVolumeBalance(i8),
    /// Change one dual-battery button's action for the earbuds currently in use.
    ///
    /// The action id must be one the model's legacy registration offers:
    /// A3952 accepts `{0, 1, 2, 3, 4, 5, 6}` for every press kind, while
    /// A3936 and A3968 accept `{0, 1, 2, 3, 4, 5, 6}` on double and long
    /// presses and `{0, 1, 2, 3, 6}` on single presses (A3936 also offers `9`
    /// on double and long presses). `None` disables the button: a model whose
    /// legacy action marks a disabled button with `0x0F` writes that sentinel,
    /// and a model with a separate enabled byte writes the `04 83` flag. A
    /// disabled button that is enabled again sends both frames.
    SetDualButtonAction {
        /// The button whose action changes.
        button: DualButton,
        /// The action id to apply, or none to disable the button.
        action: Option<u8>,
    },
    /// Set the auto power off value on a device that reports its extra fields.
    SetAutoPowerOff(AutoPowerOffSetting),
    /// Set the case-feature toggles on a model that reports them.
    SetCaseFeatures(CaseFeatures),
    /// Set the spatial-audio controls on a device that reports them.
    ///
    /// The shared request carries the enabled flag and the controls it changes;
    /// a control left `None` keeps the fresh confirmed value. The driver selects
    /// the wire command and the frames the model needs.
    SetSpatialAudio(SpatialAudioWrite),
    /// Set the playback profile of the spatial-audio stage.
    ///
    /// This is a separate setting from the enabled flag and the stage variant;
    /// the driver keeps those from the fresh state.
    SetSpatialAudioContent(SpatialAudioMode),
    /// Change the stage variant (fixed or head tracking) of the spatial-audio
    /// controls.
    ///
    /// On a model that turns spatial audio off by resending its equalizer
    /// configuration, a change while it is off resolves to the legacy
    /// enable-then-disable sequence of the same confirmed request.
    SetSpatialAudioTracking(SpatialAudioMusicMode),
    /// Set the earbud press sensitivity on a device that reports it.
    SetPressSensitivity(u8),
    /// Set the double-press button action of a model that reports the single
    /// configuration byte.
    SetButtonDoublePress(Option<ButtonAction>),
    /// Change one button's action for the family's shared layout.
    ///
    /// `None` disables the button, matching the measured disabled action.
    SetFamilyButtonAction {
        /// The button whose action changes.
        button: FamilyButton,
        /// The action id to apply, or none to disable the button.
        action: Option<u8>,
    },
    /// Change a family button only while the fresh state selects the requested TWS half.
    SetFamilyButtonActionForTws {
        /// The button whose action changes.
        button: FamilyButton,
        /// The action id to apply, or none to disable the button.
        action: Option<u8>,
        /// The TWS state that selects the intended action half.
        tws_connected: bool,
    },
    /// Enable or disable touch tones on a supported device.
    SetTouchTone(bool),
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
    /// Set which modes the ambient-mode cycle includes.
    ///
    /// A model with one shared cycle replaces it. A model with separate TWS
    /// cycles changes the variant of the currently reported TWS state and keeps
    /// the other variant as the device reported it.
    SetAmbientSoundModeCycle(AmbientSoundModeCycle),
    /// Enable or disable the high-volume limiter and set its limit.
    SetLimitHighVolume {
        /// Whether the limiter is enabled.
        enabled: bool,
        /// The limit in decibels.
        db_limit: u8,
    },
    /// Set how often the high-volume limiter refreshes its level reading.
    SetLimitHighVolumeRefreshRate(VolumeLimitRefreshRate),
    /// Enable or disable wearing detection on a supported device.
    SetWearingDetection(bool),
    /// Enable or disable simultaneous connections to two devices.
    SetDualConnections(bool),
    /// Enable or disable sound leak compensation on a model that reports it.
    SetSoundLeakCompensation(bool),
    /// Set the charging-case language on a model that reports it.
    SetCaseLanguage(CaseLanguage),
    /// Change one Easy Chat field on a model that reports both of them.
    ///
    /// The legacy state modifier writes the whole `EasyChat` value in one
    /// `10 9D` frame, so the field this command does not change is preserved
    /// from the confirmed state. A state that reports an unrecognized value for
    /// either field is refused before the frame instead of defaulting it.
    SetEasyChat(EasyChatSetting),
    /// Enable or disable the shared surround-sound flag.
    ///
    /// The flag is part of the state response, so a fresh read-back confirms the
    /// write. A model whose legacy registration has no surround-sound module is
    /// rejected before any frame.
    SetSurroundSound(bool),
    /// Forget the remembered peer with this opaque identity.
    ///
    /// The identity comes from the confirmed list published in
    /// [`crate::SessionView::peers`] or [`crate::SessionHandle::dual_connections_peers`].
    /// It names the remembered device, not its position, so it keeps addressing
    /// the peer after other peers are forgotten and the list shifts. A
    /// submission whose identity is not in the current confirmed list is
    /// rejected with [`DispatchError::PeerNotFound`] before any frame is sent.
    /// If the list is refreshed before the command is transmitted and the peer
    /// is gone, the command fails with [`CommandError::PeerListChanged`] before
    /// any frame is sent.
    ForgetPeer {
        /// The opaque identity of the peer in the confirmed list.
        id: PeerId,
    },
    /// Connect the remembered peer with this opaque identity.
    ///
    /// The identity comes from the confirmed list published in
    /// [`crate::SessionView::peers`] or [`crate::SessionHandle::dual_connections_peers`],
    /// the same source as [`SessionCommand::ForgetPeer`]. The legacy driver
    /// sends the action without waiting for a response, so the session
    /// first re-reads the peer list and lets the fresh one settle the
    /// no-op decision and the legacy two-connected limit: the published
    /// snapshot may predate a connection change, and only the fresh list
    /// can confirm the action. The addressed peer's connection flag is then
    /// checked within a bounded deadline. A model whose firmware has not
    /// confirmed this contract rejects the command with
    /// [`DispatchError::UnconfirmedPeerAction`] before any frame is sent, as
    /// does a submission whose identity is not in the current confirmed list
    /// ([`DispatchError::PeerNotFound`]). A connect request that the fresh
    /// list still shows blocked by two connected devices fails with
    /// [`CommandError::TooManyConnectedPeers`] before any frame is sent.
    ConnectPeer {
        /// The opaque identity of the peer in the confirmed list.
        id: PeerId,
    },
    /// Disconnect the remembered peer with this opaque identity.
    ///
    /// The confirmation contract is the one of [`SessionCommand::ConnectPeer`]:
    /// a fresh peer list pre-read settles the no-op decision, then the
    /// addressed peer's cleared connection flag confirms the action within a
    /// bounded deadline. The same rejections apply, except the two-connected
    /// limit, which gates only the connect action.
    DisconnectPeer {
        /// The opaque identity of the peer in the confirmed list.
        id: PeerId,
    },
    /// Enable or disable LDAC.
    SetLdac(bool),
    /// Enable or disable auto play/pause.
    SetAutoPlayPause(bool),
    /// Enable or disable the battery notice prompt.
    SetBatteryAlert(bool),
    /// Set the reported volume on a model that carries it in its state.
    SetVolume(u8),
    /// Enable or disable the voice prompt flag.
    ///
    /// The A3116 flag is read by its own targeted request; the A3035/A3040 flag
    /// is part of the state response.
    SetVoicePrompt(bool),
    /// Power the device off. There is no readable state to confirm the result.
    PowerOff,
    /// Enable or disable the low battery prompt.
    SetLowBatteryPrompt(bool),
    /// Enable or disable the wearing tone.
    SetWearingTone(bool),
    /// Enable or disable the A3953 ambient sound mode prompt.
    SetAmbientSoundPrompt(bool),
    /// Enable or disable the Dolby Audio flag on a model that reports it.
    SetDolbyAudio(bool),
    /// Enable or disable the Liberty 4 NC touch lock.
    SetTouchLock(bool),
    /// Enable or disable the side tone flag on a model that reports it.
    SetSideTone(bool),
    /// Set the write-only immersive-experience value of the P40i.
    ///
    /// The measured state does not report the current experience, so only the
    /// matching device acknowledgement accepts the change.
    SetImmersiveExperience(ImmersiveExperience),
    /// Set the transparency sub-mode of the measured extended sound modes.
    SetTransparencyMode(TransparencyMode),
    /// Set the extended noise-canceling sub-mode of the Liberty 4 NC and P40i.
    SetExtendedNoiseCancelingMode(NoiseCancelingMode),
    /// Set the Liberty 4 NC / P40i manual noise-canceling level (1-5).
    SetExtendedManualNoiseCanceling(u8),
    /// Set the Liberty 4 NC transportation scenario.
    SetTransportationMode(TransportationMode),
    /// Set the P40i multi-scene noise-canceling scenario.
    SetExtendedMultiSceneNoiseCanceling(MultiSceneNoiseCanceling),
    /// Set the extended wind-noise suppression flag.
    SetExtendedWindNoiseSuppression(bool),
    /// Set the Liberty 4 NC environment-detection flag.
    SetEnvironmentDetection(bool),
    /// Set the P40i ear-canal ANC flag.
    SetAncPersonalizedToEarCanal(bool),
    SetListeningMode(ListeningMode),
    /// Set the listening mode a D1301 selects when it powers on.
    SetDefaultListeningMode(ListeningMode),
    /// Enable or disable the noise canceling flag of a D1301.
    SetNoiseCanceling(bool),
    /// Set the action a D1301 applies after it detects sleep.
    SetPostSleepAudio(PostSleepAudio),
    /// Enable or disable the post-sleep audio switch of a D1301.
    SetAutoSwitchOnceAsleep(bool),
    /// Enable or disable the D1301 listening-mode prompt.
    SetListeningModePrompt(bool),
    /// Enable or disable the D1301 noise-canceling prompt.
    SetNoiseCancelingPrompt(bool),
    /// Enable or disable the D1301 incoming-calls alert while listening over
    /// Bluetooth.
    SetIncomingCallsDuringBluetoothMode(bool),
    /// Enable or disable the D1301 auto-power-off prompt.
    SetAutoPowerOffPrompt(bool),
    /// Read the auto-stop timer report of a D1301 (`15 03`).
    ReadAutoStopTimer,
    /// Read the alarm list of a D1301 (`14 01`).
    ReadAlarms,
    /// Run one read-only diagnostic probe from the fixed catalog (`01 01`,
    /// `01 03` or `01 04`).
    ///
    /// The probe catalog has no write command. The session executes the probe
    /// on the connection generation that admitted it and reports the typed
    /// [`CommandOutcome::Probe`]; a missing reply is a `Timeout` status inside
    /// the result, not a command failure.
    DiagnosticProbe(ProbeId),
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
    pub(crate) fn validate(self, device: DeviceState) -> Result<(), ModelError> {
        let model = device.model;
        let capabilities = model.capabilities();
        match self {
            Self::SetSoundModeStrength(setting)
                if !matches!(
                    setting.mode,
                    SoundMode::NoiseCanceling | SoundMode::Transparency
                ) =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetSoundMode(_) | Self::SetSoundModeStrength(_)
                if !capabilities.positioned_sound_mode_write =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetAmbientSoundMode(mode)
                if !capabilities.ambient_sound_mode_write || !model.supports_ambient_mode(mode) =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetAmbientNoiseCancelingMode(mode)
                if !capabilities.ambient_noise_canceling_mode_write
                    || !model.supports_ambient_noise_canceling_mode(mode) =>
            {
                Err(ModelError::InvalidNoiseCancelingModeWrite)
            }
            // The managed block writes only the fields the confirmed state reports;
            // the body builder refuses a value outside the model's legacy range.
            Self::SetManagedSoundMode(write)
                if !model.has_managed_sound_modes()
                    || device.managed_sound_mode_value(write.field).is_none() =>
            {
                Err(ModelError::InvalidSoundModeWrite)
            }
            Self::SetManagedSoundMode(_) => Ok(()),
            Self::SetGamingMode(_) if !capabilities.gaming_mode_write => {
                Err(ModelError::InvalidGamingModeWrite)
            }
            Self::SetButtonAction {
                button,
                gesture,
                action,
            }
            | Self::SetButtonActionForTws {
                button,
                gesture,
                action,
                ..
            } if !capabilities.button_configuration_write
                || (model.has_paired_layout()
                    && action.is_none_or(|action| {
                        !model.paired_button_action_supported(button, gesture, action)
                    }))
                || (!model.has_paired_layout()
                    && (!model.button_gesture_supported(gesture)
                        || action
                            .is_some_and(|action| !model.button_action_supported(action)))) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            // The call-button table of the A3330 is a second registration with
            // its own command; an entry or action outside it is refused before
            // any frame.
            Self::SetCallButtonAction {
                button,
                gesture,
                action,
            } if !model.call_button_supported(button, gesture)
                || action.is_some_and(|action| {
                    !model.call_button_action_supported(button, gesture, action)
                }) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::SetCallButtonAction {
                button,
                gesture,
                action,
            } => device
                .call_button_write(button, gesture, action)
                .map(|_| ()),
            Self::SetDualButtonAction { button, action }
                if !capabilities.button_configuration_write
                    || action.is_some_and(|action| {
                        !model.dual_button_action_supported(button, action)
                    }) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            Self::SetFamilyButtonAction { button, action }
            | Self::SetFamilyButtonActionForTws { button, action, .. }
                if !capabilities.button_configuration_write
                    || model
                        .family_button_actions(button)
                        .is_none_or(|actions| action.is_some_and(|a| !actions.contains(&a))) =>
            {
                Err(ModelError::InvalidButtonWrite)
            }
            // The action write is resolved against the confirmed state before
            // any frame, so an unrecognized TWS status or button block is a
            // typed refusal instead of a read the device cannot confirm.
            Self::SetFamilyButtonAction { button, action }
            | Self::SetFamilyButtonActionForTws { button, action, .. } => {
                device.family_button_write(button, action).map(|_| ())
            }
            Self::SetTouchTone(_) if !capabilities.touch_tone_write => {
                Err(ModelError::InvalidTouchToneWrite)
            }
            Self::SetNoiseCancelingMode(_)
            | Self::SetManualNoiseCanceling(_)
            | Self::SetAdaptiveNoiseCancelingSensitivity(_)
            | Self::SetWindNoiseSuppression(_)
            | Self::SetMultiSceneNoiseCanceling(_) => {
                let setting = self
                    .a3959_submode()
                    .expect("the arm lists every sub-mode command");
                device.a3959_submode_writes(setting).map(|_| ())
            }
            Self::ResetButtons if !capabilities.button_reset => Err(ModelError::InvalidButtonReset),
            Self::SetButtonsEnabled(_) if !capabilities.buttons_enabled_write => {
                Err(ModelError::InvalidButtonsEnabledWrite)
            }
            Self::SetColorfulLights(_) if !capabilities.colorful_lights_write => {
                Err(ModelError::InvalidColorfulLightsWrite)
            }
            Self::SetVolumeBalance(_) if !capabilities.volume_balance_write => {
                Err(ModelError::InvalidVolumeBalanceWrite)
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
            Self::SetListeningModePrompt(_) if !capabilities.listening_mode_prompt_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetNoiseCancelingPrompt(_) if !capabilities.noise_canceling_prompt_write => {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetIncomingCallsDuringBluetoothMode(_)
                if !capabilities.incoming_calls_during_bluetooth_mode_write =>
            {
                Err(ModelError::InvalidSleepSettingWrite)
            }
            Self::SetAutoPowerOffPrompt(_) if !capabilities.auto_power_off_prompt_write => {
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
            Self::SetCaseFeatures(_) if !capabilities.case_features_write => {
                Err(ModelError::InvalidCaseFeaturesWrite)
            }
            Self::SetSpatialAudio(write)
                if !capabilities.spatial_audio_write
                    || device.spatial_audio.is_none()
                    || write
                        .mode
                        .is_some_and(|mode| !model.spatial_audio_modes().contains(&mode))
                    || write.music_mode.is_some_and(|music_mode| {
                        !model.spatial_audio_music_modes().contains(&music_mode)
                    }) =>
            {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
            Self::SetSpatialAudioContent(mode)
                if !capabilities.spatial_audio_content_write
                    || device.spatial_audio.is_none()
                    || !model.spatial_audio_modes().contains(&mode) =>
            {
                Err(ModelError::InvalidSpatialAudioContentWrite)
            }
            Self::SetSpatialAudioTracking(mode)
                if !capabilities.spatial_audio_write
                    || device.spatial_audio.is_none()
                    || !model.spatial_audio_music_modes().contains(&mode) =>
            {
                Err(ModelError::InvalidSpatialAudioWrite)
            }
            Self::SetSoundLeakCompensation(_) if !capabilities.sound_leak_compensation_write => {
                Err(ModelError::InvalidSoundLeakCompensationWrite)
            }
            Self::SetCaseLanguage(_) if !capabilities.case_language_write => {
                Err(ModelError::InvalidCaseLanguageWrite)
            }
            // A one-field Easy Chat change writes both measured bytes, so a state
            // that does not report both of them cannot preserve the other field.
            Self::SetEasyChat(_) if !capabilities.easy_chat_write || device.easy_chat.is_none() => {
                Err(ModelError::InvalidEasyChatWrite)
            }
            Self::SetSurroundSound(_) if !capabilities.surround_sound_write => {
                Err(ModelError::InvalidSurroundSoundWrite)
            }
            Self::SetTouchLock(_) if !capabilities.touch_lock_write => {
                Err(ModelError::InvalidTouchLockWrite)
            }
            Self::SetPressSensitivity(value)
                if !capabilities.press_sensitivity_write
                    || device.press_sensitivity.is_none()
                    || value > 4 =>
            {
                Err(ModelError::InvalidPressSensitivityWrite)
            }
            Self::SetVolume(volume)
                if !capabilities.volume_write || !model.volume_is_writable(volume) =>
            {
                Err(ModelError::InvalidVolumeWrite)
            }
            Self::SetWearingDetection(_) if !capabilities.wearing_detection_write => {
                Err(ModelError::InvalidWearingDetectionWrite)
            }
            Self::SetButtonDoublePress(_) if !capabilities.button_double_press_write => {
                Err(ModelError::InvalidButtonConfigurationWrite)
            }
            Self::SetAmbientSoundModeCycle(_) if !capabilities.ambient_sound_mode_cycle_write => {
                Err(ModelError::InvalidAmbientSoundModeCycleWrite)
            }
            Self::SetLimitHighVolume { .. } | Self::SetLimitHighVolumeRefreshRate(_)
                if !capabilities.limit_high_volume_write =>
            {
                Err(ModelError::InvalidLimitHighVolumeWrite)
            }
            Self::SetWearingDetection(_) if !capabilities.wearing_detection_write => {
                Err(ModelError::InvalidWearingDetectionWrite)
            }
            Self::SetDualConnections(_) if !capabilities.dual_connections_write => {
                Err(ModelError::InvalidDualConnectionsWrite)
            }
            Self::ForgetPeer { .. } if !capabilities.dual_connections_peer_forget => {
                Err(ModelError::InvalidDualConnectionsPeer)
            }
            Self::ConnectPeer { .. } | Self::DisconnectPeer { .. }
                if !capabilities.dual_connections_peer_connect =>
            {
                Err(ModelError::InvalidDualConnectionsPeer)
            }
            Self::ConnectPeer { .. } | Self::DisconnectPeer { .. } => Ok(()),
            Self::SetLdac(_) if !capabilities.ldac_write => Err(ModelError::InvalidLdacWrite),
            Self::SetAutoPlayPause(_) if !capabilities.auto_play_pause_write => {
                Err(ModelError::InvalidAutoPlayPauseWrite)
            }
            Self::SetBatteryAlert(_) if !capabilities.battery_alert_write => {
                Err(ModelError::InvalidBatteryAlertWrite)
            }
            Self::SetVoicePrompt(_) if !capabilities.voice_prompt_write => {
                Err(ModelError::InvalidVoicePromptWrite)
            }
            Self::PowerOff if !capabilities.power_off => Err(ModelError::InvalidPowerOffAction),
            Self::SetLowBatteryPrompt(_) if !capabilities.low_battery_prompt_write => {
                Err(ModelError::InvalidLowBatteryPromptWrite)
            }
            Self::SetWearingTone(_) if !capabilities.wearing_tone_write => {
                Err(ModelError::InvalidWearingToneWrite)
            }
            Self::SetAmbientSoundPrompt(_) if !capabilities.ambient_sound_prompt_write => {
                Err(ModelError::InvalidAmbientSoundPromptWrite)
            }
            Self::SetDolbyAudio(_) if !capabilities.dolby_audio_write => {
                Err(ModelError::InvalidDolbyAudioWrite)
            }
            Self::SetSideTone(_) if !capabilities.side_tone_write => {
                Err(ModelError::InvalidSideToneWrite)
            }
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
            Self::SetImmersiveExperience(_) if !capabilities.immersive_experience_write => {
                Err(ModelError::InvalidImmersiveExperienceWrite)
            }
            Self::SetTransparencyMode(value) => {
                if device.model.capabilities().ambient_transparency_mode_write {
                    device.ambient_transparency_write_steps(value).map(|_| ())
                } else {
                    device
                        .extended_submode_writes(ExtendedSoundModeSetting::Transparency(value))
                        .map(|_| ())
                }
            }
            Self::SetExtendedNoiseCancelingMode(value) => device
                .extended_submode_writes(ExtendedSoundModeSetting::NoiseCanceling(value))
                .map(|_| ()),
            Self::SetExtendedManualNoiseCanceling(level) => device
                .extended_submode_writes(ExtendedSoundModeSetting::ManualNoiseCanceling(level))
                .map(|_| ()),
            Self::SetTransportationMode(value) => device
                .extended_submode_writes(ExtendedSoundModeSetting::Transportation(value))
                .map(|_| ()),
            Self::SetExtendedMultiSceneNoiseCanceling(value) => device
                .extended_submode_writes(ExtendedSoundModeSetting::MultiScene(value))
                .map(|_| ()),
            Self::SetExtendedWindNoiseSuppression(enabled) => device
                .extended_submode_writes(ExtendedSoundModeSetting::WindNoiseSuppression(enabled))
                .map(|_| ()),
            Self::SetEnvironmentDetection(enabled) => device
                .extended_submode_writes(ExtendedSoundModeSetting::EnvironmentDetection(enabled))
                .map(|_| ()),
            Self::SetAncPersonalizedToEarCanal(enabled) => device
                .anc_personalized_to_ear_canal_write(enabled)
                .map(|_| ()),
            Self::PowerOff
            | Self::SetSoundMode(_)
            | Self::SetSoundModeStrength(_)
            | Self::SetAmbientSoundMode(_)
            | Self::SetAmbientNoiseCancelingMode(_)
            | Self::SetGamingMode(_)
            | Self::SetButtonAction { .. }
            | Self::SetButtonActionForTws { .. }
            | Self::SetDualButtonAction { .. }
            | Self::SetTouchTone(_)
            | Self::ResetButtons
            | Self::SetButtonsEnabled(_)
            | Self::SetColorfulLights(_)
            | Self::SetVolumeBalance(_)
            | Self::SetAutoPowerOff(_)
            | Self::SetCaseFeatures(_)
            | Self::SetSpatialAudio(_)
            | Self::SetSpatialAudioContent(_)
            | Self::SetSpatialAudioTracking(_)
            | Self::SetSoundLeakCompensation(_)
            | Self::SetCaseLanguage(_)
            | Self::SetEasyChat(_)
            | Self::SetSurroundSound(_)
            | Self::SetPressSensitivity(_)
            | Self::SetButtonDoublePress(_)
            | Self::SetAmbientSoundModeCycle(_)
            | Self::SetLimitHighVolume { .. }
            | Self::SetLimitHighVolumeRefreshRate(_)
            | Self::SetWearingDetection(_)
            | Self::SetDualConnections(_)
            | Self::ForgetPeer { .. }
            | Self::SetLdac(_)
            | Self::SetAutoPlayPause(_)
            | Self::SetBatteryAlert(_)
            | Self::SetVolume(_)
            | Self::SetVoicePrompt(_)
            | Self::SetLowBatteryPrompt(_)
            | Self::SetWearingTone(_)
            | Self::SetAmbientSoundPrompt(_)
            | Self::SetDolbyAudio(_)
            | Self::SetTouchLock(_)
            | Self::SetSideTone(_)
            | Self::SetImmersiveExperience(_)
            | Self::SetListeningMode(_)
            | Self::SetDefaultListeningMode(_)
            | Self::SetNoiseCanceling(_)
            | Self::SetPostSleepAudio(_)
            | Self::SetAutoSwitchOnceAsleep(_)
            | Self::SetListeningModePrompt(_)
            | Self::SetNoiseCancelingPrompt(_)
            | Self::SetIncomingCallsDuringBluetoothMode(_)
            | Self::SetAutoPowerOffPrompt(_)
            | Self::ReadAutoStopTimer
            | Self::ReadAlarms
            | Self::DiagnosticProbe(_)
            | Self::DeleteAlarm(_)
            | Self::ApplyQuickPreset(_) => Ok(()),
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
            Self::SetDualButtonAction { .. } => {
                // The written action half depends on the reported TWS state.
                state.tws_status.is_none() || state.dual_buttons.is_none()
            }
            Self::SetAmbientSoundModeCycle(_) => match state.ambient_sound_mode_cycle {
                Some(AmbientSoundModeCycleState::Tws { .. }) => state.tws_status.is_none(),
                Some(AmbientSoundModeCycleState::Shared(_)) => false,
                None => state.settings.ambient_sound_mode_cycle.is_none(),
            },
            _ => false,
        }
    }

    /// Whether accepting this command replaces a deferred live-equalizer value.
    pub(crate) fn replaces_pending_equalizer(self) -> bool {
        matches!(self, Self::ApplyQuickPreset(preset) if preset.equalizer.is_some())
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

    /// Rejects a command the current confirmed state cannot confirm.
    ///
    /// The equalizer is unavailable with one earbud, and a button write needs a
    /// state that reports the changed half (and the enabled flag it enables).
    /// The button and equalizer checks run again on the fresh state read before
    /// the write, because the state can change between the dispatch and the
    /// transmission. The double-press configuration is also admitted by model:
    /// only the A3035/A3040 family reports the single configuration byte, so the
    /// command is rejected before it enters the queue on every other button
    /// model. An unrecognized wearing-detection byte refuses the write before
    /// the frame; the family layouts report an unknown byte as `None`.
    pub(crate) fn check_state(self, state: DeviceState) -> Result<(), DispatchError> {
        if self.requested_equalizer().is_some() && !state.equalizer_write_available() {
            return Err(DispatchError::EqualizerUnavailable);
        }
        if let Self::SetLdac(_) = self
            && state.model.capabilities().ldac_write
            && !state.ldac_write_available()
        {
            return Err(DispatchError::LdacUnavailable);
        }
        match self {
            Self::SetButtonDoublePress(_)
                if !state.model.capabilities().button_double_press_write =>
            {
                Err(DispatchError::UnsupportedButtonConfiguration)
            }
            Self::SetButtonAction {
                button,
                gesture,
                action,
            }
            | Self::SetButtonActionForTws {
                button,
                gesture,
                action,
                ..
            } => {
                if state.model.has_paired_layout() {
                    // A paired action outside the model's legacy table cannot be
                    // expressed by the one-write contract. A paired layout has
                    // no disabled sentinel in its action byte.
                    let Some(action) = action else {
                        return Err(DispatchError::ButtonsUnavailable);
                    };
                    state
                        .paired_button_write(button, gesture, action)
                        .map(|_| ())
                        .map_err(|_| DispatchError::ButtonsUnavailable)
                } else {
                    match state.button_write(button, gesture, action) {
                        Ok(_) => Ok(()),
                        Err(ModelError::ButtonUnavailable) => {
                            Err(DispatchError::ButtonsUnavailable)
                        }
                        // An unknown id is rejected by `validate` before any frame.
                        Err(_) => Ok(()),
                    }
                }
            }
            Self::SetFamilyButtonAction { button, action }
            | Self::SetFamilyButtonActionForTws { button, action, .. } => {
                match state.family_button_write(button, action) {
                    Ok(_) => Ok(()),
                    Err(ModelError::ButtonUnavailable) => Err(DispatchError::ButtonsUnavailable),
                    // A layout that reports no button block cannot confirm the
                    // write; the model capability alone does not prove the state.
                    Err(ModelError::InvalidButtonWrite)
                        if state.model.capabilities().button_configuration_write
                            && state.family_buttons.is_none() =>
                    {
                        Err(DispatchError::ButtonsUnavailable)
                    }
                    // An unknown id is rejected by `validate` before any frame.
                    Err(_) => Ok(()),
                }
            }
            Self::SetCallButtonAction {
                button,
                gesture,
                action,
            } => state
                .call_button_write(button, gesture, action)
                .map(|_| ())
                .map_err(|_| DispatchError::ButtonsUnavailable),
            Self::ResetButtons if state.model.has_paired_layout() => state
                .button_reset()
                .map_err(|_| DispatchError::ButtonsUnavailable),
            Self::SetColorfulLights(setting) => state
                .colorful_lights_write(setting)
                .map(|_| ())
                .map_err(|_| DispatchError::ColorfulLightsUnavailable),
            Self::SetVolumeBalance(balance) => state
                .volume_balance_write(balance)
                .map(|_| ())
                .map_err(|_| DispatchError::VolumeBalanceUnavailable),
            Self::SetWearingDetection(enabled) => match state.wearing_detection_write(enabled) {
                Ok(_) => Ok(()),
                // Only a model that registers the flag but reports a value the
                // decoder cannot confirm is refused here; a model without the
                // capability is rejected by `validate` as a typed model error.
                Err(ModelError::InvalidWearingDetectionWrite)
                    if state.model.capabilities().wearing_detection_write =>
                {
                    Err(DispatchError::WearingDetectionUnavailable)
                }
                Err(_) => Ok(()),
            },
            Self::SetTouchTone(enabled) => match state.touch_tone_write(enabled) {
                Ok(_) => Ok(()),
                // Only a model that registers the flag but reports a value the
                // decoder cannot confirm is refused here; a model without the
                // capability is rejected by `validate` as a typed model error.
                Err(ModelError::InvalidTouchToneWrite)
                    if state.model.capabilities().touch_tone_write =>
                {
                    Err(DispatchError::TouchToneUnavailable)
                }
                Err(_) => Ok(()),
            },
            Self::SetAmbientSoundModeCycle(_)
                if state.ambient_sound_mode_cycle.is_none()
                    && state.settings.ambient_sound_mode_cycle.is_none() =>
            {
                Err(DispatchError::AmbientSoundModeCycleUnavailable)
            }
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

/// One step of a resolved write.
///
/// Most writes are one frame resolved from the accepted state response. The
/// A3954 composite spatial transition is two steps: the enable frame is built
/// from the accepted state, and the disable frame resends the equalizer and
/// hear-id configuration, so it must be built from the state that confirms the
/// enable step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WriteStep {
    /// A frame resolved from the accepted state response.
    Frame {
        /// The wire command of the frame.
        command: [u8; 2],
        /// The frame body.
        body: Vec<u8>,
    },
    /// A step resolved from the state response that confirms the preceding
    /// frame; a response that does not report that frame's controls is a stale
    /// or contradictory answer and completes the command with a typed mismatch.
    Resolve {
        /// The write resolved against the confirming state response.
        target: WriteTarget,
        /// The spatial-audio controls the confirming response must report for
        /// the preceding frame.
        expected: SpatialAudioState,
    },
}

impl WriteStep {
    /// A frame ready to transmit.
    fn frame(command: [u8; 2], body: Vec<u8>) -> Self {
        Self::Frame { command, body }
    }

    /// A frame from the model's wire representation.
    fn from_wire((command, body): WireRequest) -> Self {
        Self::frame(command, body)
    }

    /// The command of the frame this step transmits, if it is already resolved.
    pub(crate) fn command(&self) -> Option<[u8; 2]> {
        match self {
            Self::Frame { command, .. } => Some(*command),
            Self::Resolve { .. } => None,
        }
    }
}

/// The final controls a resolved spatial-audio sequence must confirm.
fn spatial_audio_expectation(
    commands: &[SpatialAudioCommand],
) -> Result<SpatialAudioState, ModelError> {
    commands
        .last()
        .map(SpatialAudioCommand::expected)
        .ok_or(ModelError::InvalidSpatialAudioWrite)
}

/// Converts a resolved spatial-audio sequence into wire steps.
///
/// The A3953 rewrites the measured control block in one frame, so its sequence
/// is one frame. The A3954 composite is the enable frame followed by the
/// disable frame, which is resolved from the state response that confirms the
/// enable step: it resends the equalizer and hear-id configuration, so it cannot
/// be built from the state that predates the enable. `disable` is the requested
/// write with its enabled flag off, which the resolver rebuilds against the
/// confirming state.
fn spatial_audio_steps(
    commands: Vec<SpatialAudioCommand>,
    disable: SpatialAudioWrite,
) -> Vec<WriteStep> {
    let mut commands = commands.into_iter();
    let Some(enable) = commands.next() else {
        return Vec::new();
    };
    let enable_expected = enable.expected();
    let enable = WriteStep::frame(enable.command(), enable.body().to_vec());
    if commands.next().is_none() {
        return vec![enable];
    }
    // The A3954 composite is exactly the enable frame and the disable frame.
    debug_assert!(
        commands.next().is_none(),
        "a spatial-audio sequence has at most two frames"
    );
    vec![
        enable,
        WriteStep::Resolve {
            target: WriteTarget::SpatialAudio(SpatialAudioWrite {
                enabled: false,
                ..disable
            }),
            expected: enable_expected,
        },
    ]
}

/// The sub-mode and final model-specific controls a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtendedSoundModeExpectation {
    /// The requested sub-mode.
    setting: ExtendedSoundModeSetting,
    /// The complete final control block of the sub-mode migration, whichever
    /// width the model reports.
    writable_controls: Option<ExtendedSubmodeControls>,
}

/// The ambient mode and noise-canceling sub-mode a read-back must report.
///
/// The legacy workaround temporarily switches the ambient mode to noise
/// canceling, so the confirmation requires the complete final four-byte block:
/// the requested sub-mode, the restored ambient mode and the neighbouring
/// transparency and custom bytes echoed from the fresh state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientNoiseCancelingExpectation {
    /// The ambient mode the state reported before the write.
    pub(crate) ambient: SoundMode,
    /// The complete final `[ambient, sub-mode, transparency, custom]` block.
    pub(crate) block: [u8; 4],
}

/// The four-byte ambient block a transparency sub-mode read-back must report.
///
/// The legacy modifier changes a transparency sub-mode in one write that keeps
/// the reported ambient mode, so the confirmation requires the complete final
/// block: the requested sub-mode and the echoed neighbouring bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AmbientTransparencyExpectation {
    /// The complete final `[ambient, sub-mode, transparency, custom]` block.
    pub(crate) block: [u8; 4],
}

/// The A3959 sub-field and final block a read-back must report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct A3959SubmodeExpectation {
    /// The requested sub-field.
    setting: A3959SoundModeSetting,
    /// The complete final seven-byte block.
    controls: [u8; 7],
}

/// A requested write resolved against a fresh state response.
pub struct ResolvedWrite {
    /// The wire steps to transmit, in order.
    pub requests: Vec<WriteStep>,
    /// The value a read-back must report for an auto power off write.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The complete Easy Chat value a read-back must report.
    pub expected_easy_chat: Option<EasyChat>,
    /// The ambient mode and sub-mode a read-back must report for a
    /// noise-canceling sub-mode write.
    pub expected_ambient_noise_canceling: Option<AmbientNoiseCancelingExpectation>,
    /// The managed sound-mode field a read-back must report.
    pub expected_managed_sound_mode: Option<ManagedSoundModeWrite>,
    /// The ambient block a read-back must report for a transparency sub-mode
    /// write.
    pub expected_ambient_transparency: Option<AmbientTransparencyExpectation>,
    /// The extended sub-mode a read-back must report.
    pub expected_extended_sound_mode: Option<ExtendedSoundModeExpectation>,
    /// The A3959 sub-field and final block a read-back must report.
    pub expected_a3959_submode: Option<A3959SubmodeExpectation>,
    /// The ear-canal ANC flag a read-back must report.
    pub expected_anc_personalized: Option<bool>,
    /// The spatial-audio controls a read-back must report.
    pub expected_spatial_audio: Option<SpatialAudioState>,
    /// The curve a read-back must report on each equalizer channel.
    pub expected_equalizer: Option<[Option<EqualizerSetting>; 2]>,
    /// The action half a read-back must report for a button write.
    pub expected_button: Option<ButtonExpectation>,
    /// The action half a read-back must report for a paired-layout button write.
    pub expected_paired_button: Option<PairedButtonExpectation>,
    /// The colorful-light field a read-back must report.
    pub expected_colorful_lights: Option<ColorfulLightsWrite>,
    /// The volume balance a read-back must report.
    pub expected_volume_balance: Option<VolumeBalanceWrite>,
    /// The action half a read-back must report for a family button write.
    pub expected_family_button: Option<FamilyButtonExpectation>,
    /// The complete button status a read-back must report for a dual-battery
    /// button write.
    pub expected_dual_button: Option<DualButtonStatus>,
    /// How a read-back must report the ambient sound mode cycle of a dual-battery
    /// model.
    pub expected_cycle: Option<AmbientSoundModeCycleState>,
    /// The value a read-back must report for a high-volume limiter write.
    pub expected_limit_high_volume: Option<LimitHighVolume>,
}

/// The values a fresh state response must report for a resolved write.
///
/// The fields are the resolved expectations of one write; absent values are
/// writes whose confirmation does not compare them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExpectedValues {
    /// The auto power off value a read-back must report.
    pub auto_power_off: Option<AutoPowerOff>,
    /// The complete Easy Chat value a read-back must report.
    pub easy_chat: Option<EasyChat>,
    /// The ambient mode and sub-mode a read-back must report for a
    /// noise-canceling sub-mode write.
    pub ambient_noise_canceling: Option<AmbientNoiseCancelingExpectation>,
    /// The managed sound-mode field a read-back must report.
    pub managed_sound_mode: Option<ManagedSoundModeWrite>,
    /// The ambient block a read-back must report for a transparency sub-mode
    /// write.
    pub ambient_transparency: Option<AmbientTransparencyExpectation>,
    /// The extended sub-mode a read-back must report.
    pub extended_sound_mode: Option<ExtendedSoundModeExpectation>,
    /// The A3959 sub-field and final block a read-back must report.
    pub a3959_submode: Option<A3959SubmodeExpectation>,
    /// The ear-canal ANC flag a read-back must report.
    pub anc_personalized: Option<bool>,
    /// The spatial-audio controls a read-back must report.
    pub spatial_audio: Option<SpatialAudioState>,
    /// The curve a read-back must report on each equalizer channel.
    pub equalizer: Option<[Option<EqualizerSetting>; 2]>,
    /// The action half a read-back must report for a button write.
    pub button: Option<ButtonExpectation>,
    /// The action half a read-back must report for a paired-layout button write.
    pub paired_button: Option<PairedButtonExpectation>,
    /// The colorful-light field a read-back must report.
    pub colorful_lights: Option<ColorfulLightsWrite>,
    /// The volume balance a read-back must report.
    pub volume_balance: Option<VolumeBalanceWrite>,
    /// The action half a read-back must report for a family button write.
    pub family_button: Option<FamilyButtonExpectation>,
    /// The complete button status a read-back must report for a dual-battery
    /// button write.
    pub dual_button: Option<DualButtonStatus>,
    /// How a read-back must report the ambient sound mode cycle of a dual-battery
    /// model.
    pub cycle: Option<AmbientSoundModeCycleState>,
    /// The high-volume limiter value a read-back must report.
    pub limit_high_volume: Option<LimitHighVolume>,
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
    /// A positioned write that may change only the strength of the active mode.
    SoundModeStrength(SoundModeSetting),
    /// An ambient-mode change without a scale.
    AmbientMode(SoundMode),
    /// One managed sound-mode field change.
    ManagedSoundMode(ManagedSoundModeWrite),
    /// A noise-canceling sub-mode change of the shared four-byte ambient block.
    AmbientNoiseCancelingMode(AmbientNoiseCancelingMode),
    /// A gaming-mode flag change.
    GamingMode(bool),
    /// An auto power off value change.
    AutoPowerOff(AutoPowerOffSetting),
    /// A case-feature toggle change.
    CaseFeatures(CaseFeatures),
    /// A spatial-audio controls change.
    SpatialAudio(SpatialAudioWrite),
    /// A spatial-audio playback-profile change.
    SpatialAudioContent(SpatialAudioMode),
    /// A spatial-audio stage-variant change.
    SpatialAudioTracking(SpatialAudioMusicMode),
    /// A sound leak compensation flag change.
    SoundLeakCompensation(bool),
    /// The shared surround-sound flag change.
    SurroundSound(bool),
    /// A charging-case language change.
    CaseLanguage(CaseLanguage),
    /// One Easy Chat field change resolved against the reported current value.
    EasyChat(EasyChatSetting),
    /// A press sensitivity change.
    PressSensitivity(u8),
    /// A volume change.
    Volume(u8),
    /// A double-press button action change.
    ButtonConfiguration(Option<ButtonAction>),
    /// An ambient sound mode cycle change.
    AmbientSoundModeCycle(AmbientSoundModeCycle),
    /// A high-volume limiter enable flag and limit change.
    LimitHighVolume {
        /// Whether the limiter is enabled.
        enabled: bool,
        /// The limit in decibels.
        db_limit: u8,
    },
    /// A high-volume limiter refresh-rate change.
    LimitHighVolumeRefreshRate(VolumeLimitRefreshRate),
    /// A wearing-detection flag change.
    WearingDetection(bool),
    /// A touch-tone flag change.
    TouchTone(bool),
    /// One A3959 sound-mode sub-field change.
    A3959Submode(A3959SoundModeSetting),
    /// One family button's action change.
    FamilyButtonAction {
        /// The button whose action changes.
        button: FamilyButton,
        /// The requested action id, or none to disable the button.
        action: Option<u8>,
        /// When present, the fresh state must select this TWS half.
        expected_tws: Option<bool>,
    },
    /// A dual-connections flag change.
    DualConnections(bool),
    /// An LDAC flag change.
    Ldac(bool),
    /// An auto play/pause flag change.
    AutoPlayPause(bool),
    /// A battery notice flag change.
    BatteryAlert(bool),
    /// A voice prompt flag change.
    VoicePrompt(bool),
    /// A low battery prompt flag change.
    LowBatteryPrompt(bool),
    /// A wearing-tone flag change.
    WearingTone(bool),
    /// An ambient sound mode prompt flag change.
    AmbientSoundPrompt(bool),
    /// A Dolby Audio flag change.
    DolbyAudio(bool),
    /// A side tone flag change.
    SideTone(bool),
    /// A touch lock flag change.
    TouchLock(bool),
    /// The power off action.
    PowerOff,
    /// A D1301 sleep setting change.
    D1301(D1301Setting),
    /// An equalizer curve change.
    Equalizer(EqualizerSetting),
    /// One button's action change.
    ButtonAction {
        /// The earbud whose button changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The requested action id, or none to disable the button.
        action: Option<u8>,
        /// When present, the fresh state must select this TWS half.
        expected_tws: Option<bool>,
    },
    /// One dual-battery button's action change.
    DualButtonAction {
        /// The button whose action changes.
        button: DualButton,
        /// The requested action id, or none to disable the button.
        action: Option<u8>,
    },
    /// One call-button action change of the A3330's second table.
    CallButtonAction {
        /// The button whose call action changes.
        button: Button,
        /// The press gesture of that button.
        gesture: Gesture,
        /// The requested action id, or none to disable the entry.
        action: Option<u8>,
    },
    /// The reset-buttons action, accepted by the device acknowledgement only.
    ResetButtons,
    /// A buttons-enabled flag change on a paired model.
    ButtonsEnabled(bool),
    /// One colorful-light field change.
    ColorfulLights(ColorfulLightsSetting),
    /// A volume-balance change.
    VolumeBalance(i8),
    /// A write-only immersive-experience change.
    ImmersiveExperience(ImmersiveExperience),
    /// One extended sound-mode sub-mode change.
    ExtendedSoundMode(ExtendedSoundModeSetting),
    /// The P40i ear-canal ANC flag change.
    AncPersonalized(bool),
}

impl WriteTarget {
    /// Whether this write is an action without a readable confirmation.
    pub(crate) fn is_action(self) -> bool {
        matches!(self, Self::PowerOff)
    }

    /// Whether a matching acknowledgement alone confirms this write.
    ///
    /// The P40i immersive experience and the A3909 custom EQ gains are
    /// unavailable in the state response.
    pub(crate) fn is_ack_only(self, model: ModelDriver) -> bool {
        match self {
            Self::ImmersiveExperience(_) => true,
            Self::Equalizer(setting) => model.equalizer_write_is_ack_only(setting),
            _ => false,
        }
    }

    /// The command whose response confirms the write.
    ///
    /// The A3116 voice prompt flag is read by its own targeted request; every
    /// other acknowledged write is confirmed by the bulk state response.
    pub(crate) fn read_back_command(self, model: ModelDriver) -> [u8; 2] {
        match self {
            Self::VoicePrompt(_) if model == ModelDriver::A3116 => A3116_VOICE_PROMPT_READ_COMMAND,
            Self::SoundMode(_)
            | Self::SoundModeStrength(_)
            | Self::AmbientMode(_)
            | Self::ManagedSoundMode(_)
            | Self::AmbientNoiseCancelingMode(_)
            | Self::GamingMode(_)
            | Self::AutoPowerOff(_)
            | Self::CaseFeatures(_)
            | Self::SpatialAudio(_)
            | Self::SpatialAudioContent(_)
            | Self::SpatialAudioTracking(_)
            | Self::SoundLeakCompensation(_)
            | Self::CaseLanguage(_)
            | Self::EasyChat(_)
            | Self::SurroundSound(_)
            | Self::PressSensitivity(_)
            | Self::Volume(_)
            | Self::PowerOff
            | Self::Equalizer(_)
            | Self::ButtonAction { .. }
            | Self::CallButtonAction { .. }
            | Self::DualButtonAction { .. }
            | Self::FamilyButtonAction { .. }
            | Self::TouchTone(_)
            | Self::A3959Submode(_)
            | Self::ResetButtons
            | Self::ButtonConfiguration(_)
            | Self::AmbientSoundModeCycle(_)
            | Self::LimitHighVolume { .. }
            | Self::LimitHighVolumeRefreshRate(_)
            | Self::WearingDetection(_)
            | Self::DualConnections(_)
            | Self::Ldac(_)
            | Self::AutoPlayPause(_)
            | Self::BatteryAlert(_)
            | Self::VoicePrompt(_)
            | Self::LowBatteryPrompt(_)
            | Self::WearingTone(_)
            | Self::AmbientSoundPrompt(_)
            | Self::DolbyAudio(_)
            | Self::TouchLock(_)
            | Self::SideTone(_)
            | Self::ButtonsEnabled(_)
            | Self::ColorfulLights(_)
            | Self::VolumeBalance(_)
            | Self::ExtendedSoundMode(_)
            | Self::AncPersonalized(_) => model.state_command(),
            // The immersive experience is write-only: the acknowledgement is
            // the confirmation, so no state read confirms it.
            Self::ImmersiveExperience(_) => model.state_command(),
            Self::D1301(_) => model.state_command(),
        }
    }

    /// How the device reports the write's result.
    ///
    /// The legacy driver writes the flag-only commands of the A3035/A3040
    /// family without waiting for a response and confirms the LDAC flag with the
    /// dedicated `01 7F` request. The A3116 voice prompt is acknowledged and
    /// then read by its own targeted request.
    pub(crate) fn confirmation(self, model: ModelDriver) -> Confirmation {
        match self {
            // The A3035/A3040 family sets the flag without waiting and confirms
            // it with the dedicated request; a paired model reports the flag in
            // its bulk state and acknowledges the write.
            Self::Ldac(_) if !model.has_paired_layout() => {
                Confirmation::Targeted(LDAC_STATE_COMMAND)
            }
            Self::VoicePrompt(_) if model == ModelDriver::A3116 => Confirmation::Acknowledged,
            Self::TouchTone(_) if model.has_paired_layout() => Confirmation::StateRead,
            // The A3947 touch tone and sound leak compensation are written by
            // the legacy flag module, which sends without waiting for a reply.
            Self::TouchTone(_) | Self::SoundLeakCompensation(_)
                if matches!(model, ModelDriver::A3947 | ModelDriver::A3955) =>
            {
                Confirmation::StateRead
            }
            Self::AutoPlayPause(_)
            | Self::BatteryAlert(_)
            | Self::VoicePrompt(_)
            | Self::LowBatteryPrompt(_)
            | Self::WearingTone(_)
            | Self::AmbientSoundPrompt(_)
            | Self::DolbyAudio(_)
            | Self::SurroundSound(_)
            | Self::TouchLock(_)
            | Self::SideTone(_) => Confirmation::StateRead,
            // The D1301 legacy flag registration sends the prompt and
            // buttons-enabled writes without waiting for a response and
            // confirms them from the bulk state, so a missing acknowledgement
            // must not turn an applied write into a failure.
            Self::D1301(setting) if setting.confirms_with_state_read() => Confirmation::StateRead,
            Self::ButtonsEnabled(_) if model == ModelDriver::D1301 => Confirmation::StateRead,
            _ => Confirmation::Acknowledged,
        }
    }

    /// Whether the write's body is the enabled flag alone, sent without a state
    /// echo; used for the targeted LDAC confirmation.
    pub(crate) fn targeted_expected(self) -> Option<bool> {
        match self {
            Self::Ldac(enabled) => Some(enabled),
            _ => None,
        }
    }

    /// Builds the write requests from a fresh state response and its raw bytes.
    ///
    /// The equalizer write echoes the state's hear-id fields, so it needs the
    /// raw response next to the decoded one. The high-volume limiter resolves
    /// the field it leaves unchanged from the same response.
    pub(crate) fn write_body(
        self,
        state: DeviceState,
        raw_state: &[u8],
    ) -> Result<ResolvedWrite, ModelError> {
        let mut resolved = ResolvedWrite {
            requests: Vec::new(),
            expected_auto_power_off: None,
            expected_easy_chat: None,
            expected_ambient_noise_canceling: None,
            expected_managed_sound_mode: None,
            expected_ambient_transparency: None,
            expected_spatial_audio: None,
            expected_equalizer: None,
            expected_button: None,
            expected_paired_button: None,
            expected_colorful_lights: None,
            expected_volume_balance: None,
            expected_family_button: None,
            expected_dual_button: None,
            expected_cycle: None,
            expected_limit_high_volume: None,
            expected_extended_sound_mode: None,
            expected_a3959_submode: None,
            expected_anc_personalized: None,
        };
        let request = |command: [u8; 2], body: Vec<u8>| vec![WriteStep::frame(command, body)];
        resolved.requests = match self {
            Self::SoundMode(setting) | Self::SoundModeStrength(setting) => request(
                SOUND_MODE_COMMAND,
                state.sound_mode_write(setting)?.bytes().to_vec(),
            ),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::A3947 | ModelDriver::A3955) =>
            {
                request(
                    SOUND_MODE_COMMAND,
                    state.extended_sound_mode_write(mode)?.to_vec(),
                )
            }
            Self::AmbientMode(mode)
                if matches!(
                    state.model,
                    ModelDriver::A3027
                        | ModelDriver::A3030
                        | ModelDriver::A3028
                        | ModelDriver::A3029
                        | ModelDriver::A3031
                        | ModelDriver::A3931
                        | ModelDriver::A3933
                        | ModelDriver::A3935
                        | ModelDriver::A3939
                ) =>
            {
                request(SOUND_MODE_COMMAND, state.sound_modes_write(mode)?.to_vec())
            }
            Self::AmbientMode(mode)
                if matches!(
                    state.model,
                    ModelDriver::A3936 | ModelDriver::A3952 | ModelDriver::A3968
                ) =>
            {
                request(SOUND_MODE_COMMAND, state.dual_sound_mode_write(mode)?)
            }
            Self::AmbientMode(mode) if state.model == ModelDriver::A3959 => request(
                SOUND_MODE_COMMAND,
                state.a3959_sound_mode_write(mode)?.to_vec(),
            ),
            Self::AmbientMode(mode)
                if matches!(state.model, ModelDriver::D1202 | ModelDriver::D1202C) =>
            {
                request(
                    SOUND_MODE_COMMAND,
                    state.d1202_sound_mode_write(mode)?.to_vec(),
                )
            }
            Self::AmbientMode(mode) => {
                request(SOUND_MODE_COMMAND, state.ambient_sound_mode_write(mode)?)
            }
            Self::ManagedSoundMode(write) => {
                resolved.expected_managed_sound_mode = Some(write);
                request(SOUND_MODE_COMMAND, state.managed_sound_mode_write(write)?)
            }
            Self::AmbientNoiseCancelingMode(mode) => {
                let current_block = state
                    .ambient_sound_mode_block()
                    .ok_or(ModelError::InvalidNoiseCancelingModeWrite)?;
                let bodies = state.ambient_noise_canceling_write_steps(mode)?;
                // A request for the reported sub-mode sends no frame; the fresh
                // pre-read already reports the target block.
                let block = bodies.last().copied().unwrap_or(current_block);
                resolved.expected_ambient_noise_canceling =
                    Some(AmbientNoiseCancelingExpectation {
                        ambient: state
                            .sound_mode
                            .ok_or(ModelError::InvalidNoiseCancelingModeWrite)?,
                        block,
                    });
                bodies
                    .into_iter()
                    .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body.to_vec()))
                    .collect()
            }
            Self::GamingMode(enabled) => request(
                state.model.gaming_mode_command(),
                state.gaming_mode_write(enabled)?.to_vec(),
            ),
            Self::AutoPowerOff(setting) => {
                let write = state.auto_power_off_write(setting)?;
                resolved.expected_auto_power_off = Some(write.expected());
                request(write.command(), write.body().to_vec())
            }
            Self::CaseFeatures(setting) => request(
                CASE_FEATURES_COMMAND,
                state.case_features_write(setting)?.to_vec(),
            ),
            Self::SpatialAudio(write) => {
                let commands = state.spatial_audio_commands(write, raw_state)?;
                resolved.expected_spatial_audio = Some(spatial_audio_expectation(&commands)?);
                spatial_audio_steps(commands, write)
            }
            Self::SpatialAudioContent(content) => {
                let commands = state.spatial_audio_content_commands(content, raw_state)?;
                resolved.expected_spatial_audio = Some(spatial_audio_expectation(&commands)?);
                // The disable step keeps the requested profile and the
                // confirmed stage variant, and forces the enabled flag off.
                let disable = SpatialAudioWrite {
                    enabled: false,
                    mode: Some(content),
                    music_mode: None,
                };
                spatial_audio_steps(commands, disable)
            }
            Self::SpatialAudioTracking(tracking) => {
                let current = state
                    .spatial_audio
                    .ok_or(ModelError::InvalidSpatialAudioWrite)?;
                let write = SpatialAudioWrite {
                    enabled: current.enabled,
                    mode: None,
                    music_mode: Some(tracking),
                };
                let commands = state.spatial_audio_commands(write, raw_state)?;
                resolved.expected_spatial_audio = Some(spatial_audio_expectation(&commands)?);
                spatial_audio_steps(commands, write)
            }
            Self::SoundLeakCompensation(enabled) => {
                let command = match state.model {
                    ModelDriver::A3947 => A3947_SOUND_LEAK_COMPENSATION_COMMAND,
                    ModelDriver::A3954 => SOUND_LEAK_COMPENSATION_COMMAND,
                    ModelDriver::A3957 => A3957_SOUND_LEAK_COMPENSATION_COMMAND,
                    _ => return Err(ModelError::InvalidSoundLeakCompensationWrite),
                };
                request(
                    command,
                    state.sound_leak_compensation_write(enabled)?.to_vec(),
                )
            }
            Self::SurroundSound(enabled) => request(
                SURROUND_SOUND_COMMAND,
                state.surround_sound_write(enabled)?.to_vec(),
            ),
            Self::TouchLock(enabled) => request(
                A3947_TOUCH_LOCK_COMMAND,
                state.touch_lock_write(enabled)?.to_vec(),
            ),
            Self::CaseLanguage(language) => request(
                CASE_LANGUAGE_COMMAND,
                state.case_language_write(language)?.to_vec(),
            ),
            Self::EasyChat(setting) => {
                // The legacy state modifier sends both measured fields; the
                // confirmed state supplies the field this change keeps. A state
                // without recognized values admits no frame.
                let current = state.easy_chat.ok_or(ModelError::InvalidEasyChatWrite)?;
                resolved.expected_easy_chat = Some(setting.expected(current));
                request(EASY_CHAT_COMMAND, setting.write_body(current).to_vec())
            }
            Self::PressSensitivity(value) => request(
                PRESS_SENSITIVITY_COMMAND,
                state.press_sensitivity_write(value)?.to_vec(),
            ),
            Self::Volume(volume) => {
                let (command, body) = state.volume_write(volume)?;
                request(command, body)
            }
            Self::VoicePrompt(enabled) if state.model == ModelDriver::A3116 => {
                let (command, body) = state.voice_prompt_write(enabled)?;
                request(command, body)
            }
            Self::VoicePrompt(enabled) if state.model == ModelDriver::A3876 => {
                // The V20i reports the flag in its bulk state and writes the
                // same `01 90` command; a fresh state response confirms it.
                let (command, body) = state.voice_prompt_write(enabled)?;
                request(command, body)
            }
            Self::VoicePrompt(enabled) => {
                // The single-family flag is part of the state response; an
                // unrecognized byte leaves it unavailable and admits no write.
                if state.settings.voice_prompt.is_none() {
                    return Err(ModelError::InvalidVoicePromptWrite);
                }
                request(VOICE_PROMPT_COMMAND, vec![u8::from(enabled)])
            }
            Self::PowerOff => {
                let (command, body) = state.power_off_request()?;
                request(command, body)
            }
            Self::Equalizer(setting) => {
                if !self.is_ack_only(state.model) {
                    resolved.expected_equalizer =
                        Some(state.model.equalizer_expected_channels(setting));
                }
                state
                    .model
                    .equalizer_write_requests(setting, raw_state)?
                    .into_iter()
                    .map(WriteStep::from_wire)
                    .collect()
            }
            Self::ButtonAction {
                button,
                gesture,
                action,
                ..
            } => {
                if state.model.has_paired_layout() {
                    let action = action.ok_or(ModelError::InvalidButtonWrite)?;
                    let write = state.paired_button_write(button, gesture, action)?;
                    resolved.expected_paired_button = Some(write.expected());
                    request(BUTTON_CONFIGURATION_COMMAND, write.body().to_vec())
                } else {
                    let write = state.button_write(button, gesture, action)?;
                    resolved.expected_button = Some(write.expected());
                    let mut requests = vec![WriteStep::frame(
                        BUTTON_CONFIGURATION_COMMAND,
                        write.body().to_vec(),
                    )];
                    // Enabling a disabled button is the legacy two-frame sequence:
                    // the action frame, then the `04 83` enabled-flag frame. Both
                    // frames are one operation, each waits for its own
                    // acknowledgement and the fresh read-back confirms the result;
                    // a missed acknowledgement stops the sequence.
                    if let Some(enabled) = write.enabled() {
                        requests.push(WriteStep::frame(BUTTON_ENABLED_COMMAND, enabled.to_vec()));
                    }
                    requests
                }
            }
            Self::CallButtonAction {
                button,
                gesture,
                action,
            } => {
                let write = state.call_button_write(button, gesture, action)?;
                resolved.expected_paired_button = Some(write.expected());
                request(CALL_BUTTON_CONFIGURATION_COMMAND, write.body().to_vec())
            }
            Self::DualButtonAction { button, action } => {
                let write = state.dual_button_write(button, action)?;
                resolved.expected_dual_button = Some(write.expected);
                let mut requests = vec![WriteStep::frame(write.command, write.body.to_vec())];
                if let Some(follow_up) = write.follow_up {
                    requests.push(WriteStep::frame(follow_up.command, follow_up.body.to_vec()));
                }
                requests
            }
            Self::ResetButtons => {
                state.button_reset()?;
                request(BUTTON_RESET_COMMAND, Vec::new())
            }
            Self::ButtonConfiguration(action) => {
                // An unknown or absent configuration cannot admit a write.
                if state.settings.button_double_press.is_none() {
                    return Err(ModelError::InvalidButtonConfigurationWrite);
                }
                request(
                    BUTTON_CONFIGURATION_COMMAND,
                    vec![
                        0,
                        0,
                        action.map_or(ButtonAction::DISABLED, ButtonAction::wire),
                    ],
                )
            }
            Self::AmbientSoundModeCycle(cycle) => {
                if state.ambient_sound_mode_cycle.is_some() {
                    // The dual-battery models report a TWS-aware cycle and
                    // preserve the variant of the other TWS state.
                    let write = state.ambient_sound_mode_cycle_write(cycle)?;
                    resolved.expected_cycle = Some(write.expected);
                    request(SOUND_MODE_CYCLE_COMMAND, write.body.to_vec())
                } else {
                    if state.settings.ambient_sound_mode_cycle.is_none() {
                        return Err(ModelError::InvalidAmbientSoundModeCycleWrite);
                    }
                    request(SOUND_MODE_CYCLE_COMMAND, vec![cycle.encode()])
                }
            }
            Self::LimitHighVolume { enabled, db_limit } => {
                let current = state
                    .settings
                    .limit_high_volume
                    .ok_or(ModelError::InvalidLimitHighVolumeWrite)?;
                if !state.model.high_volume_limit_is_writable(db_limit) {
                    return Err(ModelError::InvalidLimitHighVolumeWrite);
                }
                resolved.expected_limit_high_volume = Some(LimitHighVolume {
                    enabled,
                    db_limit,
                    refresh_rate: current.refresh_rate,
                });
                request(LIMIT_HIGH_VOLUME_COMMAND, vec![u8::from(enabled), db_limit])
            }
            Self::LimitHighVolumeRefreshRate(refresh_rate) => {
                let current = state
                    .settings
                    .limit_high_volume
                    .ok_or(ModelError::InvalidLimitHighVolumeWrite)?;
                resolved.expected_limit_high_volume = Some(LimitHighVolume {
                    enabled: current.enabled,
                    db_limit: current.db_limit,
                    refresh_rate,
                });
                request(
                    LIMIT_HIGH_VOLUME_REFRESH_RATE_COMMAND,
                    vec![refresh_rate.encode()],
                )
            }
            Self::DualConnections(enabled) => {
                let body = state.dual_connections_write(enabled)?;
                request(DUAL_CONNECTIONS_COMMAND, body.to_vec())
            }
            Self::Ldac(enabled) => {
                // Paired models report the flag in the bulk state; the
                // A3035/A3040 family reports it in the settings snapshot and
                // confirms the write with the dedicated request.
                let body = state.ldac_write(enabled)?;
                request(LDAC_COMMAND, body.to_vec())
            }
            Self::AutoPlayPause(enabled) => {
                if state.settings.auto_play_pause.is_none() {
                    return Err(ModelError::InvalidAutoPlayPauseWrite);
                }
                request(AUTO_PLAY_PAUSE_COMMAND, vec![u8::from(enabled)])
            }
            Self::BatteryAlert(enabled) => {
                if state.settings.battery_alert.is_none() {
                    return Err(ModelError::InvalidBatteryAlertWrite);
                }
                request(BATTERY_PROMPT_COMMAND, vec![u8::from(enabled)])
            }
            Self::LowBatteryPrompt(enabled) => {
                let body = state.low_battery_prompt_write(enabled)?;
                let command = if matches!(
                    state.model,
                    ModelDriver::A3062
                        | ModelDriver::A3330
                        | ModelDriver::A3388
                        | ModelDriver::A3947
                        | ModelDriver::A3953
                        | ModelDriver::A3954
                        | ModelDriver::A3955
                        | ModelDriver::A3957
                        | ModelDriver::A3959
                        | ModelDriver::D1101
                        | ModelDriver::D1202
                        | ModelDriver::D1202C
                        | ModelDriver::D1301
                ) {
                    A3062_LOW_BATTERY_PROMPT_COMMAND
                } else {
                    LOW_BATTERY_PROMPT_COMMAND
                };
                request(command, body.to_vec())
            }
            Self::WearingTone(enabled) => {
                let body = state.wearing_tone_write(enabled)?;
                request(WEARING_TONE_COMMAND, body.to_vec())
            }
            Self::AmbientSoundPrompt(enabled) => {
                let body = state.ambient_sound_prompt_write(enabled)?;
                request(AMBIENT_SOUND_PROMPT_COMMAND, body.to_vec())
            }
            Self::DolbyAudio(enabled) => {
                if state.settings.dolby_audio.is_none() {
                    return Err(ModelError::InvalidDolbyAudioWrite);
                }
                request(DOLBY_AUDIO_COMMAND, vec![u8::from(enabled)])
            }
            Self::SideTone(enabled) => {
                // The side tone flag is published as part of the bulk state.
                if state.side_tone.is_none() {
                    return Err(ModelError::InvalidSideToneWrite);
                }
                request(SIDE_TONE_COMMAND, vec![u8::from(enabled)])
            }
            Self::WearingDetection(enabled) => {
                let body = state.wearing_detection_write(enabled)?;
                request(WEARING_DETECTION_COMMAND, body.to_vec())
            }
            Self::TouchTone(enabled) => {
                let body = state.touch_tone_write(enabled)?;
                request(TOUCH_TONE_COMMAND, body.to_vec())
            }
            Self::A3959Submode(setting) => {
                resolved.expected_a3959_submode = Some(A3959SubmodeExpectation {
                    setting,
                    controls: state
                        .a3959_submode_write_target(setting)?
                        .ok_or(ModelError::InvalidSoundModeWrite)?,
                });
                state
                    .a3959_submode_writes(setting)?
                    .into_iter()
                    .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body.to_vec()))
                    .collect()
            }
            Self::FamilyButtonAction { button, action, .. } => {
                let write = state.family_button_write(button, action)?;
                resolved.expected_family_button = Some(write.expected());
                let mut requests = vec![WriteStep::frame(
                    BUTTON_CONFIGURATION_COMMAND,
                    write.body().to_vec(),
                )];
                // The legacy modifier sends the enabled flag as a second frame
                // when enabling a disabled button; both frames are one operation
                // and the fresh read-back confirms the result.
                if let Some(enabled) = write.enabled() {
                    requests.push(WriteStep::frame(BUTTON_ENABLED_COMMAND, enabled.to_vec()));
                }
                requests
            }
            Self::ButtonsEnabled(enabled) => {
                let body = state.buttons_enabled_write(enabled)?;
                request(BUTTONS_ENABLED_COMMAND, body.to_vec())
            }
            Self::ColorfulLights(setting) => {
                let write = state.colorful_lights_write(setting)?;
                resolved.expected_colorful_lights = Some(write);
                request(setting.command(), write.body().to_vec())
            }
            Self::VolumeBalance(balance) => {
                let write = state.volume_balance_write(balance)?;
                resolved.expected_volume_balance = Some(write);
                request(VOLUME_BALANCE_COMMAND, write.body().to_vec())
            }
            Self::ImmersiveExperience(experience) => request(
                IMMERSIVE_EXPERIENCE_COMMAND,
                state.immersive_experience_write(experience)?.to_vec(),
            ),
            Self::ExtendedSoundMode(setting) => {
                // The shared four-byte ambient block selects a transparency
                // sub-mode on the A3931/A3935 and A3933/A3939; every other
                // extended sub-mode uses the measured control block.
                if let ExtendedSoundModeSetting::Transparency(target) = setting
                    && state.model.capabilities().ambient_transparency_mode_write
                {
                    let current_block = state
                        .ambient_sound_mode_block()
                        .ok_or(ModelError::InvalidTransparencyModeWrite)?;
                    let bodies = state.ambient_transparency_write_steps(target)?;
                    // A request for the reported sub-mode sends no frame; the
                    // fresh pre-read already reports the target block.
                    let block = bodies.last().copied().unwrap_or(current_block);
                    resolved.expected_ambient_transparency =
                        Some(AmbientTransparencyExpectation { block });
                    bodies
                        .into_iter()
                        .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body.to_vec()))
                        .collect()
                } else {
                    resolved.expected_extended_sound_mode = Some(ExtendedSoundModeExpectation {
                        setting,
                        writable_controls: state.extended_submode_write_target(setting)?,
                    });
                    state
                        .extended_submode_writes(setting)?
                        .into_iter()
                        .map(|body| WriteStep::frame(SOUND_MODE_COMMAND, body))
                        .collect()
                }
            }
            Self::AncPersonalized(enabled) => {
                resolved.expected_anc_personalized = Some(enabled);
                request(
                    ANC_PERSONALIZED_TO_EAR_CANAL_COMMAND,
                    state.anc_personalized_to_ear_canal_write(enabled)?.to_vec(),
                )
            }
            Self::D1301(setting) => {
                if !setting.is_reported(state) {
                    return Err(ModelError::InvalidSleepSettingWrite);
                }
                if matches!(setting, D1301Setting::AutoSwitchOnceAsleep(_))
                    && setting.matches(state)
                {
                    Vec::new()
                } else {
                    request(setting.command(), setting.write_body())
                }
            }
        };
        Ok(resolved)
    }

    /// Whether the confirmed state already carries this write's requested value.
    pub(crate) fn matches(self, state: DeviceState, expected: ExpectedValues) -> bool {
        match self {
            Self::SoundMode(setting) | Self::SoundModeStrength(setting) => {
                state.sound_mode_setting() == Some(setting)
            }
            Self::AmbientMode(mode) => state.sound_mode == Some(mode),
            Self::ManagedSoundMode(_) => expected
                .managed_sound_mode
                .is_some_and(|expected| state.managed_sound_mode_matches(expected)),
            Self::AmbientNoiseCancelingMode(_) => expected
                .ambient_noise_canceling
                .is_some_and(|expected| state.ambient_sound_mode_block() == Some(expected.block)),
            Self::GamingMode(enabled) => state.gaming_mode == Some(enabled),
            Self::AutoPowerOff(_) => expected
                .auto_power_off
                .is_some_and(|expected| state.auto_power_off == Some(expected)),
            Self::CaseFeatures(setting) => state.case_features == Some(setting),
            Self::SpatialAudio(_) | Self::SpatialAudioTracking(_) => expected
                .spatial_audio
                .is_some_and(|expected| state.spatial_audio == Some(expected)),
            Self::SpatialAudioContent(_) => expected
                .spatial_audio
                .is_some_and(|expected| state.spatial_audio == Some(expected)),
            Self::SoundLeakCompensation(enabled) => state.sound_leak_compensation == Some(enabled),
            Self::SurroundSound(enabled) => state.reported_surround_sound() == Some(enabled),
            Self::TouchLock(enabled) => state.touch_lock == Some(enabled),
            Self::CaseLanguage(language) => state.case_language == Some(language),
            Self::EasyChat(_) => expected
                .easy_chat
                .is_some_and(|expected| state.easy_chat == Some(expected)),
            Self::PressSensitivity(value) => state.press_sensitivity == Some(value),
            Self::Volume(volume) => state.volume == Some(volume),
            Self::VoicePrompt(enabled) => state.voice_prompt_enabled() == Some(enabled),
            Self::WearingDetection(enabled) => state.wearing_detection == Some(enabled),
            Self::TouchTone(enabled) => state.touch_tone_enabled() == Some(enabled),
            Self::A3959Submode(_setting) => expected.a3959_submode.is_some_and(|expected| {
                state.a3959_submode_controls_match(expected.setting, expected.controls)
            }),
            Self::FamilyButtonAction { .. } => expected
                .family_button
                .is_some_and(|expected| state.family_button_write_matches(expected)),
            Self::Equalizer(_) => expected
                .equalizer
                .is_some_and(|expected| state.equalizer_matches(expected)),
            Self::ButtonAction { .. } => {
                if let Some(expected) = expected.paired_button {
                    state.paired_button_write_matches(expected)
                } else {
                    expected
                        .button
                        .is_some_and(|expected| state.button_write_matches(expected))
                }
            }
            Self::CallButtonAction { .. } => expected
                .paired_button
                .is_some_and(|expected| state.paired_button_write_matches(expected)),
            Self::DualButtonAction { button, .. } => expected.dual_button.is_some_and(|expected| {
                state.dual_button_write_matches(button, expected) == Some(true)
            }),
            // The power off action has no readable state; its acknowledgement
            // completes the command instead of a read-back.
            Self::PowerOff => false,
            // The reset has no readable setting and is accepted by the device
            // acknowledgement only; a state read never confirms it.
            Self::ResetButtons => false,
            Self::ButtonConfiguration(action) => {
                button_configuration_matches(action, state.settings.button_double_press)
            }
            Self::AmbientSoundModeCycle(cycle) => match expected.cycle {
                Some(expected) => state.ambient_sound_mode_cycle_matches(expected),
                None => state.settings.ambient_sound_mode_cycle == Some(cycle),
            },
            Self::LimitHighVolume { .. } | Self::LimitHighVolumeRefreshRate(_) => expected
                .limit_high_volume
                .is_some_and(|expected| state.settings.limit_high_volume == Some(expected)),
            Self::DualConnections(enabled) => state.dual_connections_enabled() == Some(enabled),
            Self::Ldac(enabled) => state.ldac_enabled() == Some(enabled),
            Self::AutoPlayPause(enabled) => state.settings.auto_play_pause == Some(enabled),
            Self::BatteryAlert(enabled) => state.settings.battery_alert == Some(enabled),
            Self::LowBatteryPrompt(enabled) => state.low_battery_prompt_enabled() == Some(enabled),
            Self::WearingTone(enabled) => state.settings.wearing_tone == Some(enabled),
            Self::AmbientSoundPrompt(enabled) => {
                state.settings.ambient_sound_prompt == Some(enabled)
            }
            Self::DolbyAudio(enabled) => state.settings.dolby_audio == Some(enabled),
            Self::SideTone(enabled) => state.side_tone == Some(enabled),
            Self::ButtonsEnabled(enabled) => state.buttons_enabled() == Some(enabled),
            Self::ColorfulLights(_) => expected
                .colorful_lights
                .is_some_and(|expected| expected.matches(state)),
            Self::VolumeBalance(_) => expected
                .volume_balance
                .is_some_and(|expected| expected.matches(state)),
            // An acknowledgement-only write never reaches read-back confirmation.
            Self::ImmersiveExperience(_) => false,
            Self::ExtendedSoundMode(_) => match expected.ambient_transparency {
                Some(expected) => state.ambient_sound_mode_block() == Some(expected.block),
                None => expected.extended_sound_mode.is_some_and(|expected| {
                    expected
                        .writable_controls
                        .is_none_or(|controls| state.extended_submode_controls_match(controls))
                        && state.extended_submode_matches(expected.setting)
                }),
            },
            Self::AncPersonalized(enabled) => state.anc_personalized_to_ear_canal_matches(enabled),
            Self::D1301(setting) => setting.matches(state),
        }
    }

    /// Whether the fresh state can support this write, before any frame is sent.
    ///
    /// The equalizer is unavailable with one earbud, and a write needs a state
    /// that reports every separately measured channel it confirms. LDAC is
    /// read-only with one earbud.
    pub(crate) fn write_admission(self, state: DeviceState) -> Option<ModelError> {
        match self {
            Self::SoundModeStrength(setting) if state.sound_mode != Some(setting.mode) => {
                Some(ModelError::SoundModeChanged {
                    expected: setting.mode,
                    observed: state.sound_mode,
                })
            }
            Self::Equalizer(setting) => {
                if !state.equalizer_write_available() {
                    return Some(ModelError::EqualizerUnavailable);
                }
                let expected = state.model.equalizer_expected_state(setting);
                if !state.reports_equalizer_channels(expected) {
                    return Some(ModelError::EqualizerUnavailable);
                }
                None
            }
            Self::Ldac(_) if !state.ldac_write_available() => Some(ModelError::LdacUnavailable),
            Self::ButtonAction {
                expected_tws: Some(expected),
                ..
            }
            | Self::FamilyButtonAction {
                expected_tws: Some(expected),
                ..
            } if state.tws_connected != Some(expected) => Some(ModelError::ButtonTwsChanged {
                expected,
                observed: state.tws_connected,
            }),
            _ => None,
        }
    }

    /// Whether only a matching empty acknowledgement accepts this target.
    pub(crate) fn confirms_with_ack(self) -> bool {
        matches!(self, Self::ResetButtons)
    }
}

/// Whether a read-back confirms the requested double-press configuration.
///
/// A disable request is confirmed only by the explicit disabled marker. An
/// unknown byte is reported as `None`, which never confirms a request.
fn button_configuration_matches(
    requested: Option<ButtonAction>,
    observed: Option<DoublePressConfiguration>,
) -> bool {
    match (requested, observed) {
        (None, Some(DoublePressConfiguration::Disabled)) => true,
        (Some(requested), Some(DoublePressConfiguration::Action(observed))) => {
            requested == observed
        }
        _ => false,
    }
}

/// Outcome backed by a device response.
///
/// A state write is confirmed by the confirmed device snapshot. The D1301
/// timer and alarm list are separate targeted reads, so their confirmed values
/// travel with the outcome instead of widening the snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandOutcome {
    /// A read-back confirmed the requested value.
    ///
    /// A [`SessionCommand::ForgetPeer`] reports it once a fresh peer-list read
    /// confirms the removal; the refreshed list is published separately through
    /// [`crate::SessionHandle::dual_connections_peers`].
    Applied(DeviceState),
    /// A fresh pre-read found the requested value already in effect without a write.
    AlreadyInState(DeviceState),
    /// The device acknowledged an action that has no readable confirmation.
    ///
    /// Only a received acknowledgement produces this outcome: a state read
    /// after a missed acknowledgement reports [`CommandError::Unconfirmed`].
    /// The snapshot is the last confirmed state, or the fresh state read after
    /// a button reset acknowledgement.
    Accepted(DeviceState),
    /// The device reported this auto-stop timer state from `15 03`.
    AutoStopTimer(AutoStopTimer),
    /// The device reported this alarm list from `14 01`.
    Alarms(Vec<Alarm>),
    /// A read-only diagnostic probe completed with its typed result.
    Probe(ProbeResult),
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
    /// The device identity or state is not recognized.
    ///
    /// No typed command can be confirmed in this state: writes, typed reads and
    /// read-only diagnostic probes are all refused before any frame, and the
    /// session keeps only the sanitized frame capture. A diagnostic run reports
    /// this cause as [`crate::DiagnosticRunError::Unidentified`].
    #[error(
        "device is unidentified: its identity or state is not recognized, so no typed command can be confirmed"
    )]
    ReadOnly,
    /// The connected model does not support equalizer writes.
    #[error("the connected model does not support equalizer writes")]
    UnsupportedEqualizer,
    /// The confirmed TWS state does not admit an equalizer write.
    #[error("the equalizer is unavailable in the current TWS state")]
    EqualizerUnavailable,
    /// The connected model does not report the double-press configuration byte.
    #[error("the connected model does not support the double-press button configuration")]
    UnsupportedButtonConfiguration,
    /// The confirmed state cannot support a single-frame button action write.
    #[error("the button action cannot be confirmed in the current device state")]
    ButtonsUnavailable,
    /// The confirmed state cannot report an LDAC write because only one earbud is
    /// connected.
    #[error("LDAC cannot be changed while only one earbud is connected")]
    LdacUnavailable,
    /// The confirmed state does not report the colorful-light field.
    #[error("the colorful lights cannot be written in the current device state")]
    ColorfulLightsUnavailable,
    /// The confirmed state does not report a recognized volume balance.
    #[error("the volume balance cannot be written in the current device state")]
    VolumeBalanceUnavailable,
    /// The confirmed state does not report a recognized wearing-detection flag,
    /// so the write cannot be confirmed and is refused before the frame.
    #[error("the wearing-detection flag is not a recognized device value")]
    WearingDetectionUnavailable,
    /// The confirmed state does not report the touch-tone flag, so the write
    /// cannot be confirmed and is refused before the frame.
    #[error("the touch-tone flag is not reported by the current device state")]
    TouchToneUnavailable,
    /// The confirmed state does not report the ambient sound mode cycle, so the
    /// write cannot be confirmed and is refused before the frame.
    #[error("the ambient sound mode cycle is not reported by the current device state")]
    AmbientSoundModeCycleUnavailable,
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
    /// The submitted peer identity is not in the current confirmed list.
    ///
    /// A command is rejected here when its identity is not listed: the peer was
    /// already forgotten, the list was refreshed, or the identity never came
    /// from this session's peer list. The rejection happens before any frame is
    /// sent.
    #[error("the requested peer is not in the confirmed peer list")]
    PeerNotFound,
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
    /// The command expired before it could be sent.
    #[error("session command expired in the queue")]
    QueueTimeout,
    /// An earlier A3909 equalizer write timed out waiting for its acknowledgement.
    ///
    /// An empty acknowledgement carries no request ID, so after one timed out
    /// on this connection a later acknowledgement for the same command cannot
    /// be attributed safely. The write is refused before its frame; reconnect
    /// to get a connection where no earlier acknowledgement can arrive.
    #[error(
        "the previous acknowledgement for command {command:02X?} is ambiguous; reconnect before writing again"
    )]
    AcknowledgementAmbiguous {
        /// The command whose acknowledgement is ambiguous.
        command: [u8; 2],
    },
    /// Admission or pre-read refused the write before transmitting a write frame.
    #[error("rejected before transmission: {0}")]
    RejectedBeforeWrite(ModelError),
    /// The requested device value could not be encoded or confirmed.
    #[error(transparent)]
    Model(#[from] ModelError),
    /// The read-back did not report the requested action in the changed half.
    #[error(
        "button action did not match the device read-back (button {button:?} {gesture:?}, requested {requested:?}, observed {observed:?})"
    )]
    ButtonActionMismatch {
        /// The earbud whose button was written.
        button: Button,
        /// The press gesture that was written.
        gesture: Gesture,
        /// The action id requested by the command, or none for a disable request.
        requested: Option<u8>,
        /// The action id reported for the changed half, if the state reports it.
        observed: Option<u8>,
    },
    /// The read-back did not match the requested dual-battery button action.
    #[error(
        "button action did not match the device read-back (button {button:?}, requested {requested:?}, observed {observed:?})"
    )]
    ButtonMismatch {
        /// The button whose action was requested.
        button: DualButton,
        /// The requested action id, or none for a disable request.
        requested: Option<u8>,
        /// The action reported by the device, if it reported a recognized one.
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
    /// The read-back did not match the requested buttons-enabled flag.
    #[error(
        "buttons enabled did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    ButtonsEnabledMismatch {
        /// The requested flag.
        requested: bool,
        /// The last flag reported by the device.
        observed: Option<bool>,
    },
    /// The read-back did not match the requested colorful-light field.
    #[error(
        "colorful lights did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    ColorfulLightsMismatch {
        /// The requested field value.
        requested: ColorfulLightsSetting,
        /// The field value reported by the device, if it is a recognized one.
        observed: Option<ColorfulLightsSetting>,
    },
    /// The read-back did not match the requested volume balance.
    #[error(
        "volume balance did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    VolumeBalanceMismatch {
        /// The requested balance.
        requested: i8,
        /// The balance reported by the device, if it is a recognized one.
        observed: Option<i8>,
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
    /// The read-back did not match the requested double-press button action.
    #[error(
        "button configuration did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    ButtonConfigurationMismatch {
        /// The action requested by the command, or `None` for a disable.
        requested: Option<ButtonAction>,
        /// The configuration reported by the device, if it reported a known one.
        observed: Option<DoublePressConfiguration>,
    },
    /// The read-back did not match the requested ambient sound mode cycle.
    #[error(
        "ambient sound mode cycle did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    AmbientSoundModeCycleMismatch {
        /// The flags requested by the command.
        requested: AmbientSoundModeCycle,
        /// The cycle reported by the device, if it reported one.
        observed: Option<AmbientSoundModeCycleState>,
    },
    /// The current device state makes the requested setting unavailable.
    #[error("the requested setting is unavailable in the current device state")]
    Unavailable,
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
    /// The read-back did not match the requested managed sound-mode field.
    #[error(
        "managed sound mode sub-field did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    ManagedSoundModeMismatch {
        /// The field and value requested by the command.
        requested: ManagedSoundModeWrite,
        /// The value the device reported for the field, if it reported one.
        observed: Option<u8>,
    },
    /// The read-back did not match the requested family button action.
    #[error(
        "button action did not match the device read-back (button {}, requested {requested:?}, observed {observed:?})",
        button.code()
    )]
    FamilyButtonMismatch {
        /// The button that was written.
        button: FamilyButton,
        /// The action requested for the button, or none for disabled.
        requested: Option<u8>,
        /// The effective action reported by the device, or none for disabled.
        observed: Option<u8>,
    },
    /// The read-back did not match the requested dual-connections flag.
    #[error(
        "dual connections did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    DualConnectionsMismatch {
        /// The flag requested by the command.
        requested: bool,
        /// The flag reported by the device, if it reported one.
        observed: Option<bool>,
    },
    /// The power off action was not acknowledged by the device.
    #[error("power off was not acknowledged by the device")]
    PowerOffUnconfirmed,
    /// No complete peer list is confirmed for the current connection.
    #[error("the confirmed peer list is unavailable")]
    PeerListUnavailable,
    /// The peer list re-read after the forget command did not confirm the
    /// expected removal.
    #[error(
        "the peer list re-read did not confirm forgetting the peer at position {position} (expected {expected} peers, observed {observed})"
    )]
    PeerListMismatch {
        /// Position the submitted peer occupied when the command was
        /// transmitted.
        position: usize,
        /// Number of peers the confirmed removal would leave.
        expected: usize,
        /// Number of peers the device reported in the re-read list.
        observed: usize,
    },
    /// The submitted peer is no longer in the confirmed list when the queued
    /// forget command is transmitted, so the command cannot address it. It is
    /// rejected before any frame is sent.
    #[error("the submitted peer is no longer in the confirmed peer list")]
    PeerListChanged,
    /// A connect request found two already connected devices, the legacy
    /// multipoint maximum, when the queued command is transmitted. It is
    /// rejected before any frame is sent, so the device state is preserved.
    #[error("two devices are already connected; disconnect one before connecting another")]
    TooManyConnectedPeers,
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
        observed: Option<SpatialAudioState>,
    },
    /// The read-back did not match the requested spatial-audio content profile.
    #[error(
        "spatial audio content did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SpatialAudioContentMismatch {
        /// The content profile requested by the command.
        requested: SpatialAudioMode,
        /// The controls reported by the device, if it reported recognized ones.
        observed: Option<SpatialAudioState>,
    },
    /// The read-back did not match the requested spatial-audio stage variant.
    #[error(
        "spatial audio tracking did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SpatialAudioTrackingMismatch {
        /// The stage variant requested by the command.
        requested: SpatialAudioMusicMode,
        /// The stage variant reported by the device, if it reported one.
        observed: Option<SpatialAudioMusicMode>,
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
    /// The read-back did not match the requested Easy Chat value.
    #[error(
        "easy chat did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    EasyChatMismatch {
        /// The requested field and the value the write built from it.
        requested: EasyChatSetting,
        /// Both fields as the device reported them, if it reported recognized
        /// values.
        observed: Option<EasyChat>,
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
    /// The read-back did not match the requested D1301 setting.
    #[error(
        "D1301 setting did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    SleepSettingMismatch {
        /// The setting requested by the command.
        requested: D1301Setting,
        /// The same setting as the device reported it, if it reported one.
        observed: Option<D1301Setting>,
    },
    /// A read needed to decide an operation did not complete before its deadline.
    /// No device write was attempted by that operation.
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
    /// The read-back did not match the requested noise-canceling sub-mode, or
    /// did not restore the ambient mode the legacy workaround left.
    #[error(
        "noise-canceling sub-mode did not match the device read-back (requested {requested:?}, observed {observed:?}; ambient mode expected {ambient:?}, observed {observed_ambient:?})"
    )]
    AmbientNoiseCancelingMismatch {
        /// The sub-mode requested by the command.
        requested: AmbientNoiseCancelingMode,
        /// The sub-mode reported by the device, if it is a selectable value.
        observed: Option<AmbientNoiseCancelingMode>,
        /// The ambient mode the write had to restore.
        ambient: SoundMode,
        /// The ambient mode reported by the device.
        observed_ambient: Option<SoundMode>,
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
    /// The read-back did not match the requested transparency sub-mode of the
    /// shared four-byte ambient block.
    #[error(
        "transparency sub-mode did not match the device read-back (requested {requested:?}, observed {observed:?})"
    )]
    TransparencyModeMismatch {
        /// The sub-mode requested by the command.
        requested: TransparencyMode,
        /// The sub-mode reported by the device, if it reported a recognized one.
        observed: Option<TransparencyMode>,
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

impl CommandError {
    pub(crate) fn without_admission(self) -> Self {
        match self {
            Self::RejectedBeforeWrite(error) => Self::Model(error),
            other => other,
        }
    }
}
