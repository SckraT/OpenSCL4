//! The session machine's connection, write and peer-state types.

use std::{sync::Arc, time::Duration};

use openscl4_diagnostics::ProbeId;
use openscl4_models::{
    Alarm, AmbientSoundModeCycleState, AutoPowerOff, AutoStopTimer, AutoStopTimerSetting,
    ButtonExpectation, ColorfulLightsWrite, DeviceState, DualButtonStatus, DualConnectionsPage,
    DualConnectionsPeer, EasyChat, EqualizerSetting, FamilyButtonExpectation, LimitHighVolume,
    ManagedSoundModeWrite, ModelDriver, PairedButtonExpectation, PeerId, SpatialAudioState,
    VolumeBalanceWrite, d1301,
};
use openscl4_protocol::{ChecksumKind, DecodeError, Frame};

use crate::{
    AlarmChange, CommandError, CommandId, CommandResult, QuickPresetValues, SessionCommand,
    SessionError, WriteTarget,
    command::{ExpectedValues, WriteStep},
};

use crate::machine::{QUEUE_TIMEOUT, SEND_TIMEOUT};

/// Chooses which layer manages recovery after losing a confirmed connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReconnectPolicy {
    /// End the session with the transport failure so the caller can reconnect.
    External,
    /// Retry within a bounded window and synchronize state before accepting writes.
    Internal,
}

/// Current stage of the session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    /// The transport provider is opening the link.
    Connecting,
    /// The session is waiting for the identification response.
    ProbingIdentity,
    /// A read-only state probe after the identity query failed.
    ProbingState(SessionError),
    /// The model is known and its separate LDAC read is in progress.
    SyncingLdac(ModelDriver),
    /// The model is known and the initial state read is in progress.
    SyncingState(ModelDriver),
    /// A validated state response has been parsed for the current link.
    Ready(DeviceState),
    /// The identity or state format is not recognized: no typed command is
    /// confirmed, and only the sanitized frame capture is available.
    Unidentified(UnidentifiedState),
    /// Recovery is in progress and the most recent confirmed snapshot is still available.
    Reconnecting {
        /// Snapshot from the last ready connection.
        last_confirmed: DeviceState,
        /// Why recovery started.
        reason: SessionError,
    },
    /// The device confirmed a power-off action; the session waits a bounded
    /// time for the expected end of the link without starting recovery.
    PoweringOff,
    /// The device confirmed the power-off action and the link ended as expected.
    PoweredOff,
    /// The link has been released.
    Closed,
    /// The session ended with a typed failure.
    Failed(SessionError),
}

impl ConnectionState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::PoweredOff | Self::Closed | Self::Failed(_))
    }
}

/// Safe metadata for a device the session can read but not drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnidentifiedState {
    /// The registered model, when identity was recognized but its state was not.
    pub model: Option<ModelDriver>,
    /// Why the session cannot confirm a device state.
    pub reason: UnidentifiedReason,
}

/// The safe cause of a read-only session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnidentifiedReason {
    /// An explicit identity names no registered model, or the probed state
    /// selects none after an unavailable identity response.
    UnknownIdentity,
    /// The state serial names a model family whose public code needs a
    /// discriminating connection feature the connection did not provide.
    AmbiguousModel,
    /// The registered model's state did not match its measured format.
    IncompatibleState,
}

/// An immutable session snapshot.
///
/// One revision is the single source of truth for the session: the connection
/// state and the masked dual-connections peer list of the same confirmed
/// connection are published together. Every entry carries the opaque [`PeerId`]
/// of the same snapshot, so a submitted [`SessionCommand::ForgetPeer`] can
/// address the peer by identity instead of by a position that a refresh can
/// reassign.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionView {
    /// Increases when a new state is published.
    pub revision: u64,
    /// Identifies the current connection attempt, starting with generation one.
    pub generation: u64,
    /// The current connection or confirmed device state.
    pub connection: ConnectionState,
    /// The most recent confirmed device snapshot, retained through link loss.
    pub last_confirmed: Option<DeviceState>,
    /// The remembered multipoint peers read for this connection, when the model
    /// reports them.
    ///
    /// Entries carry their connection state, opaque identity and any sanitized
    /// display label, in device order (ADR-0006). Addresses and raw name bytes
    /// stay internal, and diagnostic peer-list captures keep only metadata.
    /// The list is dropped when a confirmed state cannot have peers, and a
    /// confirmed multipoint toggle drops or re-reads it.
    pub peers: Option<Arc<[DualConnectionsPeer]>>,
    /// An incomplete peer read may still deliver pages on this connection.
    /// The pages carry no request ID, so a new read is safe on a new link.
    pub peer_read_requires_reconnect: bool,
}

