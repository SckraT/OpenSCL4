//! The session's command identifiers, quick-preset fields and discrete operations.

use openscl4_diagnostics::ProbeId;
use openscl4_models::{
    A3959MultiScene, A3959NoiseCancelingMode, AmbientNoiseCancelingMode, AmbientSoundModeCycle,
    AutoPowerOffSetting, AutoStopTimerSetting, Button, ButtonAction, Capabilities, CaseFeatures,
    CaseLanguage, ColorfulLightsSetting, DualButton, EasyChatSetting, EqualizerSetting,
    FamilyButton, Gesture, ImmersiveExperience, ListeningMode, ManagedSoundModeWrite,
    MultiSceneNoiseCanceling, NoiseCancelingMode, PeerId, PostSleepAudio, SpatialAudioMode,
    SpatialAudioMusicMode, SpatialAudioWrite, TransparencyMode, TransportationMode,
    VolumeLimitRefreshRate,
    d1301::{self, Alarm},
};

#[cfg(doc)]
use crate::{CommandError, CommandOutcome, DispatchError};
use crate::{SoundMode, SoundModeSetting, WriteTarget};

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
    pub(crate) fn mode_unsupported(self, capabilities: Capabilities) -> bool {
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
    /// Set the A3954 airplane-update mode without changing its other sound controls.
    SetAirplaneMode(bool),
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
    /// Set the A3951 custom noise-canceling level (`0..=10`) of the
    /// separate-identity four-byte ambient block.
    ///
    /// The fresh state is echoed with only the custom byte changed. The wire
    /// absence marker `0xFF` is preserved by unrelated writes and is distinct
    /// from the real zero level.
    SetAmbientCustomNoiseCanceling(u8),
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
    /// Re-read the remembered multipoint source list without changing the
    /// device.
    ///
    /// The previous confirmed list stays published while the read is in
    /// flight; a complete fresh page set replaces it and advances the view
    /// revision. A model without the peer-list contract is rejected before any
    /// frame, and a ready device whose multipoint is disabled reports the list
    /// unavailable without sending `0B 01`.
    RefreshPeers,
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
    /// Restore the A3909 custom preset marker (`presetEqualizerProfile = None`)
    /// while keeping the current curve; a fresh state confirms only the preset id.
    SetA3909CustomPreset(EqualizerSetting),
}
