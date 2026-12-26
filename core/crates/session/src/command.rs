use openscl4_diagnostics::ProbeResult;
use openscl4_models::{
    A3959SoundModeSetting, Alarm, AmbientNoiseCancelingMode, AmbientSoundModeCycle,
    AmbientSoundModeCycleState, AutoPowerOff, AutoPowerOffSetting, AutoStopTimer,
    AutoStopTimerSetting, Button, ButtonAction, ButtonExpectation, CaseFeatures, CaseLanguage,
    ColorfulLightsSetting, ColorfulLightsWrite, DoublePressConfiguration, DualButton,
    DualButtonStatus, EasyChat, EasyChatSetting, EqualizerSetting, ExtendedSoundModeSetting,
    ExtendedSoundModes, FamilyButton, FamilyButtonExpectation, Gesture, ImmersiveExperience,
    LimitHighVolume, ManagedSoundModeWrite, ModelError, PairedButtonExpectation, SpatialAudioMode,
    SpatialAudioMusicMode, SpatialAudioState, SpatialAudioWrite, TransparencyMode,
    VolumeBalanceWrite, VolumeLimitRefreshRate, d1301::D1301Setting,
};

pub use crate::command_types::{AlarmChange, CommandId, QuickPresetValues, SessionCommand};
pub use crate::command_writes::{
    A3959SubmodeExpectation, AmbientNoiseCancelingExpectation, AmbientTransparencyExpectation,
    ExtendedSoundModeExpectation, WriteStep,
};
use crate::{DeviceState, SessionError, SoundMode, SoundModeSetting};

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
    /// The A3954 airplane-update mode change.
    AirplaneMode(bool),
    /// A positioned write that may change only the strength of the active mode.
    SoundModeStrength(SoundModeSetting),
    /// An ambient-mode change without a scale.
    AmbientMode(SoundMode),
    /// One managed sound-mode field change.
    ManagedSoundMode(ManagedSoundModeWrite),
    /// A noise-canceling sub-mode change of the shared four-byte ambient block.
    AmbientNoiseCancelingMode(AmbientNoiseCancelingMode),
    /// The A3951 custom noise-canceling level (`0..=10`).
    AmbientCustomNoiseCanceling(u8),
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
    /// The A3909 custom-preset selection restored from `None`; the read-back
    /// confirms the custom preset id, not the user gains.
    A3909CustomPreset(EqualizerSetting),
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
    /// An earlier write timed out waiting for its acknowledgement.
    ///
    /// An empty acknowledgement carries no request ID, so after one timed out
    /// on this connection a later acknowledgement for the same command cannot
    /// be attributed safely. A later acknowledgement-only write sharing that
    /// command is refused before its frame; reconnect to get a connection
    /// where no earlier acknowledgement can arrive.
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
    /// The read-back did not match the requested A3954 airplane-update mode.
    #[error(
        "airplane mode did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    AirplaneModeMismatch {
        /// The requested automatic-update flag (true = AutomaticUpdate).
        requested: bool,
        /// The observed automatic-update flag, if the device reported 0 or 1.
        observed: Option<bool>,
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
    /// The read-back did not match the requested A3951 custom noise-canceling
    /// level. `observed` is `None` for the `0xFF` absence marker.
    #[error(
        "custom noise-canceling level did not match the device read-back (requested {requested}, observed {observed:?})"
    )]
    AmbientCustomNoiseCancelingMismatch {
        /// The custom level requested by the command.
        requested: u8,
        /// The level reported by the device, or none for absence.
        observed: Option<u8>,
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
    /// A standalone equalizer write was read back with a different curve.
    ///
    /// This is not a stopped multi-field quick preset: a single setting write
    /// has no earlier fields to preserve as a partially applied preset.
    #[error(
        "equalizer write did not match the device read-back (requested {requested:?}, observed left {observed_left:?}, observed right {observed_right:?})"
    )]
    EqualizerMismatch {
        /// The curve requested by the setting write.
        requested: EqualizerSetting,
        /// The first channel reported by the device.
        observed_left: Option<EqualizerSetting>,
        /// The second channel reported by the device, when it reported one.
        observed_right: Option<EqualizerSetting>,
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