pub struct QueuedCommand {
    pub id: CommandId,
    pub command: SessionCommand,
    pub submitted_at: Duration,
}

impl QueuedCommand {
    pub fn expires_at(&self) -> Duration {
        self.submitted_at + QUEUE_TIMEOUT
    }
}

pub enum Input {
    Opened,
    Released,
    RetryElapsed,
    RequestSent {
        receive_cutoff: u64,
    },
    RequestFailed {
        error: SessionError,
        send_started: bool,
    },
    Frame {
        frame: Frame,
        first_read: u64,
    },
    /// The frame decoder rejected an inbound frame.
    FrameRejected(DecodeError),
    TimerElapsed,
    Command(QueuedCommand),
    /// A live value replaced the pending equalizer curve.
    EqLive {
        after_command: CommandId,
        setting: EqualizerSetting,
    },
    Close,
    Failed(SessionError),
    CleanupFailed(SessionError),
}

// The event carries the complete command result, including the confirmed
// snapshot every caller needs; a box would tax every construction site for a
// few hundred bytes on the internal machine effect channel.
#[allow(clippy::large_enum_variant)]
pub enum Effect {
    Open {
        deadline: Duration,
        /// The framing to use for this connection attempt.
        checksum_kind: ChecksumKind,
    },
    Release {
        deadline: Duration,
        /// Typed terminal errors of the in-flight commands that may have
        /// reached the device for the contracts that preserve them across
        /// recovery: a partial preset and the A3955 Immersive Experience
        /// ACK-only write. Other pending replies keep `Disconnected`.
        interrupted_commands: Vec<(CommandId, CommandError)>,
    },
    RetryAt(Duration),
    Request {
        command: [u8; 2],
        body: Vec<u8>,
        deadline: Duration,
    },
    Receive(Option<Duration>),
    Complete(CommandId, CommandResult),
    Stop,
}

impl Effect {
    pub fn request(now: Duration, command: [u8; 2], body: Vec<u8>) -> Self {
        Self::Request {
            command,
            body,
            deadline: now + SEND_TIMEOUT,
        }
    }

    pub fn read(now: Duration, command: [u8; 2]) -> Self {
        Self::request(now, command, Vec::new())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WriteStage {
    ReadCurrent,
    Ack,
    /// The dedicated flag request has been sent and its reply is awaited.
    TargetedRead {
        deadline: Option<Duration>,
    },
    /// The flag is confirmed; a fresh state response supplies the snapshot. A
    /// snapshot opposite to the confirmed flag keeps the previous confirmed
    /// state and is retried until the confirmation deadline.
    TargetedSnapshot {
        deadline: Duration,
    },
    /// A composite step awaits the state response that confirms the previous
    /// frame and supplies the values for the next one.
    ConfirmStep,
    ReadBack {
        deadline: Option<Duration>,
        observed: Option<DeviceState>,
    },
    WaitForReadBack {
        deadline: Duration,
        observed: DeviceState,
    },
}

/// A deferred live-equalizer curve waiting for its write interval.
#[derive(Clone, Copy)]
pub struct PendingEq {
    pub after_command: CommandId,
    pub setting: EqualizerSetting,
    pub ready_at: Duration,
}

/// A read of a model's dual-connections peer list.
///
/// The legacy driver reads the list when the confirmed state enables
/// multipoint and collects the fixed pages until every advertised page has
/// arrived. Pages may arrive in any order: each one is stored at its reported
/// position and the shared deadline of the read is never extended. Only a
/// complete set becomes the published list; an interrupted or malformed
/// sequence leaves the list unavailable.
pub struct PeerSync {
    pub model: ModelDriver,
    /// The confirmed state published when the list is finished or the read is
    /// abandoned.
    pub state: DeviceState,
    /// The overall deadline of the read, from its request. Each accepted page
    /// extends the shared reply deadline by one packet window, but the
    /// extension never passes this deadline.
    pub deadline: Duration,
    /// Page count reported by the first accepted page.
    pub total: Option<u8>,
    /// One slot per advertised page, in device order.
    pub pages: Vec<Option<DualConnectionsPage>>,
    /// The command waiting for the read's outcome, if any.
    pub completion: PeerSyncCompletion,
}

/// Who waits for the outcome of a peer-list read.
#[derive(Clone)]
pub enum PeerSyncCompletion {
    /// The read follows a confirmed state that enabled multipoint.
    Startup,
    /// An explicit refresh re-reads the list and reports the confirmed state.
    Refresh(CommandId),
    /// A confirmed dual-connections write refreshes the list before reporting.
    Toggle(CommandId),
    /// A forget action verifies its removal by re-reading the list.
    Forget {
        /// The accepted forget command.
        id: CommandId,
        /// The identity the forget command addressed.
        peer: PeerId,
        /// Position the submitted peer occupied when the frame was sent.
        position: usize,
        /// The identities the removal would leave, in device order.
        expected: Vec<PeerId>,
    },
    /// A connect or disconnect action verifies the addressed peer's
    /// connection flag by re-reading the list, polling until the action's
    /// confirmation deadline.
    PeerAction {
        /// The accepted peer command.
        id: CommandId,
        /// The identity the action addresses.
        peer: PeerId,
        /// The connection flag the fresh list must report for the peer.
        expected_connected: bool,
    },
    /// A connect or disconnect action first refreshes the peer list: the
    /// no-op decision and the two-connected limit must rest on a fresh list,
    /// not on the snapshot that may predate a connection change. The whole
    /// action, this read included, shares one confirmation deadline.
    PeerActionPrep {
        /// The accepted peer command.
        id: CommandId,
        /// The action the fresh list will decide.
        action: PeerActionStart,
        /// The identity the action addresses.
        peer: PeerId,
    },
}

/// The peer command the queue admitted, before the confirmed list resolves it
/// into a device action.
#[derive(Clone, Copy)]
pub enum PeerActionStart {
    /// Removal confirmed by the identities the re-read list keeps.
    Forget,
    /// Connection confirmed by the addressed peer's flag on a fresh list.
    Connect,
    /// Disconnection confirmed by the addressed peer's cleared flag.
    Disconnect,
}

/// The device action one per-peer frame starts.
#[derive(Clone)]
pub enum PeerActionKind {
    /// Removal confirmed by the identities the re-read list keeps.
    Forget {
        /// The identity the forget command addressed.
        peer: PeerId,
        /// Position the submitted peer occupied when the frame was sent.
        position: usize,
        /// The identities the removal would leave, in device order.
        expected: Vec<PeerId>,
    },
    /// Connection confirmed by the addressed peer's flag on a fresh list.
    Connect,
    /// Disconnection confirmed by the addressed peer's cleared flag.
    Disconnect,
}

/// A peer command waiting for the device's response.
pub struct PeerAction {
    /// The accepted peer command.
    pub id: CommandId,
    /// The action the frame starts.
    pub kind: PeerActionKind,
    /// The opaque identity the frame addresses.
    pub peer: PeerId,
    /// Whether the action frame was handed to the transport.
    pub sent: bool,
    /// The end of the action's confirmation budget, set when the fresh
    /// pre-read starts. The frame send, the confirmation reads and every
    /// poll pause between them share this one deadline.
    pub deadline: Duration,
}

/// One in-flight device write: a discrete command, one field of a quick preset,
/// or a coalesced live-equalizer value.
#[derive(Clone)]
pub struct ActiveWrite {
    /// The submitter's command id, or none for a coalesced live-equalizer write.
    pub id: Option<CommandId>,
    /// The setting this write changes.
    pub target: WriteTarget,
    /// The preset fields still to apply after this one, or none outside a
    /// preset. The preset's last field carries the marker with every field
    /// consumed.
    pub preset: Option<QuickPresetValues>,
    pub confirmed_preset: Option<DeviceState>,
    pub model: ModelDriver,
    pub stage: WriteStage,
    pub may_have_written: bool,
    /// Whether the device acknowledged the write command.
    pub ack_received: bool,
    /// The value a read-back must report, resolved from the fresh state.
    pub expected_auto_power_off: Option<AutoPowerOff>,
    /// The complete Easy Chat value a read-back must report.
    pub expected_easy_chat: Option<EasyChat>,
    /// The ambient mode and sub-mode a read-back must report.
    pub expected_ambient_noise_canceling: Option<crate::command::AmbientNoiseCancelingExpectation>,
    /// The managed sound-mode field a read-back must report.
    pub expected_managed_sound_mode: Option<ManagedSoundModeWrite>,
    /// The ambient block a transparency sub-mode read-back must report.
    pub expected_ambient_transparency: Option<crate::command::AmbientTransparencyExpectation>,
    /// The spatial-audio controls a read-back must report.
    pub expected_spatial_audio: Option<SpatialAudioState>,
    /// The wire steps of this write, in order.
    pub requests: Vec<WriteStep>,
    /// Index of the request awaiting its acknowledgement.
    pub next_request: usize,
    /// The curve a read-back must report on each equalizer channel.
    pub expected_equalizer: Option<[Option<EqualizerSetting>; 2]>,
    /// The action half a read-back must report after a button write.
    pub expected_button: Option<ButtonExpectation>,
    /// The action half a read-back must report after a paired-layout button write.
    pub expected_paired_button: Option<PairedButtonExpectation>,
    /// The colorful-light field a read-back must report.
    pub expected_colorful_lights: Option<ColorfulLightsWrite>,
    /// The volume balance a read-back must report.
    pub expected_volume_balance: Option<VolumeBalanceWrite>,
    /// The action half a read-back must report after a family button write.
    pub expected_family_button: Option<FamilyButtonExpectation>,
    /// The complete button status a read-back must report after a dual-battery
    /// button write.
    pub expected_dual_button: Option<DualButtonStatus>,
    /// How a read-back must report the ambient sound mode cycle of a dual-battery
    /// model.
    pub expected_cycle: Option<AmbientSoundModeCycleState>,
    /// The high-volume limiter value a read-back must report.
    pub expected_limit_high_volume: Option<LimitHighVolume>,
    /// The extended sub-mode and final controls a read-back must report.
    pub expected_extended_sound_mode: Option<crate::command::ExtendedSoundModeExpectation>,
    /// The A3959 sub-field and final block a read-back must report.
    pub expected_a3959_submode: Option<crate::command::A3959SubmodeExpectation>,
    /// The ear-canal ANC flag a read-back must report.
    pub expected_anc_personalized: Option<bool>,
    /// The last flag value a targeted request reported.
    pub targeted_observed: Option<bool>,
}

impl ActiveWrite {
    /// Whether a link ending after a possible transmission keeps the typed
    /// `Unconfirmed` result instead of the established `Disconnected` result.
    ///
    /// Only the A3955 Immersive Experience ACK-only action has this contract.
    /// Other writes, including other acknowledgement-only and read-back
    /// operations, retain their existing EOF contract until a separate
    /// decision changes it.
    pub(crate) fn link_loss_keeps_unconfirmed(&self) -> bool {
        self.may_have_written && matches!(self.target, WriteTarget::ImmersiveExperience(_))
    }

    /// Whether a timed-out acknowledgement for this write cannot be attributed
    /// to a later write sharing its command on the same connection.
    ///
    /// Every A3909 equalizer write shares `02 81`, whose custom curves are
    /// accepted only by an empty acknowledgement; factory presets and the
    /// restored custom-preset selection use the same command and leave that
    /// acknowledgement outstanding when they time out. The P40i immersive
    /// experience (`12 81`) has the same acknowledgement-only contract.
    pub fn leaves_ambiguous_ack(&self) -> bool {
        self.target.is_ack_only(self.model)
            || (self.model == ModelDriver::A3909
                && matches!(
                    self.target,
                    WriteTarget::Equalizer(_) | WriteTarget::A3909CustomPreset(_)
                ))
    }

    /// The values the write's read-back must report.
    pub fn expectations(&self) -> ExpectedValues {
        ExpectedValues {
            auto_power_off: self.expected_auto_power_off,
            easy_chat: self.expected_easy_chat,
            ambient_noise_canceling: self.expected_ambient_noise_canceling,
            managed_sound_mode: self.expected_managed_sound_mode,
            ambient_transparency: self.expected_ambient_transparency,
            spatial_audio: self.expected_spatial_audio,
            equalizer: self.expected_equalizer,
            button: self.expected_button,
            paired_button: self.expected_paired_button,
            colorful_lights: self.expected_colorful_lights,
            volume_balance: self.expected_volume_balance,
            family_button: self.expected_family_button,
            dual_button: self.expected_dual_button,
            cycle: self.expected_cycle,
            limit_high_volume: self.expected_limit_high_volume,
            extended_sound_mode: self.expected_extended_sound_mode,
            a3959_submode: self.expected_a3959_submode,
            anc_personalized: self.expected_anc_personalized,
        }
    }

    pub fn interrupted_preset(self, error: SessionError) -> Option<CommandError> {
        Some(CommandError::PresetInterrupted {
            error,
            may_have_written: self.may_have_written,
            confirmed: Box::new(self.confirmed_preset?),
        })
    }
}

/// A D1301 operation on a value outside the confirmed device snapshot.
///
/// The timer and the alarm list are separate targeted reads: `15 03` and
/// `14 01` do not carry the state frame, and the timer write needs the
/// unidentified byte from a fresh report. These operations therefore run
/// through their own read/write/read-back sequence and return a typed value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuxRequest {
    /// Read the `15 03` timer report.
    ReadTimer,
    /// Read the `14 01` alarm list.
    ReadAlarms,
    /// Write the auto-stop timer.
    SetTimer(AutoStopTimerSetting),
    /// Create or replace one alarm.
    SetAlarm(Alarm),
    /// Delete one alarm.
    DeleteAlarm(u8),
}

impl AuxRequest {
    pub fn from_command(command: SessionCommand) -> Option<Self> {
        match command {
            SessionCommand::ReadAutoStopTimer => Some(Self::ReadTimer),
            SessionCommand::ReadAlarms => Some(Self::ReadAlarms),
            SessionCommand::SetAutoStopTimer(setting) => Some(Self::SetTimer(setting)),
            SessionCommand::SetAlarm(alarm) => Some(Self::SetAlarm(alarm)),
            SessionCommand::DeleteAlarm(id) => Some(Self::DeleteAlarm(id)),
            _ => None,
        }
    }

    /// The targeted read that starts every operation and confirms writes.
    pub fn read_command(self) -> [u8; 2] {
        match self {
            Self::ReadTimer | Self::SetTimer(_) => d1301::AUTO_STOP_TIMER_COMMAND,
            Self::ReadAlarms | Self::SetAlarm(_) | Self::DeleteAlarm(_) => d1301::ALARMS_COMMAND,
        }
    }

    /// The write command of a mutating operation.
    pub fn write_command(self) -> Option<[u8; 2]> {
        match self {
            Self::ReadTimer | Self::ReadAlarms => None,
            Self::SetTimer(_) => Some(d1301::SLEEP_CONTROL_COMMAND),
            Self::SetAlarm(_) => Some(d1301::SET_ALARM_COMMAND),
            Self::DeleteAlarm(_) => Some(d1301::DELETE_ALARM_COMMAND),
        }
    }

    /// The requested alarm change, for typed failures.
    pub fn change(self) -> Option<AlarmChange> {
        match self {
            Self::SetAlarm(alarm) => Some(AlarmChange::Set(alarm)),
            Self::DeleteAlarm(id) => Some(AlarmChange::Delete(id)),
            _ => None,
        }
    }
}

/// A value read from one targeted D1301 reply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuxRead {
    /// The `15 03` timer report.
    Timer(AutoStopTimer),
    /// The `14 01` alarm list.
    Alarms(Vec<Alarm>),
}

/// The value a mutating operation must be confirmed by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuxExpected {
    /// The requested timer value.
    Timer(AutoStopTimerSetting),
    /// The alarm list the device must report after the change.
    Alarms(Vec<Alarm>),
}

#[derive(Clone, Debug)]
pub enum AuxStage {
    /// The first targeted read of the operation is in flight.
    ReadCurrent,
    /// The write is in flight and waits for its acknowledgement.
    Ack,
    /// A confirming read is in flight; the overall deadline is captured on the
    /// first confirming read.
    ReadBack {
        deadline: Option<Duration>,
        observed: Option<AuxRead>,
    },
    /// The read-back did not confirm yet; wait for the retry interval.
    WaitForReadBack {
        deadline: Duration,
        observed: AuxRead,
    },
}

/// One in-flight targeted D1301 operation.
#[derive(Clone, Debug)]
pub struct ActiveAux {
    pub id: CommandId,
    pub request: AuxRequest,
    pub stage: AuxStage,
    pub expected: Option<AuxExpected>,
}

/// One in-flight read-only diagnostic probe.
///
/// The probe command carries no request id, so the session holds one probe at
/// a time and only the reply inside its own window moves it. The probe is
/// admitted on the current confirmed connection generation; a replaced
/// generation completes through the ordinary disconnection path instead.
#[derive(Clone, Copy, Debug)]
pub struct ActiveProbe {
    /// The accepted command.
    pub id: CommandId,
    /// The probe catalog entry this command runs.
    pub probe: ProbeId,
    /// When the command was accepted, used for its elapsed time.
    pub started: Duration,
    /// The end of the probe's reply window.
    pub deadline: Duration,
    /// Whether the request already reached the transport.
    pub sent: bool,
}

#[derive(Clone, Copy)]
pub struct Recovery {
    pub deadline: Duration,
    pub last_confirmed: DeviceState,
    pub reason: SessionError,
}

/// A model's extra state read in progress before the initial state is confirmed.
pub struct SyncExtras {
    pub model: ModelDriver,
    pub state: DeviceState,
    pub command: [u8; 2],
    pub pending: Vec<[u8; 2]>,
}
