use std::{collections::VecDeque, sync::Arc, time::Duration};

use openscl4_diagnostics::{ProbeId, ProbeResult, probe};
use openscl4_models::{
    Alarm, AmbientSoundModeCycleState, AutoPowerOff, AutoStopTimer, AutoStopTimerSetting,
    ButtonExpectation, ColorfulLightsWrite, DUAL_CONNECTIONS_CONNECT_COMMAND,
    DUAL_CONNECTIONS_DISCONNECT_COMMAND, DUAL_CONNECTIONS_FORGET_COMMAND,
    DUAL_CONNECTIONS_PEERS_COMMAND, DeviceState, DualButtonStatus, DualConnectionsPage,
    DualConnectionsPeer, DualConnectionsPeers, EasyChat, EqualizerSetting,
    ExtendedSoundModeSetting, FamilyButtonExpectation, IDENTITY_COMMAND, IdentityFirmware,
    LDAC_STATE_COMMAND, LimitHighVolume, ManagedSoundModeWrite, ModelDriver, ModelError,
    PairedButtonExpectation, PeerId, STATE_COMMAND, SpatialAudioState, VolumeBalanceWrite,
    d1301::{self, D1301Setting},
    decode_identity_firmware, decode_ldac_state, registry,
};
use openscl4_protocol::{ChecksumKind, DecodeError, Direction, Frame};
use openscl4_transport::TransportError;

use crate::{
    AlarmChange, CommandError, CommandId, CommandOutcome, CommandResult, IoStage,
    PresetFieldMismatch, QuickPresetValues, SessionCommand, SessionError, WriteTarget,
    command::Confirmation, command::ExpectedValues, command::WriteStep,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const SEND_TIMEOUT: Duration = Duration::from_secs(2);
const REPLY_TIMEOUT: Duration = Duration::from_millis(1500);
/// How long the legacy packet controller waits for a complete multi-page
/// response (`MULTI_RESPONSE_TIMEOUT`).
const MULTI_RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
/// The wait one packet of a multi-page response grants, matching the legacy
/// `MULTI_RESPONSE_PACKET_TIMEOUT`.
const MULTI_RESPONSE_PACKET_TIMEOUT: Duration = Duration::from_secs(2);
const READ_BACK_INTERVAL: Duration = Duration::from_millis(100);
const QUEUE_TIMEOUT: Duration = Duration::from_secs(5);
pub const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const RECOVERY_WINDOW: Duration = Duration::from_secs(30);
const RETRY_INTERVAL: Duration = Duration::from_millis(250);
/// How long the session waits for the expected end of the link after the
/// device acknowledged a power-off action.
///
/// The speaker drops its Bluetooth link once it has powered down, so the
/// expected end normally arrives at once. It needs a bound of its own because
/// it is not a reply: a transport that never reports the remote disconnect
/// would otherwise leave [`ConnectionState::PoweringOff`] with no timer at
/// all. Two seconds matches the legacy client's default confirmation window
/// (`DEFAULT_CONFIRMATION_TIMEOUT` in `lib/src/devices/soundcore/common/write.rs`):
/// enough for the teardown to reach the transport, short enough not to stall a
/// caller whose transport lost the device silently.
const POWER_OFF_LINK_END_TIMEOUT: Duration = Duration::from_secs(2);
/// The interval a live-equalizer value waits between writes, inside the
/// 50–80 ms window agreed with the Sans-IO session contract.
const EQ_WRITE_INTERVAL: Duration = Duration::from_millis(80);
/// The window in which the dedicated LDAC request confirms a flag write. The
/// legacy driver waits up to fifteen seconds for the switch to settle.
const TARGETED_CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(15);
/// The window in which a peer connect/disconnect action must show on a fresh
/// peer list. Kept below `QUEUE_TIMEOUT` so commands queued behind the action
/// keep their own deadline while it polls the list.
const PEER_ACTION_CONFIRM_TIMEOUT: Duration = Duration::from_secs(4);
/// The wait between two list reads of a peer action the fresh list has not
/// confirmed yet. The device needs a moment to settle the connection before
/// its next list reports the action.
const PEER_ACTION_POLL_INTERVAL: Duration = Duration::from_millis(500);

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
    /// Entries carry their connection state and opaque identity, in device
    /// order; the addresses and names never leave the parser. The list is
    /// dropped when a confirmed state cannot have peers, and a confirmed
    /// multipoint toggle drops or re-reads it.
    pub peers: Option<Arc<[DualConnectionsPeer]>>,
}

pub struct QueuedCommand {
    pub id: CommandId,
    pub command: SessionCommand,
    pub submitted_at: Duration,
}

impl QueuedCommand {
    fn expires_at(&self) -> Duration {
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
        interrupted_preset: Option<(CommandId, CommandError)>,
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
    fn request(now: Duration, command: [u8; 2], body: Vec<u8>) -> Self {
        Self::Request {
            command,
            body,
            deadline: now + SEND_TIMEOUT,
        }
    }

    fn read(now: Duration, command: [u8; 2]) -> Self {
        Self::request(now, command, Vec::new())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WriteStage {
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
struct PendingEq {
    after_command: CommandId,
    setting: EqualizerSetting,
    ready_at: Duration,
}

/// A read of a model's dual-connections peer list.
///
/// The legacy driver reads the list when the confirmed state enables
/// multipoint and collects the fixed pages until every advertised page has
/// arrived. Pages may arrive in any order: each one is stored at its reported
/// position and the shared deadline of the read is never extended. Only a
/// complete set becomes the published list; an interrupted or malformed
/// sequence leaves the list unavailable.
struct PeerSync {
    model: ModelDriver,
    /// The confirmed state published when the list is finished or the read is
    /// abandoned.
    state: DeviceState,
    /// The overall deadline of the read, from its request. Each accepted page
    /// extends the shared reply deadline by one packet window, but the
    /// extension never passes this deadline.
    deadline: Duration,
    /// Page count reported by the first accepted page.
    total: Option<u8>,
    /// One slot per advertised page, in device order.
    pages: Vec<Option<DualConnectionsPage>>,
    /// The command waiting for the read's outcome, if any.
    completion: PeerSyncCompletion,
}

/// Who waits for the outcome of a peer-list read.
#[derive(Clone)]
enum PeerSyncCompletion {
    /// The read follows a confirmed state that enabled multipoint.
    Startup,
    /// A confirmed dual-connections write refreshes the list before reporting.
    Toggle(CommandId),
    /// A forget action verifies its removal by re-reading the list.
    Forget {
        /// The accepted forget command.
        id: CommandId,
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
enum PeerActionStart {
    /// Removal confirmed by the identities the re-read list keeps.
    Forget,
    /// Connection confirmed by the addressed peer's flag on a fresh list.
    Connect,
    /// Disconnection confirmed by the addressed peer's cleared flag.
    Disconnect,
}

/// The device action one per-peer frame starts.
#[derive(Clone)]
enum PeerActionKind {
    /// Removal confirmed by the identities the re-read list keeps.
    Forget {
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
struct PeerAction {
    /// The accepted peer command.
    id: CommandId,
    /// The action the frame starts.
    kind: PeerActionKind,
    /// The opaque identity the frame addresses.
    peer: PeerId,
    /// Whether the action frame was handed to the transport.
    sent: bool,
    /// The end of the action's confirmation budget, set when the fresh
    /// pre-read starts. The frame send, the confirmation reads and every
    /// poll pause between them share this one deadline.
    deadline: Duration,
}

/// One in-flight device write: a discrete command, one field of a quick preset,
/// or a coalesced live-equalizer value.
#[derive(Clone)]
struct ActiveWrite {
    /// The submitter's command id, or none for a coalesced live-equalizer write.
    id: Option<CommandId>,
    /// The setting this write changes.
    target: WriteTarget,
    /// The preset fields still to apply after this one, or none outside a
    /// preset. The preset's last field carries the marker with every field
    /// consumed.
    preset: Option<QuickPresetValues>,
    confirmed_preset: Option<DeviceState>,
    model: ModelDriver,
    stage: WriteStage,
    may_have_written: bool,
    /// Whether the device acknowledged the write command.
    ack_received: bool,
    /// The value a read-back must report, resolved from the fresh state.
    expected_auto_power_off: Option<AutoPowerOff>,
    /// The complete Easy Chat value a read-back must report.
    expected_easy_chat: Option<EasyChat>,
    /// The ambient mode and sub-mode a read-back must report.
    expected_ambient_noise_canceling: Option<crate::command::AmbientNoiseCancelingExpectation>,
    /// The managed sound-mode field a read-back must report.
    expected_managed_sound_mode: Option<ManagedSoundModeWrite>,
    /// The ambient block a transparency sub-mode read-back must report.
    expected_ambient_transparency: Option<crate::command::AmbientTransparencyExpectation>,
    /// The spatial-audio controls a read-back must report.
    expected_spatial_audio: Option<SpatialAudioState>,
    /// The wire steps of this write, in order.
    requests: Vec<WriteStep>,
    /// Index of the request awaiting its acknowledgement.
    next_request: usize,
    /// The curve a read-back must report on each equalizer channel.
    expected_equalizer: Option<[Option<EqualizerSetting>; 2]>,
    /// The action half a read-back must report after a button write.
    expected_button: Option<ButtonExpectation>,
    /// The action half a read-back must report after a paired-layout button write.
    expected_paired_button: Option<PairedButtonExpectation>,
    /// The colorful-light field a read-back must report.
    expected_colorful_lights: Option<ColorfulLightsWrite>,
    /// The volume balance a read-back must report.
    expected_volume_balance: Option<VolumeBalanceWrite>,
    /// The action half a read-back must report after a family button write.
    expected_family_button: Option<FamilyButtonExpectation>,
    /// The complete button status a read-back must report after a dual-battery
    /// button write.
    expected_dual_button: Option<DualButtonStatus>,
    /// How a read-back must report the ambient sound mode cycle of a dual-battery
    /// model.
    expected_cycle: Option<AmbientSoundModeCycleState>,
    /// The high-volume limiter value a read-back must report.
    expected_limit_high_volume: Option<LimitHighVolume>,
    /// The extended sub-mode and final controls a read-back must report.
    expected_extended_sound_mode: Option<crate::command::ExtendedSoundModeExpectation>,
    /// The A3959 sub-field and final block a read-back must report.
    expected_a3959_submode: Option<crate::command::A3959SubmodeExpectation>,
    /// The ear-canal ANC flag a read-back must report.
    expected_anc_personalized: Option<bool>,
    /// The last flag value a targeted request reported.
    targeted_observed: Option<bool>,
}

impl ActiveWrite {
    fn is_a3909_equalizer(&self) -> bool {
        self.model == ModelDriver::A3909 && matches!(self.target, WriteTarget::Equalizer(_))
    }

    /// The values the write's read-back must report.
    fn expectations(&self) -> ExpectedValues {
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

    fn interrupted_preset(self, error: SessionError) -> Option<CommandError> {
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
enum AuxRequest {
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
    fn from_command(command: SessionCommand) -> Option<Self> {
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
    fn read_command(self) -> [u8; 2] {
        match self {
            Self::ReadTimer | Self::SetTimer(_) => d1301::AUTO_STOP_TIMER_COMMAND,
            Self::ReadAlarms | Self::SetAlarm(_) | Self::DeleteAlarm(_) => d1301::ALARMS_COMMAND,
        }
    }

    /// The write command of a mutating operation.
    fn write_command(self) -> Option<[u8; 2]> {
        match self {
            Self::ReadTimer | Self::ReadAlarms => None,
            Self::SetTimer(_) => Some(d1301::SLEEP_CONTROL_COMMAND),
            Self::SetAlarm(_) => Some(d1301::SET_ALARM_COMMAND),
            Self::DeleteAlarm(_) => Some(d1301::DELETE_ALARM_COMMAND),
        }
    }

    /// The requested alarm change, for typed failures.
    fn change(self) -> Option<AlarmChange> {
        match self {
            Self::SetAlarm(alarm) => Some(AlarmChange::Set(alarm)),
            Self::DeleteAlarm(id) => Some(AlarmChange::Delete(id)),
            _ => None,
        }
    }
}

/// A value read from one targeted D1301 reply.
#[derive(Clone, Debug, PartialEq, Eq)]
enum AuxRead {
    /// The `15 03` timer report.
    Timer(AutoStopTimer),
    /// The `14 01` alarm list.
    Alarms(Vec<Alarm>),
}

/// The value a mutating operation must be confirmed by.
#[derive(Clone, Debug, PartialEq, Eq)]
enum AuxExpected {
    /// The requested timer value.
    Timer(AutoStopTimerSetting),
    /// The alarm list the device must report after the change.
    Alarms(Vec<Alarm>),
}

#[derive(Clone, Debug)]
enum AuxStage {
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
struct ActiveAux {
    id: CommandId,
    request: AuxRequest,
    stage: AuxStage,
    expected: Option<AuxExpected>,
}

/// One in-flight read-only diagnostic probe.
///
/// The probe command carries no request id, so the session holds one probe at
/// a time and only the reply inside its own window moves it. The probe is
/// admitted on the current confirmed connection generation; a replaced
/// generation completes through the ordinary disconnection path instead.
#[derive(Clone, Copy, Debug)]
struct ActiveProbe {
    /// The accepted command.
    id: CommandId,
    /// The probe catalog entry this command runs.
    probe: ProbeId,
    /// When the command was accepted, used for its elapsed time.
    started: Duration,
    /// The end of the probe's reply window.
    deadline: Duration,
    /// Whether the request already reached the transport.
    sent: bool,
}

#[derive(Clone, Copy)]
struct Recovery {
    deadline: Duration,
    last_confirmed: DeviceState,
    reason: SessionError,
}

/// A model's extra state read in progress before the initial state is confirmed.
struct SyncExtras {
    model: ModelDriver,
    state: DeviceState,
    command: [u8; 2],
    pending: Vec<[u8; 2]>,
}

/// Publishes the confirmed peer list with its connection flags and identities.
/// The state transition logic has no runtime or transport access.
pub struct SessionMachine {
    view: SessionView,
    reconnect_policy: ReconnectPolicy,
    /// Connection metadata that selects a public code with shared wire formats.
    model_hint: Option<ModelDriver>,
    recovery: Option<Recovery>,
    reply_deadline: Option<Duration>,
    receive_cutoff: u64,
    active: Option<ActiveWrite>,
    active_aux: Option<ActiveAux>,
    active_probe: Option<ActiveProbe>,
    pending_eq: Option<PendingEq>,
    last_eq_preset: CommandId,
    queue: VecDeque<QueuedCommand>,
    /// The framing of the current connection attempt.
    checksum_kind: ChecksumKind,
    /// Whether the alternate framing was already probed for this session.
    alternate_probe: bool,
    /// The identity failure that made the session retry with the alternate framing.
    fallback_reason: Option<SessionError>,
    /// Extra model-specific reads that run before the state is confirmed.
    syncing_extras: Option<SyncExtras>,
    /// Firmware read from the current connection's separate identity response.
    identity_firmware: Option<IdentityFirmware>,
    /// LDAC flag read from the current connection's separate LDAC response.
    ldac: Option<bool>,
    /// Masked peer list of the current confirmed connection, once read.
    ///
    /// The list describes the multipoint session of the confirmed state: it is
    /// dropped when a confirmed state cannot have peers and re-read when a
    /// confirmed toggle starts a new multipoint session.
    peer_list: Option<DualConnectionsPeers>,
    /// Peer-list synchronization in progress after a confirmed state.
    peer_sync: Option<PeerSync>,
    /// An incomplete list can still arrive on this link. Its pages carry no
    /// request ID, so a new read is safe only on a new link.
    peer_read_abandoned: bool,
    /// A forget command whose device response is still awaited.
    peer_action: Option<PeerAction>,
    /// An A3909 equalizer write timed out waiting for an acknowledgement.
    ///
    /// The acknowledgement carries no request ID, so a matching frame that
    /// arrives after the timeout could belong to an earlier `02 81` write.
    /// Factory presets share the command with custom curves.
    a3909_eq_ack_ambiguous: bool,
}

impl SessionMachine {
    pub fn new(reconnect_policy: ReconnectPolicy) -> Self {
        Self {
            view: SessionView {
                revision: 0,
                generation: 0,
                connection: ConnectionState::Connecting,
                last_confirmed: None,
                peers: None,
            },
            reconnect_policy,
            model_hint: None,
            recovery: None,
            reply_deadline: None,
            receive_cutoff: 0,
            active: None,
            active_aux: None,
            active_probe: None,
            pending_eq: None,
            last_eq_preset: CommandId(0),
            queue: VecDeque::new(),
            checksum_kind: ChecksumKind::Suffix,
            alternate_probe: false,
            fallback_reason: None,
            syncing_extras: None,
            identity_firmware: None,
            ldac: None,
            peer_list: None,
            peer_sync: None,
            peer_read_abandoned: false,
            peer_action: None,
            a3909_eq_ack_ambiguous: false,
        }
    }

    /// Records the connection metadata that selects an overlapping public code.
    ///
    /// The D1202 family reports one state serial for both public codes, so the
    /// Soundcore RFCOMM service seen during discovery selects the code. A
    /// missing or unrelated value leaves the family on its ambiguous result and
    /// the session read-only instead of defaulting to the canonical code.
    pub fn set_model_hint(&mut self, hint: Option<ModelDriver>) {
        self.model_hint = hint;
    }

    pub fn view(&self) -> SessionView {
        match self.recovery {
            Some(recovery) => SessionView {
                connection: ConnectionState::Reconnecting {
                    last_confirmed: recovery.last_confirmed,
                    reason: recovery.reason,
                },
                ..self.view.clone()
            },
            None => self.view.clone(),
        }
    }

    /// Publishes the confirmed peer list with the identity of every entry.
    ///
    /// The masked entries and their opaque identities are one snapshot, so the
    /// revision moves with them and a caller that took an identity from this
    /// view addresses exactly the peer of this list.
    fn publish_peer_list(&mut self, list: DualConnectionsPeers) {
        let peers: Arc<[DualConnectionsPeer]> = list.peers().into();
        let changed = self.view.peers.as_deref() != Some(peers.as_ref());
        self.peer_list = Some(list);
        self.view.peers = Some(peers);
        if changed {
            self.view.revision += 1;
        }
    }

    /// Drops the peer list of the ended multipoint session.
    fn drop_peer_list(&mut self) {
        self.peer_list = None;
        if self.view.peers.is_some() {
            self.view.peers = None;
            self.view.revision += 1;
        }
    }

    pub fn open(&mut self, now: Duration) -> Effect {
        self.view.generation += 1;
        // Firmware and LDAC evidence belong to one connection.
        self.identity_firmware = None;
        self.ldac = None;
        self.transition(ConnectionState::Connecting);
        self.limit_to_recovery(Effect::Open {
            deadline: now + CONNECT_TIMEOUT,
            checksum_kind: self.checksum_kind,
        })
    }

    pub fn input_from(&mut self, generation: u64, now: Duration, input: Input) -> Option<Effect> {
        if generation != self.view.generation {
            return None;
        }
        Some(self.input(now, input))
    }

    pub fn input(&mut self, now: Duration, input: Input) -> Effect {
        if let Some(recovery) = self.recovery
            && now >= recovery.deadline
            && !matches!(input, Input::Close | Input::CleanupFailed(_))
        {
            return self.stop_with(recovery.reason);
        }

        let effect = match input {
            Input::Opened => {
                self.peer_read_abandoned = false;
                // A new connection cannot receive the acknowledgement of a
                // request sent on the previous one.
                self.a3909_eq_ack_ambiguous = false;
                // After an identity probe failed in the first framing, the
                // retried connection starts from the measured state read in the
                // alternate framing: the identity is already known unavailable.
                if let Some(reason) = self.fallback_reason {
                    self.transition(ConnectionState::ProbingState(reason));
                    Effect::read(now, STATE_COMMAND)
                } else {
                    self.transition(ConnectionState::ProbingIdentity);
                    Effect::read(now, IDENTITY_COMMAND)
                }
            }
            Input::Released => Effect::RetryAt(now + RETRY_INTERVAL),
            Input::RetryElapsed => self.open(now),
            Input::RequestSent { receive_cutoff } => {
                self.mark_write_attempt();
                self.receive_cutoff = receive_cutoff;
                // A diagnostic probe owns its own reply window: the catalog
                // timeout is longer than the ordinary write deadline and a
                // missing reply is a typed result instead of a session failure.
                if let Some(probe) = &mut self.active_probe {
                    probe.sent = true;
                    let deadline = probe.deadline;
                    self.reply_deadline = Some(deadline);
                    let effect = self.next_effect(now);
                    return self.limit_to_recovery(effect);
                }
                // A connect or disconnect frame has no measured response of
                // its own: the action is confirmed from a fresh peer list, so
                // the confirmation read starts as soon as the frame reaches
                // the transport. A response the device still sends is a
                // foreign frame to that read and never moves its deadline.
                let action_confirmation = self.peer_action.as_ref().and_then(|action| match action
                    .kind
                {
                    PeerActionKind::Connect => Some(true),
                    PeerActionKind::Disconnect => Some(false),
                    // The forget frame waits for its own acknowledgement,
                    // handled by the common receive deadline below.
                    PeerActionKind::Forget { .. } => None,
                });
                if let Some(expected_connected) = action_confirmation {
                    let action = self
                        .peer_action
                        .take()
                        .expect("the action was inspected above");
                    let (peer, deadline) = (action.peer, action.deadline);
                    let ConnectionState::Ready(state) = self.view.connection else {
                        return self.limit_to_recovery(Effect::Complete(
                            action.id,
                            Err(CommandError::Unconfirmed(SessionError::Timeout(
                                IoStage::Receive,
                            ))),
                        ));
                    };
                    let effect = self.begin_peer_sync(
                        now,
                        state.model,
                        state,
                        PeerSyncCompletion::PeerAction {
                            id: action.id,
                            peer,
                            expected_connected,
                        },
                        deadline,
                    );
                    return self.limit_to_recovery(effect);
                }
                if let Some(write) = self.active.clone()
                    && write.stage == WriteStage::Ack
                {
                    match write.target.confirmation(write.model) {
                        Confirmation::Acknowledged => {}
                        Confirmation::StateRead => {
                            let effect = self.read_back(now, write, None, None);
                            return self.limit_to_recovery(effect);
                        }
                        Confirmation::Targeted(command) => {
                            self.active = Some(ActiveWrite {
                                stage: WriteStage::TargetedRead { deadline: None },
                                ..write
                            });
                            let effect = Effect::read(now, command);
                            return self.limit_to_recovery(effect);
                        }
                    }
                }
                if let Some(write) = self.active.clone()
                    && let WriteStage::TargetedRead { deadline } = write.stage
                {
                    let overall = deadline.unwrap_or(now + TARGETED_CONFIRMATION_TIMEOUT);
                    self.active = Some(ActiveWrite {
                        stage: WriteStage::TargetedRead {
                            deadline: Some(overall),
                        },
                        ..write
                    });
                    self.reply_deadline = Some((now + REPLY_TIMEOUT).min(overall));
                    let effect = self.next_effect(now);
                    return self.limit_to_recovery(effect);
                }
                // Peer actions give the outstanding read their full remaining
                // budget. The protocol does not identify a response to a retry.
                let timeout = match self.peer_sync.as_ref() {
                    Some(sync)
                        if matches!(
                            sync.completion,
                            PeerSyncCompletion::PeerAction { .. }
                                | PeerSyncCompletion::PeerActionPrep { .. }
                        ) =>
                    {
                        sync.deadline
                    }
                    Some(sync) => (now + MULTI_RESPONSE_PACKET_TIMEOUT).min(sync.deadline),
                    None => now + REPLY_TIMEOUT,
                };
                let deadline = self.reply_deadline_for(timeout);
                self.reply_deadline = Some(deadline);
                self.next_effect(now)
            }
            Input::RequestFailed {
                error,
                send_started,
            } => {
                if send_started {
                    self.mark_write_attempt();
                }
                if error == SessionError::Closed {
                    self.input(now, Input::Close)
                } else {
                    self.fail(now, error)
                }
            }
            Input::TimerElapsed => self.on_timer(now),
            Input::Command(command) => {
                if command.command.replaces_pending_equalizer()
                    && let ConnectionState::Ready(device) = self.view.connection
                    && command.command.validate(device).is_ok()
                    && device.equalizer_write_available()
                    && now < command.expires_at()
                {
                    self.last_eq_preset = command.id;
                    if self
                        .pending_eq
                        .is_some_and(|pending| pending.after_command < command.id)
                    {
                        self.pending_eq = None;
                    }
                }
                self.queue.push_back(command);
                self.next_effect(now)
            }
            Input::EqLive {
                after_command,
                setting,
            } => {
                if after_command >= self.last_eq_preset
                    && let ConnectionState::Ready(device) = self.view.connection
                    && device.equalizer_write_available()
                    && device.model.equalizer_is_writable(setting)
                {
                    // Rapid values coalesce: the latest curve keeps the interval
                    // anchored at the first value.
                    let ready_at = self
                        .pending_eq
                        .map_or(now + EQ_WRITE_INTERVAL, |pending| pending.ready_at);
                    self.pending_eq = Some(PendingEq {
                        after_command,
                        setting,
                        ready_at,
                    });
                }
                if self.active.is_none()
                    && matches!(self.view.connection, ConnectionState::Ready(_))
                {
                    self.on_timer(now)
                } else {
                    self.next_effect(now)
                }
            }
            Input::Frame { frame, first_read } => self.on_frame(now, frame, first_read),
            Input::FrameRejected(error) => self.on_frame_rejected(now, error),
            Input::Close => {
                self.recovery = None;
                self.transition(ConnectionState::Closed);
                Effect::Stop
            }
            Input::CleanupFailed(_)
                if matches!(self.view.connection, ConnectionState::Failed(_)) =>
            {
                Effect::Stop
            }
            Input::CleanupFailed(error) => {
                self.stop_with(self.recovery.map_or(error, |recovery| recovery.reason))
            }
            Input::Failed(error) => self.fail(now, error),
        };
        self.limit_to_peer_deadline(self.limit_to_recovery(effect))
    }

    pub fn next_effect(&mut self, now: Duration) -> Effect {
        if let Some(command) = self.queue.front()
            && now >= command.expires_at()
        {
            let id = command.id;
            self.queue.pop_front();
            return Effect::Complete(id, Err(CommandError::QueueTimeout));
        }

        if self.active.is_none()
            && self.peer_sync.is_none()
            && self.peer_action.is_none()
            && self.active_aux.is_none()
            && self.active_probe.is_none()
            && let ConnectionState::Ready(device) = self.view.connection
            && let Some(command) = self.queue.pop_front()
        {
            if let Err(error) = command.command.validate(device) {
                return Effect::Complete(command.id, Err(CommandError::RejectedBeforeWrite(error)));
            }
            // The TWS state can change between acceptance and transmission, so the
            // admitted write is checked again against the current confirmed state.
            if command.command.requested_equalizer().is_some()
                && !device.equalizer_write_available()
            {
                return Effect::Complete(
                    command.id,
                    Err(CommandError::RejectedBeforeWrite(
                        ModelError::EqualizerUnavailable,
                    )),
                );
            }
            if command.command.unavailable(device) {
                return Effect::Complete(command.id, Err(CommandError::Unavailable));
            }
            if let SessionCommand::ForgetPeer { id } = command.command {
                return self.begin_peer_action(
                    now,
                    command.id,
                    PeerActionStart::Forget,
                    id,
                    device,
                );
            }
            if let SessionCommand::ConnectPeer { id } = command.command {
                return self.begin_peer_action(
                    now,
                    command.id,
                    PeerActionStart::Connect,
                    id,
                    device,
                );
            }
            if let SessionCommand::DisconnectPeer { id } = command.command {
                return self.begin_peer_action(
                    now,
                    command.id,
                    PeerActionStart::Disconnect,
                    id,
                    device,
                );
            }
            if let Some(request) = AuxRequest::from_command(command.command) {
                self.active_aux = Some(ActiveAux {
                    id: command.id,
                    request,
                    stage: AuxStage::ReadCurrent,
                    expected: None,
                });
                return Effect::read(now, request.read_command());
            }
            if let SessionCommand::DiagnosticProbe(id) = command.command {
                let catalog = probe(id);
                self.active_probe = Some(ActiveProbe {
                    id: command.id,
                    probe: id,
                    started: now,
                    deadline: now + catalog.timeout,
                    sent: false,
                });
                return Effect::read(now, catalog.command);
            }
            let (target, preset) = match command.command {
                SessionCommand::SetSoundMode(setting) => (WriteTarget::SoundMode(setting), None),
                SessionCommand::SetSoundModeStrength(setting) => {
                    (WriteTarget::SoundModeStrength(setting), None)
                }
                SessionCommand::SetManagedSoundMode(write) => {
                    (WriteTarget::ManagedSoundMode(write), None)
                }
                SessionCommand::SetAmbientSoundMode(mode) => (WriteTarget::AmbientMode(mode), None),
                SessionCommand::SetAmbientNoiseCancelingMode(mode) => {
                    (WriteTarget::AmbientNoiseCancelingMode(mode), None)
                }
                SessionCommand::SetGamingMode(enabled) => (WriteTarget::GamingMode(enabled), None),
                SessionCommand::SetButtonAction {
                    button,
                    gesture,
                    action,
                } => (
                    WriteTarget::ButtonAction {
                        button,
                        gesture,
                        action,
                        expected_tws: None,
                    },
                    None,
                ),
                SessionCommand::SetButtonActionForTws {
                    button,
                    gesture,
                    action,
                    tws_connected,
                } => (
                    WriteTarget::ButtonAction {
                        button,
                        gesture,
                        action,
                        expected_tws: Some(tws_connected),
                    },
                    None,
                ),
                SessionCommand::SetCallButtonAction {
                    button,
                    gesture,
                    action,
                } => (
                    WriteTarget::CallButtonAction {
                        button,
                        gesture,
                        action,
                    },
                    None,
                ),
                SessionCommand::ResetButtons => (WriteTarget::ResetButtons, None),
                SessionCommand::SetButtonsEnabled(enabled) => {
                    (WriteTarget::ButtonsEnabled(enabled), None)
                }
                SessionCommand::SetColorfulLights(setting) => {
                    (WriteTarget::ColorfulLights(setting), None)
                }
                SessionCommand::SetVolumeBalance(balance) => {
                    (WriteTarget::VolumeBalance(balance), None)
                }
                SessionCommand::SetDualButtonAction { button, action } => {
                    (WriteTarget::DualButtonAction { button, action }, None)
                }
                SessionCommand::SetFamilyButtonAction { button, action } => (
                    WriteTarget::FamilyButtonAction {
                        button,
                        action,
                        expected_tws: None,
                    },
                    None,
                ),
                SessionCommand::SetFamilyButtonActionForTws {
                    button,
                    action,
                    tws_connected,
                } => (
                    WriteTarget::FamilyButtonAction {
                        button,
                        action,
                        expected_tws: Some(tws_connected),
                    },
                    None,
                ),
                SessionCommand::SetTouchTone(enabled) => (WriteTarget::TouchTone(enabled), None),
                SessionCommand::SetNoiseCancelingMode(_)
                | SessionCommand::SetManualNoiseCanceling(_)
                | SessionCommand::SetAdaptiveNoiseCancelingSensitivity(_)
                | SessionCommand::SetWindNoiseSuppression(_)
                | SessionCommand::SetMultiSceneNoiseCanceling(_) => (
                    WriteTarget::A3959Submode(
                        command
                            .command
                            .a3959_submode()
                            .expect("the arm lists every sub-mode command"),
                    ),
                    None,
                ),
                SessionCommand::SetAutoPowerOff(setting) => {
                    (WriteTarget::AutoPowerOff(setting), None)
                }
                SessionCommand::SetImmersiveExperience(experience) => {
                    (WriteTarget::ImmersiveExperience(experience), None)
                }
                SessionCommand::SetTransparencyMode(value) => (
                    WriteTarget::ExtendedSoundMode(ExtendedSoundModeSetting::Transparency(value)),
                    None,
                ),
                SessionCommand::SetExtendedNoiseCancelingMode(value) => (
                    WriteTarget::ExtendedSoundMode(ExtendedSoundModeSetting::NoiseCanceling(value)),
                    None,
                ),
                SessionCommand::SetExtendedManualNoiseCanceling(level) => (
                    WriteTarget::ExtendedSoundMode(ExtendedSoundModeSetting::ManualNoiseCanceling(
                        level,
                    )),
                    None,
                ),
                SessionCommand::SetTransportationMode(value) => (
                    WriteTarget::ExtendedSoundMode(ExtendedSoundModeSetting::Transportation(value)),
                    None,
                ),
                SessionCommand::SetExtendedMultiSceneNoiseCanceling(value) => (
                    WriteTarget::ExtendedSoundMode(ExtendedSoundModeSetting::MultiScene(value)),
                    None,
                ),
                SessionCommand::SetExtendedWindNoiseSuppression(enabled) => (
                    WriteTarget::ExtendedSoundMode(ExtendedSoundModeSetting::WindNoiseSuppression(
                        enabled,
                    )),
                    None,
                ),
                SessionCommand::SetEnvironmentDetection(enabled) => (
                    WriteTarget::ExtendedSoundMode(ExtendedSoundModeSetting::EnvironmentDetection(
                        enabled,
                    )),
                    None,
                ),
                SessionCommand::SetAncPersonalizedToEarCanal(enabled) => {
                    (WriteTarget::AncPersonalized(enabled), None)
                }
                SessionCommand::SetCaseFeatures(setting) => {
                    (WriteTarget::CaseFeatures(setting), None)
                }
                SessionCommand::SetSpatialAudio(write) => (WriteTarget::SpatialAudio(write), None),
                SessionCommand::SetSpatialAudioContent(content) => {
                    (WriteTarget::SpatialAudioContent(content), None)
                }
                SessionCommand::SetSpatialAudioTracking(tracking) => {
                    (WriteTarget::SpatialAudioTracking(tracking), None)
                }
                SessionCommand::SetSoundLeakCompensation(enabled) => {
                    (WriteTarget::SoundLeakCompensation(enabled), None)
                }
                SessionCommand::SetCaseLanguage(language) => {
                    (WriteTarget::CaseLanguage(language), None)
                }
                SessionCommand::SetEasyChat(setting) => (WriteTarget::EasyChat(setting), None),
                SessionCommand::SetSurroundSound(enabled) => {
                    (WriteTarget::SurroundSound(enabled), None)
                }
                SessionCommand::SetPressSensitivity(value) => {
                    (WriteTarget::PressSensitivity(value), None)
                }
                SessionCommand::SetVolume(volume) => (WriteTarget::Volume(volume), None),
                SessionCommand::SetButtonDoublePress(action) => {
                    (WriteTarget::ButtonConfiguration(action), None)
                }
                SessionCommand::SetAmbientSoundModeCycle(cycle) => {
                    (WriteTarget::AmbientSoundModeCycle(cycle), None)
                }
                SessionCommand::SetLimitHighVolume { enabled, db_limit } => {
                    (WriteTarget::LimitHighVolume { enabled, db_limit }, None)
                }
                SessionCommand::SetLimitHighVolumeRefreshRate(refresh_rate) => {
                    (WriteTarget::LimitHighVolumeRefreshRate(refresh_rate), None)
                }
                SessionCommand::SetWearingDetection(enabled) => {
                    (WriteTarget::WearingDetection(enabled), None)
                }
                SessionCommand::SetDualConnections(enabled) => {
                    (WriteTarget::DualConnections(enabled), None)
                }
                SessionCommand::SetLdac(enabled) => (WriteTarget::Ldac(enabled), None),
                SessionCommand::SetAutoPlayPause(enabled) => {
                    (WriteTarget::AutoPlayPause(enabled), None)
                }
                SessionCommand::SetBatteryAlert(enabled) => {
                    (WriteTarget::BatteryAlert(enabled), None)
                }
                SessionCommand::SetVoicePrompt(enabled) => {
                    (WriteTarget::VoicePrompt(enabled), None)
                }
                SessionCommand::SetLowBatteryPrompt(enabled) => {
                    (WriteTarget::LowBatteryPrompt(enabled), None)
                }
                SessionCommand::SetWearingTone(enabled) => {
                    (WriteTarget::WearingTone(enabled), None)
                }
                SessionCommand::SetAmbientSoundPrompt(enabled) => {
                    (WriteTarget::AmbientSoundPrompt(enabled), None)
                }
                SessionCommand::SetDolbyAudio(enabled) => (WriteTarget::DolbyAudio(enabled), None),
                SessionCommand::SetTouchLock(enabled) => (WriteTarget::TouchLock(enabled), None),
                SessionCommand::SetSideTone(enabled) => (WriteTarget::SideTone(enabled), None),
                SessionCommand::PowerOff => (WriteTarget::PowerOff, None),
                // Peer actions are handled before the write pipeline and never
                // reach a state read-back.
                SessionCommand::ForgetPeer { .. }
                | SessionCommand::ConnectPeer { .. }
                | SessionCommand::DisconnectPeer { .. } => {
                    unreachable!("peer actions are handled before the write pipeline")
                }
                SessionCommand::SetListeningMode(mode) => {
                    (WriteTarget::D1301(D1301Setting::ListeningMode(mode)), None)
                }
                SessionCommand::SetDefaultListeningMode(mode) => (
                    WriteTarget::D1301(D1301Setting::DefaultListeningMode(mode)),
                    None,
                ),
                SessionCommand::SetNoiseCanceling(enabled) => (
                    WriteTarget::D1301(D1301Setting::NoiseCanceling(enabled)),
                    None,
                ),
                SessionCommand::SetPostSleepAudio(action) => (
                    WriteTarget::D1301(D1301Setting::PostSleepAudio(action)),
                    None,
                ),
                SessionCommand::SetAutoSwitchOnceAsleep(enabled) => (
                    WriteTarget::D1301(D1301Setting::AutoSwitchOnceAsleep(enabled)),
                    None,
                ),
                SessionCommand::SetListeningModePrompt(enabled) => (
                    WriteTarget::D1301(D1301Setting::ListeningModePrompt(enabled)),
                    None,
                ),
                SessionCommand::SetNoiseCancelingPrompt(enabled) => (
                    WriteTarget::D1301(D1301Setting::NoiseCancelingPrompt(enabled)),
                    None,
                ),
                SessionCommand::SetIncomingCallsDuringBluetoothMode(enabled) => (
                    WriteTarget::D1301(D1301Setting::IncomingCallsDuringBluetoothMode(enabled)),
                    None,
                ),
                SessionCommand::SetAutoPowerOffPrompt(enabled) => (
                    WriteTarget::D1301(D1301Setting::AutoPowerOffPrompt(enabled)),
                    None,
                ),
                SessionCommand::ReadAutoStopTimer
                | SessionCommand::ReadAlarms
                | SessionCommand::SetAutoStopTimer(_)
                | SessionCommand::SetAlarm(_)
                | SessionCommand::DeleteAlarm(_) => {
                    unreachable!("targeted D1301 operations start their own sequence")
                }
                SessionCommand::DiagnosticProbe(_) => {
                    unreachable!("diagnostic probes start their own sequence")
                }
                SessionCommand::ApplyQuickPreset(preset) => match preset.first_field() {
                    Some((target, rest)) => (target, Some(rest)),
                    None => {
                        // A preset with no enabled fields confirms the current state.
                        return Effect::Complete(command.id, Ok(CommandOutcome::Applied(device)));
                    }
                },
            };
            self.active = Some(ActiveWrite {
                id: Some(command.id),
                target,
                preset,
                confirmed_preset: None,
                model: device.model,
                stage: WriteStage::ReadCurrent,
                may_have_written: false,
                ack_received: false,
                expected_auto_power_off: None,
                expected_easy_chat: None,
                expected_ambient_noise_canceling: None,
                expected_managed_sound_mode: None,
                expected_ambient_transparency: None,
                expected_spatial_audio: None,
                requests: Vec::new(),
                next_request: 0,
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
                targeted_observed: None,
            });
            return Effect::read(now, device.model.state_command());
        }

        let next_deadline = self
            .reply_deadline
            .into_iter()
            .chain(self.queue.front().map(QueuedCommand::expires_at))
            .chain(
                (self.active.is_none()
                    && self.peer_sync.is_none()
                    && self.peer_action.is_none()
                    && self.active_aux.is_none()
                    && self.active_probe.is_none())
                .then(|| self.pending_eq.as_ref().map(|pending| pending.ready_at))
                .flatten(),
            )
            .min();
        Effect::Receive(next_deadline)
    }

    fn on_timer(&mut self, now: Duration) -> Effect {
        if self.reply_deadline.is_none_or(|deadline| now < deadline) {
            if self.active.is_none()
                && self.peer_sync.is_none()
                && self.peer_action.is_none()
                && self.active_aux.is_none()
                && self.active_probe.is_none()
                && self.queue.is_empty()
                && let ConnectionState::Ready(device) = self.view.connection
                && let Some(pending) = self.pending_eq.take_if(|pending| now >= pending.ready_at)
            {
                self.active = Some(ActiveWrite {
                    id: None,
                    target: WriteTarget::Equalizer(pending.setting),
                    preset: None,
                    confirmed_preset: None,
                    model: device.model,
                    stage: WriteStage::ReadCurrent,
                    may_have_written: false,
                    ack_received: false,
                    expected_auto_power_off: None,
                    expected_easy_chat: None,
                    expected_ambient_noise_canceling: None,
                    expected_managed_sound_mode: None,
                    expected_ambient_transparency: None,
                    expected_spatial_audio: None,
                    requests: Vec::new(),
                    next_request: 0,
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
                    targeted_observed: None,
                });
                return Effect::read(now, device.model.state_command());
            }
            return self.next_effect(now);
        }

        if let Some(write) = self.active.clone() {
            if write.stage == WriteStage::Ack && write.is_a3909_equalizer() {
                self.a3909_eq_ack_ambiguous = true;
            }
            match write.stage {
                // An action has no readable state to reconcile a missing
                // acknowledgement with; the state read still proves the
                // connection, so a lost acknowledgement surfaces as an
                // unconfirmed action instead of a silent success.
                WriteStage::Ack
                    if write.target.is_ack_only(write.model)
                        || write.target.confirms_with_ack() =>
                {
                    self.active = None;
                    self.reply_deadline = None;
                    // The runner publishes a completed command before it asks
                    // for the next effect. Starting the next queued command
                    // here would build its request only to have this completion
                    // replace it, leaving that command off the queue with no
                    // frame and no deadline to wake it.
                    return match write.id {
                        Some(id) => Effect::Complete(
                            id,
                            Err(CommandError::Unconfirmed(SessionError::Timeout(
                                IoStage::Receive,
                            ))),
                        ),
                        // A coalesced live-equalizer write has no submitter to
                        // publish. The next value still keeps the write interval.
                        None => self.continue_live_eq(now),
                    };
                }
                WriteStage::Ack => return self.read_back(now, write, None, None),
                WriteStage::TargetedRead {
                    deadline: Some(deadline),
                } => {
                    if now >= deadline {
                        return self.reject_targeted(write);
                    }
                    let Confirmation::Targeted(command) = write.target.confirmation(write.model)
                    else {
                        return self.next_effect(now);
                    };
                    self.reply_deadline = None;
                    return self.limit_to_recovery(Effect::read(now, command));
                }
                WriteStage::TargetedSnapshot { deadline } => {
                    if now >= deadline {
                        return self.reject_targeted_snapshot(write);
                    }
                    // The snapshot contradicted the confirmed flag; keep reading
                    // until the confirmation deadline.
                    self.reply_deadline = Some((now + REPLY_TIMEOUT).min(deadline));
                    return self.limit_to_recovery(Effect::read(now, write.model.state_command()));
                }
                WriteStage::WaitForReadBack { deadline, observed } if now < deadline => {
                    return self.read_back(now, write, Some(deadline), Some(observed));
                }
                WriteStage::ReadBack {
                    observed: Some(observed),
                    ..
                }
                | WriteStage::WaitForReadBack { observed, .. } => {
                    return self.finish_write(now, write, observed);
                }
                _ => {}
            }
        }
        if let Some(action) = self.peer_action.take() {
            // The device did not answer the forget command. The session checks
            // the device state before concluding anything, so the list is
            // re-read and the removal is confirmed from it instead.
            self.reply_deadline = None;
            return match action.kind {
                PeerActionKind::Forget { position, expected } => {
                    if let ConnectionState::Ready(state) = self.view.connection {
                        return self.begin_peer_sync(
                            now,
                            state.model,
                            state,
                            PeerSyncCompletion::Forget {
                                id: action.id,
                                position,
                                expected,
                            },
                            now + MULTI_RESPONSE_TIMEOUT,
                        );
                    }
                    Effect::Complete(
                        action.id,
                        Err(CommandError::Unconfirmed(SessionError::Timeout(
                            IoStage::Receive,
                        ))),
                    )
                }
                // Connect and disconnect never wait for a response of their
                // own: the list read of their confirmation starts as soon as
                // the frame reaches the transport, so reaching this deadline
                // with one of them pending means the action cannot be
                // confirmed at all.
                PeerActionKind::Connect | PeerActionKind::Disconnect => Effect::Complete(
                    action.id,
                    Err(CommandError::Unconfirmed(SessionError::Timeout(
                        IoStage::Receive,
                    ))),
                ),
            };
        } else if let Some(sync) = self.peer_sync.take() {
            // A complete action read whose flag has not settled waits through a
            // poll interval. Its timer starts a clean poll, not a timeout
            // restart: there are no outstanding pages of that old response.
            let complete = !sync.pages.is_empty() && sync.pages.iter().all(Option::is_some);
            if complete
                && matches!(sync.completion, PeerSyncCompletion::PeerAction { .. })
                && now < sync.deadline
            {
                let PeerSync {
                    model,
                    state,
                    deadline,
                    completion,
                    ..
                } = sync;
                return self.begin_peer_sync(now, model, state, completion, deadline);
            }
            self.peer_read_abandoned |= !complete;
            return self.finish_peer_sync_timeout(now, sync.state, sync.completion);
        }
        if let Some(probe) = self.active_probe.take() {
            self.reply_deadline = None;
            let elapsed = now.saturating_sub(probe.started);
            return Effect::Complete(
                probe.id,
                Ok(CommandOutcome::Probe(ProbeResult::timeout(
                    probe.probe,
                    elapsed,
                ))),
            );
        }
        if let Some(aux) = self.active_aux.take() {
            return self.handle_aux_timeout(now, aux);
        }
        match self.view.connection {
            ConnectionState::ProbingIdentity => {
                self.probe_state(now, SessionError::Timeout(IoStage::Receive))
            }
            // A model without an identity response is probed by its state. If
            // that fails in the first framing, the session retries the same
            // connection with the other framing before giving up: the A3116
            // frames carry no checksum and the other measured models do.
            ConnectionState::ProbingState(reason) if !self.alternate_probe => {
                self.start_alternate_probe(now, reason)
            }
            ConnectionState::ProbingState(identity_error) => self.fail(now, identity_error),
            _ => self.fail(now, SessionError::Timeout(IoStage::Receive)),
        }
    }

    /// Retries the probe in the other framing after the first one timed out.
    fn start_alternate_probe(&mut self, now: Duration, reason: SessionError) -> Effect {
        self.alternate_probe = true;
        self.checksum_kind = match self.checksum_kind {
            ChecksumKind::Suffix => ChecksumKind::None,
            ChecksumKind::None => ChecksumKind::Suffix,
        };
        self.fallback_reason = Some(reason);
        self.transition(ConnectionState::Connecting);
        Effect::Release {
            deadline: now + CLOSE_TIMEOUT,
            interrupted_preset: None,
        }
    }

    fn on_frame(&mut self, now: Duration, frame: Frame, first_read: u64) -> Effect {
        // A frame and its receive timer can become ready in the same runtime poll.
        if self.reply_deadline.is_some_and(|deadline| now >= deadline) {
            return self.on_timer(now);
        }
        if self.reply_deadline.is_none() || frame.direction != Direction::Inbound {
            return self.next_effect(now);
        }

        if let Some(write) = self.active.clone() {
            if first_read <= self.receive_cutoff {
                return self.next_effect(now);
            }
            return match write.stage {
                WriteStage::ReadCurrent if frame.command == write.model.state_command() => {
                    self.send_write(now, write, &frame.body)
                }
                WriteStage::Ack
                    if write
                        .requests
                        .get(write.next_request)
                        .and_then(WriteStep::command)
                        == Some(frame.command)
                        && frame.body.is_empty()
                        && !self.equalizer_ack_is_ambiguous(&write) =>
                {
                    self.ack_write(now, write)
                }
                WriteStage::TargetedRead { .. }
                    if matches!(
                        write.target.confirmation(write.model),
                        Confirmation::Targeted(command) if command == frame.command
                    ) =>
                {
                    self.observe_targeted(now, write, &frame.body)
                }
                WriteStage::TargetedSnapshot { deadline }
                    if frame.command == write.model.state_command() =>
                {
                    self.finish_targeted(now, deadline, write, &frame.body)
                }
                WriteStage::ConfirmStep if frame.command == write.model.state_command() => {
                    self.confirm_step(now, write, &frame.body)
                }
                WriteStage::ReadBack {
                    deadline: Some(deadline),
                    ..
                } if frame.command == write.target.read_back_command(write.model) => {
                    self.observe_write(now, deadline, write, &frame.body)
                }
                _ => self.next_effect(now),
            };
        }

        if self.peer_action.is_some() {
            return self.on_peer_action_frame(now, frame, first_read);
        }
        if self.peer_sync.is_some() {
            return self.on_peer_list_frame(now, frame, first_read);
        }
        if let Some(aux) = self.active_aux.take() {
            if first_read <= self.receive_cutoff {
                self.active_aux = Some(aux);
                return self.next_effect(now);
            }
            // Only the reply to the outstanding request ends its receive
            // window. An unrelated frame leaves the deadline in place so the
            // expected reply is still matched and a missing one still times out.
            return match aux.stage {
                AuxStage::ReadCurrent if frame.command == aux.request.read_command() => {
                    self.reply_deadline = None;
                    self.aux_read_current(now, aux, &frame.body)
                }
                AuxStage::Ack
                    if aux.request.write_command() == Some(frame.command)
                        && frame.body.is_empty() =>
                {
                    self.reply_deadline = None;
                    self.aux_read_back(now, aux, None, None)
                }
                AuxStage::ReadBack {
                    deadline: Some(deadline),
                    ..
                } if frame.command == aux.request.read_command() => {
                    self.reply_deadline = None;
                    self.aux_observe(now, deadline, aux, &frame.body)
                }
                _ => {
                    // Keep waiting for the expected reply under the same deadline.
                    self.active_aux = Some(aux);
                    self.next_effect(now)
                }
            };
        }

        if let Some(probe) = self.active_probe.take() {
            if first_read <= self.receive_cutoff {
                self.active_probe = Some(probe);
                return self.next_effect(now);
            }
            // The reply to the outstanding probe ends its window. An unrelated
            // frame leaves the deadline in place so the expected reply is still
            // matched and a missing one still times out.
            if frame.command == probe.probe.command() {
                self.reply_deadline = None;
                return self.finish_probe(now, probe, &frame.body);
            }
            self.active_probe = Some(probe);
            return self.next_effect(now);
        }

        match self.view.connection {
            ConnectionState::ProbingIdentity
                if frame.command == IDENTITY_COMMAND && first_read > self.receive_cutoff =>
            {
                match registry::identify_identity_hinted(&frame.body, self.model_hint) {
                    Ok(model) => self.begin_sync(now, model, &frame.body),
                    // The family reports one state serial for both public codes:
                    // without recorded connection metadata the session stays
                    // read-only instead of guessing the code.
                    Err(ModelError::AmbiguousModel) => self.unidentified(
                        now,
                        UnidentifiedState {
                            model: None,
                            reason: UnidentifiedReason::AmbiguousModel,
                        },
                    ),
                    // A received identity naming no registered model is final:
                    // the state layout must not select a driver for it.
                    Err(ModelError::UnknownModel) => self.unidentified(
                        now,
                        UnidentifiedState {
                            model: None,
                            reason: UnidentifiedReason::UnknownIdentity,
                        },
                    ),
                    Err(error) => self.probe_state(now, error.into()),
                }
            }
            ConnectionState::SyncingLdac(model)
                if frame.command == LDAC_STATE_COMMAND && first_read > self.receive_cutoff =>
            {
                // A malformed LDAC response leaves the flag unconfirmed instead
                // of discarding the model; the state read still follows.
                self.ldac = decode_ldac_state(&frame.body).ok();
                self.transition(ConnectionState::SyncingState(model));
                Effect::read(now, model.state_command())
            }
            ConnectionState::ProbingState(_)
                if frame.command == STATE_COMMAND && first_read > self.receive_cutoff =>
            {
                match registry::identify_state_hinted(&frame.body, self.model_hint) {
                    Ok(model) => self.confirm_state(now, model, &frame.body),
                    // The shared family layout alone is not a public code.
                    Err(ModelError::AmbiguousModel) => self.unidentified(
                        now,
                        UnidentifiedState {
                            model: None,
                            reason: UnidentifiedReason::AmbiguousModel,
                        },
                    ),
                    // The requested safe read was answered but selects no pilot.
                    Err(_) => self.unidentified(
                        now,
                        UnidentifiedState {
                            model: None,
                            reason: UnidentifiedReason::UnknownIdentity,
                        },
                    ),
                }
            }
            ConnectionState::SyncingState(model) if first_read > self.receive_cutoff => {
                if let Some(extras) = &self.syncing_extras {
                    if frame.command == extras.command {
                        return self.apply_extra_state(now, &frame.body);
                    }
                } else if frame.command == model.state_command() {
                    return self.confirm_state(now, model, &frame.body);
                }
                self.next_effect(now)
            }
            _ => self.next_effect(now),
        }
    }

    /// Completes the probe with the reply that arrived inside its window.
    ///
    /// The reply is classified and sanitized by the diagnostics crate before it
    /// can leave the machine, so a state serial never reaches a caller or the
    /// manifest.
    fn finish_probe(&mut self, now: Duration, probe: ActiveProbe, body: &[u8]) -> Effect {
        let ConnectionState::Ready(device) = self.view.connection else {
            return Effect::Complete(probe.id, Err(SessionError::Closed.into()));
        };
        let elapsed = now.saturating_sub(probe.started);
        let result =
            ProbeResult::from_reply(probe.probe, device.model, self.checksum_kind, body, elapsed);
        Effect::Complete(probe.id, Ok(CommandOutcome::Probe(result)))
    }

    /// Classifies a rejected inbound frame while a probe waits for its reply.
    ///
    /// A frame that failed its checksum is the probe's
    /// [`openscl4_diagnostics::ProbeStatus::ChecksumError`] result; another
    /// framing failure is [`openscl4_diagnostics::ProbeStatus::Unexpected`]. A
    /// rejection outside a sent probe's window is not attributable and changes
    /// nothing.
    fn on_frame_rejected(&mut self, now: Duration, error: DecodeError) -> Effect {
        let Some(probe) = self.active_probe.as_ref() else {
            return self.next_effect(now);
        };
        if !probe.sent || self.reply_deadline.is_none() {
            return self.next_effect(now);
        }
        let probe = self
            .active_probe
            .take()
            .expect("the active probe was inspected above");
        self.reply_deadline = None;
        let elapsed = now.saturating_sub(probe.started);
        Effect::Complete(
            probe.id,
            Ok(CommandOutcome::Probe(ProbeResult::rejected(
                probe.probe,
                error,
                elapsed,
            ))),
        )
    }

    /// Starts the model's startup reads after its identity was recognized.
    ///
    /// The separate-identity family reads its firmware from the identity body
    /// and the models that report LDAC read that flag before the state. The
    /// state is the only source of the confirmed snapshot.
    fn begin_sync(&mut self, now: Duration, model: ModelDriver, identity: &[u8]) -> Effect {
        self.identity_firmware = if model.has_separate_identity() {
            decode_identity_firmware(identity).ok()
        } else {
            None
        };
        if model.reads_ldac_state() {
            self.transition(ConnectionState::SyncingLdac(model));
            Effect::read(now, LDAC_STATE_COMMAND)
        } else {
            self.transition(ConnectionState::SyncingState(model));
            Effect::read(now, model.state_command())
        }
    }

    fn probe_state(&mut self, now: Duration, reason: SessionError) -> Effect {
        self.transition(ConnectionState::ProbingState(reason));
        Effect::read(now, STATE_COMMAND)
    }

    fn confirm_state(&mut self, now: Duration, model: ModelDriver, body: &[u8]) -> Effect {
        match model.decode_confirmed_state(body) {
            Some(state) => {
                let state = self.apply_evidence(state);
                self.recovery = None;
                self.checksum_kind = model.framing();
                if model.capabilities().dual_connections_peer_read
                    && state.dual_connections_enabled() == Some(true)
                {
                    // The legacy driver reads the peer list once, right after a
                    // state that enabled multipoint. Publication waits for the
                    // complete page set.
                    return self.begin_peer_sync(
                        now,
                        model,
                        state,
                        PeerSyncCompletion::Startup,
                        now + MULTI_RESPONSE_TIMEOUT,
                    );
                }
                // A state that cannot have multipoint peers never keeps a list.
                self.drop_peer_list();
                self.transition(ConnectionState::SyncingState(model));
                let mut pending = model.post_state_reads(&state);
                if pending.is_empty() {
                    self.transition(ConnectionState::Ready(state));
                    return self.next_effect(now);
                }
                let command = pending.remove(0);
                self.syncing_extras = Some(SyncExtras {
                    model,
                    state,
                    command,
                    pending,
                });
                Effect::read(now, command)
            }
            None => self.unidentified(
                now,
                UnidentifiedState {
                    model: Some(model),
                    reason: UnidentifiedReason::IncompatibleState,
                },
            ),
        }
    }

    /// Merges one extra state read into the state being synchronized.
    fn apply_extra_state(&mut self, now: Duration, body: &[u8]) -> Effect {
        let Some(mut extras) = self.syncing_extras.take() else {
            return self.next_effect(now);
        };
        if extras
            .model
            .apply_state_read(&mut extras.state, extras.command, body)
            .is_err()
        {
            // Keep waiting for a usable reply until the receive deadline.
            self.syncing_extras = Some(extras);
            return self.next_effect(now);
        }
        if extras.pending.is_empty() {
            self.transition(ConnectionState::Ready(extras.state));
            return self.next_effect(now);
        }
        extras.command = extras.pending.remove(0);
        let command = extras.command;
        self.syncing_extras = Some(extras);
        Effect::read(now, command)
    }

    /// Adds the separately read firmware and LDAC flag to a decoded state.
    fn apply_evidence(&self, state: DeviceState) -> DeviceState {
        let state = match self.identity_firmware {
            Some(firmware) => state.with_identity_firmware(firmware),
            None => state,
        };
        match self.ldac {
            Some(ldac) => state.with_ldac(ldac),
            None => state,
        }
    }

    /// Starts a peer-list read for a confirmed state that enables multipoint.
    ///
    /// A startup or toggle read follows a confirmed change of the multipoint
    /// session, so the previous list belongs to the session that just ended or
    /// started and is dropped instead of being published with the new state.
    /// A connect/disconnect pre-read changes nothing on the device yet: the last
    /// confirmed list stays published, so a failed pre-read leaves the peer
    /// identities and flags usable instead of losing them for the rest of the
    /// link. A complete fresh list replaces it as soon as every page arrived.
    /// A write that confirmed the enabling flag is completed by the read's
    /// outcome: the fresh list once every page arrived, or the confirmed state
    /// with no list when the shared deadline expires first. The read of a peer
    /// action is bounded by the action's confirmation deadline instead of the
    /// standalone multi-response window.
    fn begin_peer_sync(
        &mut self,
        now: Duration,
        model: ModelDriver,
        state: DeviceState,
        completion: PeerSyncCompletion,
        deadline: Duration,
    ) -> Effect {
        if !matches!(completion, PeerSyncCompletion::PeerActionPrep { .. }) {
            self.drop_peer_list();
        }
        if self.peer_read_abandoned || now >= deadline {
            return self.finish_peer_sync_timeout(now, state, completion);
        }
        self.peer_sync = Some(PeerSync {
            model,
            state,
            deadline,
            total: None,
            pages: Vec::new(),
            completion,
        });
        self.limit_to_peer_deadline(Effect::read(now, DUAL_CONNECTIONS_PEERS_COMMAND))
    }

    /// Applies one inbound page of a peer-list read.
    ///
    /// Pages are accepted in any order at their reported position. A page whose
    /// count disagrees with the first page, a repeated page and a malformed page
    /// are ignored: they neither complete the list nor extend the single
    /// deadline shared by the whole read.
    fn on_peer_list_frame(&mut self, now: Duration, frame: Frame, first_read: u64) -> Effect {
        if first_read <= self.receive_cutoff || frame.command != DUAL_CONNECTIONS_PEERS_COMMAND {
            return self.next_effect(now);
        }
        let Some(sync) = self.peer_sync.as_mut() else {
            return self.next_effect(now);
        };
        let Ok(page) = sync.model.decode_dual_connections_page(&frame.body) else {
            // A malformed page never confirms a list. Keep the original
            // deadline for the remaining pages of the same read.
            return self.next_effect(now);
        };
        match sync.total {
            Some(total) if total != page.total() => {
                // The page count of a read is fixed by its first accepted page.
                return self.next_effect(now);
            }
            Some(_) => {}
            None => {
                sync.total = Some(page.total());
                sync.pages = vec![None; usize::from(page.total())];
            }
        }
        let index = usize::from(page.index() - 1);
        let Some(slot) = sync.pages.get_mut(index) else {
            return self.next_effect(now);
        };
        if slot.is_some() {
            return self.next_effect(now);
        }
        *slot = Some(page);
        if sync.pages.iter().any(Option::is_none) {
            // Each accepted page grants one more packet window for the next
            // page; the overall deadline keeps the read bounded.
            let extended = self
                .reply_deadline
                .unwrap_or(now)
                .saturating_add(MULTI_RESPONSE_PACKET_TIMEOUT);
            self.reply_deadline = Some(extended.min(sync.deadline));
            return self.next_effect(now);
        }
        self.finish_peer_sync(now)
    }

    /// Applies the device's answer to a pending forget command.
    ///
    /// The legacy wait matches the command, not the body, so the response is
    /// only an acknowledgement. The removal is confirmed by re-reading the
    /// list, so an echoed response never completes the action.
    fn on_peer_action_frame(&mut self, now: Duration, frame: Frame, first_read: u64) -> Effect {
        if first_read <= self.receive_cutoff || frame.command != DUAL_CONNECTIONS_FORGET_COMMAND {
            return self.next_effect(now);
        }
        let Some(action) = self.peer_action.take() else {
            return self.next_effect(now);
        };
        let ConnectionState::Ready(state) = self.view.connection else {
            return Effect::Complete(
                action.id,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                ))),
            );
        };
        // The response is only an acknowledgement. The removal is confirmed by
        // re-reading the list, so an echoed response never completes the
        // action. Connect and disconnect actions never wait here: their
        // confirmation read starts right after the frame reaches the
        // transport, so one of them pending is a foreign frame that leaves
        // the action and its deadline untouched.
        let PeerActionKind::Forget { position, expected } = action.kind else {
            self.peer_action = Some(action);
            return self.next_effect(now);
        };
        self.reply_deadline = None;
        self.begin_peer_sync(
            now,
            state.model,
            state,
            PeerSyncCompletion::Forget {
                id: action.id,
                position,
                expected,
            },
            now + MULTI_RESPONSE_TIMEOUT,
        )
    }

    /// Publishes the confirmed state together with the complete masked list.
    fn finish_peer_sync(&mut self, now: Duration) -> Effect {
        let Some(sync) = self.peer_sync.take() else {
            return self.next_effect(now);
        };
        let pages = sync.pages.iter().flatten().cloned().collect::<Vec<_>>();
        let list = DualConnectionsPeers::from_pages(pages);
        let observed = list.len();
        // A forget is confirmed only by the same remaining peer identities:
        // a neighbour that reconnected (changing its flag) or moved between
        // the command and the control read does not make a correct removal
        // wrong, while a different or still-listed peer never confirms it.
        let verified = match &sync.completion {
            PeerSyncCompletion::Forget { expected, .. } => list.has_same_ids(expected),
            PeerSyncCompletion::Startup | PeerSyncCompletion::Toggle(_) => false,
            PeerSyncCompletion::PeerAction { .. } | PeerSyncCompletion::PeerActionPrep { .. } => {
                false
            }
        };
        self.publish_peer_list(list.clone());
        self.transition(ConnectionState::Ready(sync.state));
        match sync.completion {
            PeerSyncCompletion::Startup => self.next_effect(now),
            PeerSyncCompletion::Toggle(id) => {
                Effect::Complete(id, Ok(CommandOutcome::Applied(sync.state)))
            }
            PeerSyncCompletion::Forget {
                id,
                position,
                expected,
            } => {
                if verified {
                    Effect::Complete(id, Ok(CommandOutcome::Applied(sync.state)))
                } else {
                    Effect::Complete(
                        id,
                        Err(CommandError::PeerListMismatch {
                            position,
                            expected: expected.len(),
                            observed,
                        }),
                    )
                }
            }
            PeerSyncCompletion::PeerAction {
                id,
                peer,
                expected_connected,
            } => match list.peer_connected(peer) {
                Some(flag) if flag == expected_connected => {
                    Effect::Complete(id, Ok(CommandOutcome::Applied(sync.state)))
                }
                None => Effect::Complete(id, Err(CommandError::PeerListChanged)),
                Some(_) if now < sync.deadline => {
                    // The fresh list does not reflect the action yet and the
                    // confirmation deadline has not passed: wait one poll
                    // interval, clamped by the shared deadline, and read the
                    // list again. Every complete list stays published, so the
                    // caller watches the flags settle.
                    let deadline = sync.deadline;
                    self.peer_sync = Some(sync);
                    self.reply_deadline = Some((now + PEER_ACTION_POLL_INTERVAL).min(deadline));
                    self.next_effect(now)
                }
                Some(_) => Effect::Complete(
                    id,
                    Err(CommandError::Unconfirmed(SessionError::Timeout(
                        IoStage::Receive,
                    ))),
                ),
            },
            PeerSyncCompletion::PeerActionPrep { .. } => {
                self.resolve_peer_action(now, sync.completion, &list, sync.deadline, sync.state)
            }
        }
    }

    /// Resolves a connect or disconnect against the fresh peer list the
    /// action's pre-read just confirmed.
    ///
    /// The no-op decision and the legacy two-connected limit rest on this
    /// list, never on the published snapshot that may predate a connection
    /// change. The action keeps the pre-read's confirmation deadline.
    fn resolve_peer_action(
        &mut self,
        now: Duration,
        completion: PeerSyncCompletion,
        list: &DualConnectionsPeers,
        deadline: Duration,
        state: DeviceState,
    ) -> Effect {
        let PeerSyncCompletion::PeerActionPrep { id, action, peer } = completion else {
            unreachable!("only the action pre-read resolves against the fresh list")
        };
        if list.slot_of(peer).is_none() {
            // The identity was validated against the list at submission, so a
            // missing peer means the list changed since then.
            return Effect::Complete(id, Err(CommandError::PeerListChanged));
        }
        let Ok(body) = list.peer_command_body(peer) else {
            return Effect::Complete(id, Err(CommandError::PeerListUnavailable));
        };
        let kind = match action {
            PeerActionStart::Connect => {
                if list.peer_connected(peer) == Some(true) {
                    return Effect::Complete(id, Ok(CommandOutcome::AlreadyInState(state)));
                }
                if list.peers().iter().filter(|peer| peer.connected).count() >= 2 {
                    return Effect::Complete(id, Err(CommandError::TooManyConnectedPeers));
                }
                PeerActionKind::Connect
            }
            PeerActionStart::Disconnect => {
                if list.peer_connected(peer) == Some(false) {
                    return Effect::Complete(id, Ok(CommandOutcome::AlreadyInState(state)));
                }
                PeerActionKind::Disconnect
            }
            PeerActionStart::Forget => {
                // Forget is resolved and sent from the confirmed list at
                // submission; it never reaches the pre-read.
                unreachable!("forget never reaches the action pre-read")
            }
        };
        let command = match kind {
            PeerActionKind::Connect => DUAL_CONNECTIONS_CONNECT_COMMAND,
            PeerActionKind::Disconnect => DUAL_CONNECTIONS_DISCONNECT_COMMAND,
            PeerActionKind::Forget { .. } => {
                unreachable!("forget never reaches the action pre-read")
            }
        };
        self.peer_action = Some(PeerAction {
            id,
            kind,
            peer,
            sent: false,
            deadline,
        });
        Effect::request(now, command, body.into_frame_body().to_vec())
    }

    /// Abandons an incomplete peer-list read at its shared deadline.
    fn finish_peer_sync_timeout(
        &mut self,
        now: Duration,
        state: DeviceState,
        completion: PeerSyncCompletion,
    ) -> Effect {
        // The confirmed state still admits writes; the list stays unavailable
        // instead of publishing a partial one.
        self.transition(ConnectionState::Ready(state));
        match completion {
            PeerSyncCompletion::Startup => self.next_effect(now),
            PeerSyncCompletion::Toggle(id) => {
                // The flag itself is confirmed; the list could not be read.
                Effect::Complete(id, Ok(CommandOutcome::Applied(state)))
            }
            PeerSyncCompletion::PeerActionPrep { id, .. } => Effect::Complete(
                id,
                Err(CommandError::ReadTimeout(SessionError::Timeout(
                    IoStage::Receive,
                ))),
            ),
            PeerSyncCompletion::Forget { id, .. } | PeerSyncCompletion::PeerAction { id, .. } => {
                Effect::Complete(
                    id,
                    Err(CommandError::Unconfirmed(SessionError::Timeout(
                        IoStage::Receive,
                    ))),
                )
            }
        }
    }

    /// Starts the peer command submitted by its opaque identity.
    ///
    /// The identity is resolved against the current confirmed list: the peer
    /// keeps being addressed after a shift that moved it, while an identity
    /// the list no longer remembers is rejected before any frame is sent. A
    /// connect or disconnect does not decide from that snapshot: the
    /// published list may predate a connection change, so the action first
    /// re-reads the list and only the fresh one settles the no-op decision
    /// and the legacy two-connected limit. The pre-read, the frame and its
    /// confirmation reads share one deadline. A forget is resolved and sent
    /// from the confirmed list at submission; its acknowledgement and control
    /// read confirm the removal. The position resolved here names the peer in
    /// the confirmation outcome, never selects the address.
    fn begin_peer_action(
        &mut self,
        now: Duration,
        id: CommandId,
        action: PeerActionStart,
        peer: PeerId,
        device: DeviceState,
    ) -> Effect {
        let Some(list) = self.peer_list.as_ref() else {
            return Effect::Complete(id, Err(CommandError::PeerListUnavailable));
        };
        if list.slot_of(peer).is_none() {
            // The identity was validated against the published snapshot at
            // submission, so a missing peer means the list changed since then.
            return Effect::Complete(id, Err(CommandError::PeerListChanged));
        }
        match action {
            PeerActionStart::Connect | PeerActionStart::Disconnect => self.begin_peer_sync(
                now,
                device.model,
                device,
                PeerSyncCompletion::PeerActionPrep { id, action, peer },
                now + PEER_ACTION_CONFIRM_TIMEOUT,
            ),
            PeerActionStart::Forget => {
                let Some(position) = list.slot_of(peer) else {
                    return Effect::Complete(id, Err(CommandError::PeerListChanged));
                };
                let Ok(body) = list.peer_command_body(peer) else {
                    return Effect::Complete(id, Err(CommandError::PeerListUnavailable));
                };
                let Some(expected) = list.remaining_ids(position) else {
                    return Effect::Complete(id, Err(CommandError::PeerListChanged));
                };
                self.peer_action = Some(PeerAction {
                    id,
                    kind: PeerActionKind::Forget { position, expected },
                    peer,
                    sent: false,
                    deadline: now + PEER_ACTION_CONFIRM_TIMEOUT,
                });
                Effect::request(
                    now,
                    DUAL_CONNECTIONS_FORGET_COMMAND,
                    body.into_frame_body().to_vec(),
                )
            }
        }
    }

    /// Publishes a read-only view of an unidentified device.
    ///
    /// The view carries the safe model code and reason for the page; no typed
    /// command is accepted and only the sanitized frame capture stays usable.
    fn unidentified(&mut self, now: Duration, state: UnidentifiedState) -> Effect {
        // A read-only connection cannot recover a confirmed snapshot by retrying.
        self.recovery = None;
        self.transition(ConnectionState::Unidentified(state));
        self.next_effect(now)
    }

    fn send_write(&mut self, now: Duration, write: ActiveWrite, body: &[u8]) -> Effect {
        let Some(mut state) = write.model.decode_confirmed_state(body) else {
            // A matching command with an unusable payload keeps the confirmed
            // state and the original deadline; the command waits for a valid reply.
            return self.next_effect(now);
        };
        // The bulk response does not carry the targeted fields, so their last
        // confirmed values are preserved between state reads.
        preserve_extra_state(&mut state, self.view.connection);
        let state = self.apply_evidence(state);
        if self.view.connection == ConnectionState::Ready(state) {
            self.reply_deadline = None;
        } else {
            self.transition(ConnectionState::Ready(state));
        }

        // The fresh response is the admission point for the write: a TWS change
        // after acceptance rejects the write before any frame is transmitted. A
        // button that became unavailable is rejected by `write_body` below.
        if let Some(error) = write.target.write_admission(state) {
            return self.reject_write(now, write, error);
        }

        match write.target.write_body(state, body) {
            Ok(resolved) => {
                let write = ActiveWrite {
                    stage: WriteStage::Ack,
                    expected_auto_power_off: resolved.expected_auto_power_off,
                    expected_easy_chat: resolved.expected_easy_chat,
                    expected_ambient_noise_canceling: resolved.expected_ambient_noise_canceling,
                    expected_managed_sound_mode: resolved.expected_managed_sound_mode,
                    expected_ambient_transparency: resolved.expected_ambient_transparency,
                    expected_spatial_audio: resolved.expected_spatial_audio,
                    expected_equalizer: resolved.expected_equalizer,
                    expected_button: resolved.expected_button,
                    expected_paired_button: resolved.expected_paired_button,
                    expected_colorful_lights: resolved.expected_colorful_lights,
                    expected_volume_balance: resolved.expected_volume_balance,
                    expected_family_button: resolved.expected_family_button,
                    expected_dual_button: resolved.expected_dual_button,
                    expected_cycle: resolved.expected_cycle,
                    expected_limit_high_volume: resolved.expected_limit_high_volume,
                    expected_extended_sound_mode: resolved.expected_extended_sound_mode,
                    expected_a3959_submode: resolved.expected_a3959_submode,
                    expected_anc_personalized: resolved.expected_anc_personalized,
                    requests: resolved.requests,
                    next_request: 0,
                    ..write
                };
                let Some(first) = write.requests.first().cloned() else {
                    // The fresh pre-read settles the D1301 flag without a frame.
                    if let (WriteTarget::D1301(D1301Setting::AutoSwitchOnceAsleep(_)), Some(id)) =
                        (write.target, write.id)
                    {
                        self.active = None;
                        return Effect::Complete(id, Ok(CommandOutcome::AlreadyInState(state)));
                    }
                    return self.finish_write(now, write, state);
                };
                // A resolved write starts with the frame built from the accepted
                // state response; the later composite step is the only kind of
                // request that waits for a confirming response.
                let WriteStep::Frame {
                    command,
                    body: request_body,
                } = first
                else {
                    debug_assert!(false, "a resolved write must start with a frame");
                    return self.reject_write(now, write, ModelError::InvalidSpatialAudioWrite);
                };
                // A submitted A3909 custom EQ write needs an attributable ACK.
                // A live value can still be sent and holds its slot until the
                // deadline when matching ACKs are ambiguous.
                if self.equalizer_ack_is_ambiguous(&write)
                    && write.target.is_ack_only(write.model)
                    && let Some(id) = write.id
                {
                    self.active = None;
                    self.reply_deadline = None;
                    return Effect::Complete(
                        id,
                        Err(CommandError::AcknowledgementAmbiguous { command }),
                    );
                }
                self.active = Some(write);
                Effect::request(now, command, request_body)
            }
            Err(error) => self.reject_write(now, write, error),
        }
    }

    /// Old A3909 EQ ACKs cannot advance any later EQ write on this connection.
    fn equalizer_ack_is_ambiguous(&self, write: &ActiveWrite) -> bool {
        self.a3909_eq_ack_ambiguous && write.is_a3909_equalizer()
    }

    /// Handles the acknowledgement of the request currently awaiting one.
    fn ack_write(&mut self, now: Duration, write: ActiveWrite) -> Effect {
        if write.target.is_action() {
            // The action has no readable state. A matching acknowledgement is
            // the agreed confirmation of receipt. The device drops the link
            // after powering off, so the session no longer accepts writes and
            // waits for that expected end instead of the normal recovery.
            self.active = None;
            let state = match self.view.connection {
                ConnectionState::Ready(state) => state,
                _ => return self.next_effect(now),
            };
            self.transition(ConnectionState::PoweringOff);
            // The expected link end is not a reply, so the powering-off state
            // carries its own bounded wait. Without it a transport that never
            // reports the remote disconnect would leave the session with no
            // timer and no outcome; the deadline expires into the typed
            // receive timeout instead.
            self.reply_deadline = Some(now + POWER_OFF_LINK_END_TIMEOUT);
            return match write.id {
                Some(id) => Effect::Complete(id, Ok(CommandOutcome::Accepted(state))),
                None => self.next_effect(now),
            };
        }

        if write.target.is_ack_only(write.model) {
            // The value is not reported by the state, so the matching
            // acknowledgement is the confirmation. The last confirmed snapshot
            // is published unchanged.
            self.active = None;
            self.reply_deadline = None;
            let state = match self.view.connection {
                ConnectionState::Ready(state) => state,
                _ => return self.next_effect(now),
            };
            return match write.id {
                Some(id) => Effect::Complete(id, Ok(CommandOutcome::Accepted(state))),
                None => self.continue_live_eq(now),
            };
        }

        let mut write = write;
        // The matching acknowledgement is recorded so an ack-only action is
        // accepted even though its read-back carries no readable setting.
        write.ack_received = true;
        write.next_request += 1;
        if write.next_request < write.requests.len() {
            match write.requests[write.next_request].clone() {
                WriteStep::Frame { command, body } => {
                    self.active = Some(write);
                    return Effect::request(now, command, body);
                }
                WriteStep::Resolve { .. } => {
                    // The composite step resends the configuration of the state
                    // the device reports after the previous frame, so read that
                    // state before building the step from it.
                    let command = write.model.state_command();
                    self.active = Some(ActiveWrite {
                        stage: WriteStage::ConfirmStep,
                        ..write
                    });
                    return Effect::read(now, command);
                }
            }
        }
        self.read_back(now, write, None, None)
    }

    /// Completes an invalid write while preserving whether a frame was attempted.
    fn reject_write(&mut self, now: Duration, write: ActiveWrite, error: ModelError) -> Effect {
        self.active = None;
        let Some(id) = write.id else {
            return self.next_effect(now);
        };
        let rejected_before_write =
            !write.may_have_written && write.stage != WriteStage::ConfirmStep;
        let result = write.interrupted_preset(error.into()).unwrap_or({
            if rejected_before_write {
                CommandError::RejectedBeforeWrite(error)
            } else {
                CommandError::Model(error)
            }
        });
        Effect::Complete(id, Err(result))
    }

    fn read_back(
        &mut self,
        now: Duration,
        write: ActiveWrite,
        deadline: Option<Duration>,
        observed: Option<DeviceState>,
    ) -> Effect {
        self.reply_deadline = None;
        let command = write.target.read_back_command(write.model);
        self.active = Some(ActiveWrite {
            stage: WriteStage::ReadBack { deadline, observed },
            ..write
        });
        let send_deadline = now + SEND_TIMEOUT;
        Effect::Request {
            command,
            body: Vec::new(),
            deadline: deadline.map_or(send_deadline, |deadline| deadline.min(send_deadline)),
        }
    }

    fn observe_write(
        &mut self,
        now: Duration,
        deadline: Duration,
        write: ActiveWrite,
        body: &[u8],
    ) -> Effect {
        let Some(state) = self.read_back_state(&write, body) else {
            // Keep the confirmed state and the original deadline for a valid reply.
            return self.next_effect(now);
        };
        let state = self.apply_evidence(state);
        // An action without a readable setting is decided by the acknowledgement
        // that arrived before this state read.
        if write.target.confirms_with_ack() {
            return self.finish_write(now, write, state);
        }
        if write.target.matches(state, write.expectations()) {
            return self.finish_write(now, write, state);
        }

        // A device can acknowledge the write before the new value appears in a state response.
        self.active = Some(ActiveWrite {
            stage: WriteStage::WaitForReadBack {
                deadline,
                observed: state,
            },
            ..write
        });
        self.reply_deadline = Some((now + READ_BACK_INTERVAL).min(deadline));
        self.next_effect(now)
    }

    /// Decodes a write's confirmation response into the confirmed state.
    ///
    /// Most writes are confirmed by the bulk state response. The targeted A3116
    /// voice prompt write is confirmed by its own one-byte read, which is merged
    /// into the last confirmed state.
    fn read_back_state(&self, write: &ActiveWrite, body: &[u8]) -> Option<DeviceState> {
        if !matches!(write.target, WriteTarget::VoicePrompt(_)) || write.model != ModelDriver::A3116
        {
            let mut state = write.model.decode_confirmed_state(body)?;
            preserve_extra_state(&mut state, self.view.connection);
            return Some(state);
        }
        let ConnectionState::Ready(mut state) = self.view.connection else {
            return None;
        };
        write
            .model
            .apply_state_read(
                &mut state,
                write.target.read_back_command(write.model),
                body,
            )
            .ok()?;
        Some(state)
    }

    /// Confirms the preceding step of a composite write from a fresh state
    /// response and starts the step resolved from it.
    ///
    /// The A3954 disables spatial audio by resending the equalizer and hear-id
    /// configuration of the state the device reports, so the second frame is
    /// built from this response, not from the state that predates the enable
    /// step. A response that does not report the preceding frame's controls is a
    /// stale or contradictory answer: the command completes with a typed
    /// mismatch instead of disabling spatial audio from it.
    fn confirm_step(&mut self, now: Duration, write: ActiveWrite, body: &[u8]) -> Effect {
        let Some(mut state) = write.model.decode_confirmed_state(body) else {
            // Keep the confirmed state and the original deadline for a valid reply.
            return self.next_effect(now);
        };
        preserve_extra_state(&mut state, self.view.connection);
        let state = self.apply_evidence(state);
        let Some(WriteStep::Resolve { target, expected }) =
            write.requests.get(write.next_request).cloned()
        else {
            debug_assert!(false, "a confirming step follows a resolved request");
            return self.next_effect(now);
        };
        self.transition(ConnectionState::Ready(state));

        // The confirming response has to report the controls the preceding frame
        // requested; otherwise the device did not apply that step and the
        // composite cannot be built from this answer.
        let expected = ExpectedValues {
            spatial_audio: Some(expected),
            ..ExpectedValues::default()
        };
        if !write.target.matches(state, expected) {
            self.active = None;
            return match write.id {
                Some(id) => Effect::Complete(id, Err(write_failure(write, state))),
                None => self.continue_live_eq(now),
            };
        }

        let resolved = match target.write_body(state, body) {
            Ok(resolved) => resolved,
            Err(error) => return self.reject_write(now, write, error),
        };
        let (command, request_body) = match resolved.requests.as_slice() {
            [WriteStep::Frame { command, body }] => (*command, body.clone()),
            // A step that is not exactly one frame means this answer did not
            // report the controls the composite needs; report the request
            // instead of writing from it.
            _ => {
                self.active = None;
                return match write.id {
                    Some(id) => Effect::Complete(id, Err(write_failure(write, state))),
                    None => self.continue_live_eq(now),
                };
            }
        };
        let mut write = write;
        write.requests[write.next_request] = WriteStep::Frame {
            command,
            body: request_body.clone(),
        };
        write.expected_spatial_audio = resolved.expected_spatial_audio;
        self.active = Some(ActiveWrite {
            stage: WriteStage::Ack,
            ..write
        });
        Effect::request(now, command, request_body)
    }

    fn finish_write(&mut self, now: Duration, write: ActiveWrite, state: DeviceState) -> Effect {
        self.transition(ConnectionState::Ready(state));

        // A reset has no readable value: only the matching acknowledgement
        // accepts it. A state read never turns a missed acknowledgement into a
        // success, even when the state is unchanged.
        if write.target.confirms_with_ack() {
            self.active = None;
            let result = if write.ack_received {
                Ok(CommandOutcome::Accepted(state))
            } else {
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                )))
            };
            return match write.id {
                Some(id) => Effect::Complete(id, result),
                None => self.continue_live_eq(now),
            };
        }

        if !write.target.matches(state, write.expectations()) {
            // A confirmed toggle that observed multipoint disabled cannot keep
            // the list of an earlier enabled session, even when the write
            // itself did not confirm.
            if matches!(write.target, WriteTarget::DualConnections(_))
                && state.dual_connections_enabled() != Some(true)
            {
                self.drop_peer_list();
            }
            self.active = None;
            return match write.id {
                Some(id) => Effect::Complete(id, Err(write_failure(write, state))),
                None => self.continue_live_eq(now),
            };
        }

        self.finish_confirmed(now, write, state)
    }

    /// Completes the write that a confirmation already accepted.
    fn finish_confirmed(
        &mut self,
        now: Duration,
        write: ActiveWrite,
        state: DeviceState,
    ) -> Effect {
        if let Some(rest) = write.preset
            && let Some((target, rest)) = rest.first_field()
        {
            // The preset confirmed this field; the next one starts fresh.
            self.active = Some(ActiveWrite {
                target,
                preset: Some(rest),
                confirmed_preset: Some(state),
                stage: WriteStage::ReadCurrent,
                may_have_written: false,
                ack_received: false,
                expected_auto_power_off: None,
                expected_easy_chat: None,
                expected_ambient_noise_canceling: None,
                expected_managed_sound_mode: None,
                expected_spatial_audio: None,
                expected_equalizer: None,
                expected_button: None,
                expected_paired_button: None,
                expected_colorful_lights: None,
                expected_volume_balance: None,
                expected_family_button: None,
                expected_dual_button: None,
                expected_cycle: None,
                requests: Vec::new(),
                next_request: 0,
                ..write
            });
            return Effect::read(now, write.model.state_command());
        }

        self.active = None;

        // A confirmed multipoint toggle starts or ends the multipoint session
        // that the published list described, so the old list never survives it.
        // The enabling write reports its value only after the refreshed list is
        // read, so a caller never sees the new flag with a list of the previous
        // session.
        if write.target == WriteTarget::DualConnections(true)
            && write.model.capabilities().dual_connections_peer_read
            && let Some(id) = write.id
        {
            return self.begin_peer_sync(
                now,
                write.model,
                state,
                PeerSyncCompletion::Toggle(id),
                now + MULTI_RESPONSE_TIMEOUT,
            );
        }
        if matches!(write.target, WriteTarget::DualConnections(_)) {
            self.drop_peer_list();
        }

        match write.id {
            Some(id) => Effect::Complete(id, Ok(CommandOutcome::Applied(state))),
            None => self.continue_live_eq(now),
        }
    }

    /// Reads the dedicated flag request's reply and either retries or moves on
    /// to the state snapshot that completes the write.
    fn observe_targeted(&mut self, now: Duration, write: ActiveWrite, body: &[u8]) -> Effect {
        let Some(observed) = parse_flag_body(body) else {
            return self.next_effect(now);
        };
        if write.target.targeted_expected() == Some(observed) {
            // The dedicated reply is this connection's LDAC evidence for a model
            // whose bulk state carries no LDAC byte (the A3951); the fresh
            // `01 01` snapshot that follows must agree with it. A model whose
            // state reports the flag keeps the state as the source of truth.
            if matches!(write.target, WriteTarget::Ldac(_)) && write.model.reads_ldac_state() {
                self.ldac = Some(observed);
            }
            let deadline = match write.stage {
                WriteStage::TargetedRead {
                    deadline: Some(deadline),
                } => deadline,
                _ => now + TARGETED_CONFIRMATION_TIMEOUT,
            };
            self.reply_deadline = None;
            self.active = Some(ActiveWrite {
                stage: WriteStage::TargetedSnapshot { deadline },
                ..write
            });
            return Effect::read(now, write.model.state_command());
        }
        self.active = Some(ActiveWrite {
            targeted_observed: Some(observed),
            ..write
        });
        self.reply_deadline = Some(now + READ_BACK_INTERVAL);
        self.next_effect(now)
    }

    /// Completes a flag write once the dedicated request confirmed it and a
    /// fresh state response supplies the snapshot.
    ///
    /// The fresh response is the source of truth for the published state. A
    /// snapshot that contradicts the confirmed flag keeps the previous snapshot
    /// and is retried until the confirmation deadline; after that the write is
    /// reported as unconfirmed instead of applied with an opposite snapshot.
    /// The separately read firmware and LDAC evidence are merged into the
    /// decoded response, so a model whose bulk state carries no LDAC byte (the
    /// A3951) still reports the flag the dedicated read just confirmed.
    fn finish_targeted(
        &mut self,
        now: Duration,
        deadline: Duration,
        write: ActiveWrite,
        body: &[u8],
    ) -> Effect {
        let Some(state) = write.model.decode_confirmed_state(body) else {
            // A malformed reply keeps the confirmed flag; retry within the deadline.
            self.reply_deadline = Some((now + READ_BACK_INTERVAL).min(deadline));
            return self.next_effect(now);
        };
        let state = self.apply_evidence(state);
        if write.target.matches(state, write.expectations()) {
            self.transition(ConnectionState::Ready(state));
            return self.finish_confirmed(now, write, state);
        }
        if now >= deadline {
            return self.reject_targeted_snapshot(write);
        }
        self.reply_deadline = Some((now + READ_BACK_INTERVAL).min(deadline));
        self.next_effect(now)
    }

    /// Reports a flag write whose snapshot still contradicts the confirmed flag
    /// at the deadline as unconfirmed without publishing a contradictory state.
    fn reject_targeted_snapshot(&mut self, write: ActiveWrite) -> Effect {
        self.active = None;
        self.reply_deadline = None;
        match write.id {
            Some(id) => Effect::Complete(
                id,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                ))),
            ),
            None => self.next_effect(Duration::ZERO),
        }
    }

    fn reject_targeted(&mut self, write: ActiveWrite) -> Effect {
        self.active = None;
        self.reply_deadline = None;
        match write.id {
            Some(id) => Effect::Complete(
                id,
                Err(CommandError::LdacMismatch {
                    requested: write.target.targeted_expected().unwrap_or(false),
                    observed: write.targeted_observed,
                }),
            ),
            None => self.next_effect(Duration::ZERO),
        }
    }

    /// Continues after a live-equalizer write finishes.
    ///
    /// A pending value waits at least one full interval after this write.
    fn continue_live_eq(&mut self, now: Duration) -> Effect {
        if let Some(pending) = &mut self.pending_eq {
            pending.ready_at = pending.ready_at.max(now + EQ_WRITE_INTERVAL);
        }
        self.next_effect(now)
    }

    /// The reply deadline a sent request waits for.
    ///
    /// A confirming targeted read keeps the deadline captured on its first
    /// request, so retries stay inside one bounded window.
    fn reply_deadline_for(&mut self, timeout: Duration) -> Duration {
        if let Some(aux) = &mut self.active_aux {
            return match &mut aux.stage {
                AuxStage::ReadBack { deadline, .. } => *deadline.get_or_insert(timeout),
                AuxStage::WaitForReadBack { deadline, .. } => *deadline,
                _ => timeout,
            };
        }
        match &mut self.active {
            Some(ActiveWrite {
                stage: WriteStage::ReadBack { deadline, .. },
                ..
            }) => *deadline.get_or_insert(timeout),
            Some(ActiveWrite {
                stage: WriteStage::WaitForReadBack { deadline, .. },
                ..
            }) => *deadline,
            Some(ActiveWrite {
                stage: WriteStage::TargetedSnapshot { deadline },
                ..
            }) => timeout.min(*deadline),
            _ => timeout,
        }
    }

    /// Decodes a targeted reply for the kind of operation that reads it.
    fn decode_aux_read(&self, request: AuxRequest, body: &[u8]) -> Result<AuxRead, ModelError> {
        match request {
            AuxRequest::ReadTimer | AuxRequest::SetTimer(_) => {
                AutoStopTimer::decode(body).map(AuxRead::Timer)
            }
            AuxRequest::ReadAlarms | AuxRequest::SetAlarm(_) | AuxRequest::DeleteAlarm(_) => {
                d1301::decode_alarms(body).map(AuxRead::Alarms)
            }
        }
    }

    /// Completes the first targeted read: a read result, or the write it resolves.
    fn aux_read_current(&mut self, now: Duration, aux: ActiveAux, body: &[u8]) -> Effect {
        let read = match self.decode_aux_read(aux.request, body) {
            Ok(read) => read,
            Err(error) => {
                self.active_aux = None;
                return Effect::Complete(aux.id, Err(error.into()));
            }
        };
        match (aux.request, read) {
            (AuxRequest::ReadTimer, AuxRead::Timer(timer)) => {
                self.active_aux = None;
                Effect::Complete(aux.id, Ok(CommandOutcome::AutoStopTimer(timer)))
            }
            (AuxRequest::ReadAlarms, AuxRead::Alarms(alarms)) => {
                self.active_aux = None;
                Effect::Complete(aux.id, Ok(CommandOutcome::Alarms(alarms)))
            }
            (AuxRequest::SetTimer(setting), AuxRead::Timer(timer)) => {
                // The timer body repeats the unidentified byte of this report.
                let body = d1301::SleepControlWrite::AutoStopTimer {
                    setting,
                    unknown: timer.unknown,
                }
                .encode()
                .to_vec();
                self.active_aux = Some(ActiveAux {
                    stage: AuxStage::Ack,
                    expected: Some(AuxExpected::Timer(setting)),
                    ..aux
                });
                Effect::request(now, d1301::SLEEP_CONTROL_COMMAND, body)
            }
            (AuxRequest::SetAlarm(alarm), AuxRead::Alarms(alarms)) => {
                let change = AlarmChange::Set(alarm);
                match d1301::alarms_after_set(&alarms, alarm) {
                    Ok(expected) => {
                        self.active_aux = Some(ActiveAux {
                            stage: AuxStage::Ack,
                            expected: Some(AuxExpected::Alarms(expected)),
                            ..aux
                        });
                        Effect::request(now, change.command(), change.write_body())
                    }
                    Err(_) => {
                        self.active_aux = None;
                        Effect::Complete(
                            aux.id,
                            Err(CommandError::AlarmUnavailable {
                                requested: change,
                                observed_len: alarms.len(),
                            }),
                        )
                    }
                }
            }
            (AuxRequest::DeleteAlarm(id), AuxRead::Alarms(alarms)) => {
                let change = AlarmChange::Delete(id);
                match d1301::alarms_after_delete(&alarms, id) {
                    Ok(expected) => {
                        self.active_aux = Some(ActiveAux {
                            stage: AuxStage::Ack,
                            expected: Some(AuxExpected::Alarms(expected)),
                            ..aux
                        });
                        Effect::request(now, change.command(), change.write_body())
                    }
                    Err(_) => {
                        self.active_aux = None;
                        Effect::Complete(
                            aux.id,
                            Err(CommandError::AlarmUnavailable {
                                requested: change,
                                observed_len: alarms.len(),
                            }),
                        )
                    }
                }
            }
            // The decoder always returns the value the requested read carries.
            _ => {
                self.active_aux = None;
                Effect::Complete(
                    aux.id,
                    Err(CommandError::Model(ModelError::InvalidSleepOperation)),
                )
            }
        }
    }

    /// Sends or retries the confirming targeted read of a write.
    fn aux_read_back(
        &mut self,
        now: Duration,
        aux: ActiveAux,
        deadline: Option<Duration>,
        observed: Option<AuxRead>,
    ) -> Effect {
        self.reply_deadline = None;
        self.active_aux = Some(ActiveAux {
            stage: AuxStage::ReadBack { deadline, observed },
            ..aux
        });
        let send_deadline = now + SEND_TIMEOUT;
        Effect::Request {
            command: aux.request.read_command(),
            body: Vec::new(),
            deadline: deadline.map_or(send_deadline, |deadline| deadline.min(send_deadline)),
        }
    }

    /// Checks a confirming targeted reply against the requested value.
    fn aux_observe(
        &mut self,
        now: Duration,
        deadline: Duration,
        aux: ActiveAux,
        body: &[u8],
    ) -> Effect {
        let Ok(read) = self.decode_aux_read(aux.request, body) else {
            // An unusable reply does not confirm; retry inside the deadline.
            self.active_aux = Some(ActiveAux {
                stage: AuxStage::ReadBack {
                    deadline: Some(deadline),
                    observed: None,
                },
                ..aux
            });
            self.reply_deadline = Some((now + READ_BACK_INTERVAL).min(deadline));
            return self.next_effect(now);
        };
        let confirmed = match (&aux.expected, &read) {
            (Some(AuxExpected::Timer(setting)), AuxRead::Timer(timer)) => setting.matches(*timer),
            (Some(AuxExpected::Alarms(expected)), AuxRead::Alarms(alarms)) => expected == alarms,
            _ => false,
        };
        if confirmed {
            return self.finish_aux(aux, read);
        }

        self.active_aux = Some(ActiveAux {
            stage: AuxStage::WaitForReadBack {
                deadline,
                observed: read,
            },
            ..aux
        });
        self.reply_deadline = Some((now + READ_BACK_INTERVAL).min(deadline));
        self.next_effect(now)
    }

    /// Completes a targeted operation confirmed by the requested value.
    fn finish_aux(&mut self, aux: ActiveAux, read: AuxRead) -> Effect {
        self.active_aux = None;
        let outcome = match read {
            AuxRead::Timer(timer) => CommandOutcome::AutoStopTimer(timer),
            AuxRead::Alarms(alarms) => CommandOutcome::Alarms(alarms),
        };
        Effect::Complete(aux.id, Ok(outcome))
    }

    /// Completes a targeted write whose read-back did not confirm the request.
    fn aux_mismatch(&mut self, aux: ActiveAux, observed: Option<AuxRead>) -> Effect {
        self.active_aux = None;
        let error = match aux.request {
            AuxRequest::SetTimer(requested) => CommandError::AutoStopTimerMismatch {
                requested,
                observed: match observed {
                    Some(AuxRead::Timer(timer)) => Some(timer),
                    _ => None,
                },
            },
            request => CommandError::AlarmMismatch {
                requested: request
                    .change()
                    .expect("only an alarm write reaches a mismatch"),
                observed_len: match observed {
                    Some(AuxRead::Alarms(alarms)) => Some(alarms.len()),
                    _ => None,
                },
            },
        };
        Effect::Complete(aux.id, Err(error))
    }

    /// Handles an auxiliary operation whose reply deadline elapsed.
    fn handle_aux_timeout(&mut self, now: Duration, aux: ActiveAux) -> Effect {
        self.reply_deadline = None;
        match aux.stage.clone() {
            // A device can apply a write without acknowledging it.
            AuxStage::Ack => self.aux_read_back(now, aux, None, None),
            AuxStage::WaitForReadBack { deadline, observed } if now < deadline => {
                self.aux_read_back(now, aux, Some(deadline), Some(observed))
            }
            AuxStage::WaitForReadBack { observed, .. } => self.aux_mismatch(aux, Some(observed)),
            AuxStage::ReadBack {
                deadline: Some(deadline),
                observed,
            } => {
                if now < deadline {
                    return self.aux_read_back(now, aux, Some(deadline), observed);
                }
                match observed {
                    Some(observed) => self.aux_mismatch(aux, Some(observed)),
                    None => self.aux_read_timeout(aux),
                }
            }
            AuxStage::ReadBack {
                deadline: None,
                observed,
            } => match observed {
                Some(observed) => self.aux_mismatch(aux, Some(observed)),
                None => self.aux_read_timeout(aux),
            },
            AuxStage::ReadCurrent => self.aux_read_timeout(aux),
        }
    }

    /// Completes an auxiliary operation that never received a confirming reply.
    fn aux_read_timeout(&mut self, aux: ActiveAux) -> Effect {
        self.active_aux = None;
        if aux.request.write_command().is_some() && !matches!(aux.stage, AuxStage::ReadCurrent) {
            // The write may have reached the device; do not report success.
            return self.aux_mismatch(aux, None);
        }
        Effect::Complete(
            aux.id,
            Err(CommandError::ReadTimeout(SessionError::Timeout(
                IoStage::Receive,
            ))),
        )
    }

    fn mark_write_attempt(&mut self) {
        // A pending peer action is a per-peer frame (forget, connect or
        // disconnect) being sent: the session sends no other request while it
        // waits for the reply or the confirmation read.
        if let Some(action) = &mut self.peer_action {
            action.sent = true;
        }
        if let Some(write) = &mut self.active
            && write.stage == WriteStage::Ack
        {
            write.may_have_written = true;
        }
    }

    pub fn terminal_command_error(&self, id: CommandId) -> CommandError {
        let failure = match self.view.connection {
            ConnectionState::Failed(error) => error,
            _ => SessionError::Closed,
        };
        let write = self.active.clone().filter(|write| write.id == Some(id));
        let may_have_written = write.as_ref().is_some_and(|write| write.may_have_written);
        let aux = self.active_aux.as_ref().filter(|aux| aux.id == id);
        if let Some(partial) = write.and_then(|write| write.interrupted_preset(failure)) {
            return partial;
        }
        let pending_peer = self
            .peer_action
            .as_ref()
            .is_some_and(|action| action.id == id && action.sent)
            || self.peer_sync.as_ref().is_some_and(|sync| {
                matches!(
                    &sync.completion,
                    PeerSyncCompletion::Forget { id: pending, .. }
                        | PeerSyncCompletion::PeerAction { id: pending, .. }
                        if *pending == id
                )
            });
        if matches!(
            failure,
            SessionError::Transport {
                error: TransportError::Disconnected,
                ..
            }
        ) {
            CommandError::Disconnected
        } else if may_have_written
            || pending_peer
            || aux.is_some_and(|aux| {
                aux.request.write_command().is_some() && !matches!(aux.stage, AuxStage::ReadCurrent)
            })
        {
            CommandError::Unconfirmed(failure)
        } else {
            failure.into()
        }
    }

    fn fail(&mut self, now: Duration, error: SessionError) -> Effect {
        // A confirmed power-off predicts the device dropping the link. That
        // expected end finishes the session and never starts recovery, while a
        // link loss before the acknowledgement keeps the normal policy below.
        if self.view.connection == ConnectionState::PoweringOff && is_link_end(error) {
            return self.stop_powered_off();
        }

        if self.reconnect_policy == ReconnectPolicy::Internal
            && self.recovery.is_none()
            && let ConnectionState::Ready(last_confirmed) = self.view.connection
            && matches!(
                error,
                SessionError::Transport {
                    error: TransportError::Disconnected | TransportError::Closed,
                    ..
                }
            )
        {
            self.recovery = Some(Recovery {
                deadline: now + RECOVERY_WINDOW,
                last_confirmed,
                reason: error,
            });
        }

        if self.recovery.is_some() && retryable(error) {
            // The deferred live value does not survive a lost connection; applying
            // it again takes a new user action.
            let interrupted_preset = self
                .active
                .take()
                .and_then(|write| Some((write.id?, write.interrupted_preset(error)?)));
            self.active_aux = None;
            // A probe belongs to the lost connection; its command is completed
            // as disconnected by the runner and never replayed on the new one.
            self.active_probe = None;
            self.pending_eq = None;
            self.queue.clear();
            self.receive_cutoff = 0;
            self.transition(ConnectionState::Connecting);
            return Effect::Release {
                deadline: now + CLOSE_TIMEOUT,
                interrupted_preset,
            };
        }

        self.stop_with(error)
    }

    fn stop_with(&mut self, error: SessionError) -> Effect {
        self.recovery = None;
        self.transition(ConnectionState::Failed(error));
        Effect::Stop
    }

    /// Ends the session after the link ended as predicted by a confirmed power off.
    fn stop_powered_off(&mut self) -> Effect {
        self.recovery = None;
        self.transition(ConnectionState::PoweredOff);
        Effect::Stop
    }

    fn limit_to_recovery(&self, mut effect: Effect) -> Effect {
        if let Some(recovery) = self.recovery {
            match &mut effect {
                Effect::Open { deadline, .. }
                | Effect::Release { deadline, .. }
                | Effect::RetryAt(deadline)
                | Effect::Request { deadline, .. } => {
                    *deadline = (*deadline).min(recovery.deadline);
                }
                Effect::Receive(deadline) => {
                    *deadline =
                        Some(deadline.map_or(recovery.deadline, |at| at.min(recovery.deadline)));
                }
                _ => {}
            }
        }
        effect
    }

    /// Keeps transport sends inside a peer action's overall budget. This covers
    /// the initial list request, timeout restarts, ordinary polls and the peer
    /// frame itself; limiting only the receive timer would let a slow send run
    /// past the confirmation deadline.
    fn limit_to_peer_deadline(&self, mut effect: Effect) -> Effect {
        let deadline = self
            .peer_action
            .as_ref()
            .map(|action| action.deadline)
            .or_else(|| self.peer_sync.as_ref().map(|sync| sync.deadline));
        if let (Some(overall), Effect::Request { deadline, .. }) = (deadline, &mut effect) {
            *deadline = (*deadline).min(overall);
        }
        effect
    }

    fn transition(&mut self, connection: ConnectionState) {
        self.reply_deadline = None;
        if let ConnectionState::Ready(state) = connection {
            self.view.last_confirmed = Some(state);
            // A state that cannot have multipoint peers never keeps a list.
            if state.dual_connections_enabled() != Some(true) {
                self.drop_peer_list();
            }
        } else {
            // The masked peer list belongs to one confirmed connection and is
            // not carried across a reconnect or a read-only fallback.
            self.drop_peer_list();
            // A close or a terminal failure still has to answer a peer
            // operation that may have reached the device: the runner computes
            // the terminal result after the state machine stops, so the
            // in-flight operation is kept until then and reported as
            // unconfirmed instead of a clean result. Every other non-ready
            // transition drops it, because a reconnect finishes the pending
            // commands as disconnected before any new frame.
            if !connection.is_terminal() {
                self.peer_sync = None;
                self.peer_action = None;
            }
        }
        self.view.connection = connection;
        self.view.revision += 1;
    }
}

/// Whether the transport reported the end of the link rather than a local fault.
fn is_link_end(error: SessionError) -> bool {
    matches!(
        error,
        SessionError::Transport {
            error: TransportError::Disconnected | TransportError::Closed,
            ..
        }
    )
}

fn retryable(error: SessionError) -> bool {
    matches!(
        error,
        SessionError::Timeout(_)
            | SessionError::Transport {
                error: TransportError::Disconnected
                    | TransportError::Closed
                    | TransportError::DeviceNotFound
                    | TransportError::Unavailable
                    | TransportError::Busy
                    | TransportError::Io,
                ..
            }
    )
}

/// The typed failure for a write whose read-back did not match the request.
///
/// A preset field failure carries the last confirmed snapshot, so the fields
/// confirmed before it stay observable; a live-equalizer write has no
/// submitter and never reaches this mapping.
fn write_failure(write: ActiveWrite, state: DeviceState) -> CommandError {
    match write.target {
        WriteTarget::SoundMode(requested) | WriteTarget::SoundModeStrength(requested) => {
            let Some(observed) = state.sound_mode_setting() else {
                return CommandError::Model(ModelError::InvalidSoundModeWrite);
            };
            if write.preset.is_some() {
                CommandError::PresetMismatch {
                    field: PresetFieldMismatch::SoundMode {
                        requested,
                        observed,
                    },
                    confirmed: Box::new(state),
                }
            } else {
                CommandError::ModeMismatch {
                    requested,
                    observed,
                }
            }
        }
        WriteTarget::AmbientMode(requested) => {
            let Some(observed) = state.sound_mode else {
                return CommandError::Model(ModelError::InvalidSoundModeWrite);
            };
            if write.preset.is_some() {
                CommandError::PresetMismatch {
                    field: PresetFieldMismatch::AmbientMode {
                        requested,
                        observed,
                    },
                    confirmed: Box::new(state),
                }
            } else {
                CommandError::AmbientModeMismatch {
                    requested,
                    observed,
                }
            }
        }
        WriteTarget::AmbientNoiseCancelingMode(requested) => {
            let Some(ambient) = write
                .expected_ambient_noise_canceling
                .map(|expected| expected.ambient)
            else {
                return CommandError::Model(ModelError::InvalidNoiseCancelingModeWrite);
            };
            CommandError::AmbientNoiseCancelingMismatch {
                requested,
                observed: state.ambient_noise_canceling_mode(),
                ambient,
                observed_ambient: state.sound_mode,
            }
        }
        WriteTarget::Equalizer(requested) => {
            let field = if state.model.equalizer_is_stereo() {
                PresetFieldMismatch::StereoEqualizer {
                    requested,
                    observed_left: state.equalizer_left,
                    observed_right: state.equalizer_right,
                }
            } else {
                PresetFieldMismatch::Equalizer {
                    requested,
                    observed: state.equalizer,
                }
            };
            CommandError::PresetMismatch {
                field,
                confirmed: Box::new(state),
            }
        }
        WriteTarget::GamingMode(requested) => CommandError::GamingModeMismatch {
            requested,
            observed: state.gaming_mode,
        },
        WriteTarget::AutoPowerOff(requested) => CommandError::AutoPowerOffMismatch {
            requested,
            observed: state.auto_power_off,
        },
        WriteTarget::CaseFeatures(requested) => CommandError::CaseFeaturesMismatch {
            requested,
            observed: state.case_features,
        },
        WriteTarget::SpatialAudio(requested) => CommandError::SpatialAudioMismatch {
            requested,
            observed: state.spatial_audio,
        },
        WriteTarget::SpatialAudioContent(requested) => CommandError::SpatialAudioContentMismatch {
            requested,
            observed: state.spatial_audio,
        },
        WriteTarget::SpatialAudioTracking(requested) => {
            CommandError::SpatialAudioTrackingMismatch {
                requested,
                observed: state.spatial_audio.and_then(|controls| controls.music_mode),
            }
        }
        WriteTarget::SoundLeakCompensation(requested) => {
            CommandError::SoundLeakCompensationMismatch {
                requested,
                observed: state.sound_leak_compensation,
            }
        }
        WriteTarget::CaseLanguage(requested) => CommandError::CaseLanguageMismatch {
            requested,
            observed: state.case_language,
        },
        WriteTarget::EasyChat(requested) => CommandError::EasyChatMismatch {
            requested,
            observed: state.easy_chat,
        },
        WriteTarget::PressSensitivity(requested) => CommandError::PressSensitivityMismatch {
            requested,
            observed: state.press_sensitivity,
        },
        WriteTarget::Volume(requested) => CommandError::VolumeMismatch {
            requested,
            observed: state.volume,
        },
        WriteTarget::DolbyAudio(requested) => CommandError::FlagMismatch {
            flag: "Dolby Audio",
            requested,
            observed: state.settings.dolby_audio,
        },
        WriteTarget::SideTone(requested) => CommandError::FlagMismatch {
            flag: "side tone",
            requested,
            observed: state.side_tone,
        },
        WriteTarget::VoicePrompt(requested) => {
            if state.model == ModelDriver::A3116 {
                CommandError::VoicePromptMismatch {
                    requested,
                    observed: state.voice_prompt,
                }
            } else {
                CommandError::FlagMismatch {
                    flag: "voice prompt",
                    requested,
                    observed: state.voice_prompt_enabled(),
                }
            }
        }
        WriteTarget::PowerOff => CommandError::PowerOffUnconfirmed,
        WriteTarget::ImmersiveExperience(_) => {
            CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))
        }
        WriteTarget::ExtendedSoundMode(requested) => {
            if write.expected_ambient_transparency.is_some() {
                let ExtendedSoundModeSetting::Transparency(requested) = requested else {
                    return CommandError::Model(ModelError::InvalidTransparencyModeWrite);
                };
                CommandError::TransparencyModeMismatch {
                    requested,
                    observed: state.ambient_transparency_mode(),
                }
            } else {
                CommandError::ExtendedSoundModeMismatch {
                    requested,
                    observed: state.extended_sound_modes,
                }
            }
        }
        WriteTarget::AncPersonalized(requested) => CommandError::AncPersonalizedMismatch {
            requested,
            observed: state.anc_personalized_to_ear_canal,
        },
        WriteTarget::ButtonAction {
            button,
            gesture,
            action,
            ..
        } => CommandError::ButtonActionMismatch {
            button,
            gesture,
            requested: action,
            observed: write
                .expected_button
                .and_then(|expected| expected.observed_action(state))
                .or_else(|| {
                    write
                        .expected_paired_button
                        .and_then(|expected| expected.observed(state))
                        .flatten()
                })
                .or_else(|| {
                    let tws_connected = state.tws_connected?;
                    state
                        .paired?
                        .buttons?
                        .status(button, gesture)?
                        .action(tws_connected)
                }),
        },
        WriteTarget::CallButtonAction {
            button,
            gesture,
            action,
        } => CommandError::ButtonActionMismatch {
            button,
            gesture,
            requested: action,
            observed: write
                .expected_paired_button
                .and_then(|expected| expected.observed(state))
                .flatten(),
        },
        WriteTarget::DualButtonAction { button, action } => CommandError::ButtonMismatch {
            button,
            requested: action,
            observed: state.dual_button_action(button),
        },
        WriteTarget::TouchTone(requested) => CommandError::TouchToneMismatch {
            requested,
            observed: state.touch_tone_enabled(),
        },
        WriteTarget::A3959Submode(requested) => CommandError::SoundModeSettingMismatch {
            requested,
            observed: state.a3959_submode_observed(requested),
        },
        WriteTarget::ManagedSoundMode(requested) => CommandError::ManagedSoundModeMismatch {
            requested,
            observed: state.managed_sound_mode_value(requested.field),
        },
        WriteTarget::FamilyButtonAction { button, action, .. } => {
            CommandError::FamilyButtonMismatch {
                button,
                requested: action,
                // Report the action half the write changed, not the half a reply
                // with another TWS status would select. A disabled entry reports no
                // effective action; a layout that ignores the legacy enabled flag is
                // disabled by its action nibble.
                observed: write.expected_family_button.and_then(|expected| {
                    let status = state.family_buttons?.status(expected.button)?;
                    if state.model.family_button_ignores_enabled_flag() {
                        (status.action(expected.tws_connected) != crate::DISABLED_ACTION)
                            .then_some(status.action(expected.tws_connected))
                    } else if status.is_disabled(expected.tws_connected) {
                        None
                    } else {
                        Some(status.action(expected.tws_connected))
                    }
                }),
            }
        }
        // A reset is only completed through `finish_write` with the recorded
        // acknowledgement, so a mismatching read-back never reaches this branch.
        WriteTarget::ResetButtons => {
            CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))
        }
        WriteTarget::ButtonConfiguration(requested) => CommandError::ButtonConfigurationMismatch {
            requested,
            observed: state.settings.button_double_press,
        },
        WriteTarget::AmbientSoundModeCycle(requested) => {
            CommandError::AmbientSoundModeCycleMismatch {
                requested,
                observed: state.ambient_sound_mode_cycle.or(state
                    .settings
                    .ambient_sound_mode_cycle
                    .map(AmbientSoundModeCycleState::Shared)),
            }
        }
        WriteTarget::LimitHighVolume { .. } | WriteTarget::LimitHighVolumeRefreshRate(_) => {
            CommandError::LimitHighVolumeMismatch {
                requested: write.expected_limit_high_volume,
                observed: state.settings.limit_high_volume,
            }
        }
        WriteTarget::WearingDetection(requested) => CommandError::WearingDetectionMismatch {
            requested,
            observed: state.wearing_detection,
        },
        WriteTarget::DualConnections(requested) => CommandError::DualConnectionsMismatch {
            requested,
            observed: state.dual_connections_enabled(),
        },
        WriteTarget::Ldac(requested) => CommandError::LdacMismatch {
            requested,
            observed: state.ldac_enabled(),
        },
        WriteTarget::ButtonsEnabled(requested) => CommandError::ButtonsEnabledMismatch {
            requested,
            observed: state.buttons_enabled(),
        },
        WriteTarget::ColorfulLights(requested) => CommandError::ColorfulLightsMismatch {
            requested,
            observed: write
                .expected_colorful_lights
                .and_then(|expected| expected.observed(state)),
        },
        WriteTarget::VolumeBalance(requested) => CommandError::VolumeBalanceMismatch {
            requested,
            observed: write
                .expected_volume_balance
                .and_then(|expected| expected.observed(state)),
        },
        WriteTarget::AutoPlayPause(requested) => CommandError::FlagMismatch {
            flag: "auto play/pause",
            requested,
            observed: state.settings.auto_play_pause,
        },
        WriteTarget::BatteryAlert(requested) => CommandError::FlagMismatch {
            flag: "battery notice",
            requested,
            observed: state.settings.battery_alert,
        },
        WriteTarget::LowBatteryPrompt(requested) => CommandError::FlagMismatch {
            flag: "low battery prompt",
            requested,
            observed: state.low_battery_prompt_enabled(),
        },
        WriteTarget::WearingTone(requested) => CommandError::FlagMismatch {
            flag: "wearing tone",
            requested,
            observed: state.settings.wearing_tone,
        },
        WriteTarget::SurroundSound(requested) => CommandError::FlagMismatch {
            flag: "surround sound",
            requested,
            observed: state.reported_surround_sound(),
        },
        WriteTarget::TouchLock(requested) => CommandError::FlagMismatch {
            flag: "touch lock",
            requested,
            observed: state.touch_lock,
        },
        WriteTarget::AmbientSoundPrompt(requested) => CommandError::FlagMismatch {
            flag: "ambient sound prompt",
            requested,
            observed: state.settings.ambient_sound_prompt,
        },
        WriteTarget::D1301(requested) => CommandError::SleepSettingMismatch {
            requested,
            observed: requested.observed(state),
        },
    }
}

/// Keeps the last confirmed values of fields that are outside the bulk state.
fn preserve_extra_state(state: &mut DeviceState, connection: ConnectionState) {
    if let ConnectionState::Ready(previous) = connection
        && state.voice_prompt.is_none()
    {
        state.voice_prompt = previous.voice_prompt;
    }
}

/// Reads the one-byte flag body of the dedicated LDAC request.
///
/// Only the documented disabled (`0`) and enabled (`1`) values decode; any
/// other body reports no flag at all. An unknown flag cannot confirm either
/// direction, so the request is retried until its confirmation deadline.
fn parse_flag_body(body: &[u8]) -> Option<bool> {
    let [value] = body else {
        return None;
    };
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3062_LDAC, BUTTON_RESET_COMMAND, EQUALIZER_COMMAND, LDAC_COMMAND, SOUND_MODE_COMMAND,
        SoundMode, SoundModeSetting,
    };
    use openscl4_protocol::encode_frame;

    use super::*;

    const STATE: &[u8] = include_bytes!("../../../data/a3954-pilot-state.bin");
    const A3062_STATE: &[u8] = include_bytes!("../../../data/a3062-pilot-state.bin");
    const A3062_PEERS: &[u8] = include_bytes!("../../../data/a3062-dual-connections.bin");
    const A3062_NORMAL: &[u8] = include_bytes!("../../../data/a3062-mode-normal.bin");
    const A3062_TRANSPARENCY: &[u8] = include_bytes!("../../../data/a3062-mode-transparency.bin");
    // The a3062-anc/transparency frame from conformance.json.
    const A3062_TRANSPARENCY_WRITE: &[u8] =
        b"\x08\xee\0\0\0\x06\x81\x10\0\x01\x51\x01\x01\0\x05\xe6";
    const A3949_STATE: &[u8] = include_bytes!("../../../data/a3949-pilot-state.bin");
    const A3116_STATE: &[u8] = include_bytes!("../../../data/a3116-pilot-state.bin");
    /// The published A3028 body from `core/data/a3028-a3029-mode-reference.json`.
    const A3028_STATE: &[u8] = &[
        0x05, 0x00, 0xfe, 0xfe, 0x3c, 0xb4, 0x8f, 0xa0, 0x8e, 0xb4, 0x74, 0x88, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x01, 0x00, 0x30, 0x32, 0x2e, 0x33, 0x30, 0x33,
        0x30, 0x32, 0x38, 0x54, 0x45, 0x53, 0x54, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30,
    ];

    #[test]
    fn frame_and_timer_from_the_prior_generation_are_ignored_during_sync() {
        let mut machine = SessionMachine::new(ReconnectPolicy::Internal);
        let now = Duration::ZERO;
        let identity = b"04.2904.29A3954DEMO0000000";
        let state = state_without_peers();
        let sent = || Input::RequestSent { receive_cutoff: 0 };

        assert!(matches!(machine.open(now), Effect::Open { .. }));
        let old = machine.view().generation;
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, identity));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));

        let reason = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        assert!(matches!(
            machine.input(now, Input::Failed(reason)),
            Effect::Release { .. }
        ));
        assert!(matches!(
            machine.input(now, Input::Released),
            Effect::RetryAt(_)
        ));
        let now = RETRY_INTERVAL;
        assert!(matches!(
            machine.input(now, Input::RetryElapsed),
            Effect::Open { .. }
        ));
        let new = machine.view().generation;
        assert!(new > old);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, identity));
        machine.input(now, sent());

        let reconnecting = machine.view();
        assert!(
            machine
                .input_from(old, now, inbound(STATE_COMMAND, &state))
                .is_none()
        );
        assert!(machine.input_from(old, now, Input::TimerElapsed).is_none());
        assert_eq!(machine.view(), reconnecting);
        assert!(
            machine
                .input_from(new, now, inbound(STATE_COMMAND, &state))
                .is_some()
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
    }

    #[test]
    fn keeps_the_deadline_from_send_success_across_unrelated_frames() {
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        let request = machine.input(Duration::ZERO, Input::Opened);
        assert!(
            matches!(request, Effect::Request { command: IDENTITY_COMMAND, body, deadline } if body.is_empty() && deadline == SEND_TIMEOUT)
        );

        let sent = Duration::from_secs(1);
        let expected = sent + REPLY_TIMEOUT;
        let receive = machine.input(sent, Input::RequestSent { receive_cutoff: 0 });
        assert!(matches!(receive, Effect::Receive(Some(deadline)) if deadline == expected));

        let receive = machine.input(sent + Duration::from_millis(500), inbound([0, 0], &[]));
        assert!(matches!(receive, Effect::Receive(Some(deadline)) if deadline == expected));

        let fallback = machine.input(expected, Input::TimerElapsed);
        assert!(matches!(
            fallback,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(expected, Input::RequestSent { receive_cutoff: 0 });
        // The alternate framing is probed before the session gives up.
        let fallback = machine.input(expected + REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(fallback, Effect::Release { .. }));
        let now = expected + REPLY_TIMEOUT;
        assert!(matches!(
            machine.input(now, Input::Released),
            Effect::RetryAt(_)
        ));
        let now = now + RETRY_INTERVAL;
        assert!(matches!(
            machine.input(now, Input::RetryElapsed),
            Effect::Open {
                checksum_kind: ChecksumKind::None,
                ..
            }
        ));
        let probe = machine.input(now, Input::Opened);
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let stopped = machine.input(now + REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(stopped, Effect::Stop));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Failed(SessionError::Timeout(IoStage::Receive))
        );
    }

    #[test]
    fn ack_requests_read_back_and_never_completes_without_a_matching_mode() {
        let now = Duration::ZERO;
        let model = ModelDriver::A3954;
        let state = state_without_peers();
        let original = model.decode_state(&state).expect("decode baseline fixture");
        assert_eq!(
            original
                .sound_mode_write(SoundModeSetting::NORMAL)
                .expect("measured normal write")
                .bytes(),
            [2, 6, 0, 1],
        );
        let mut current = state.to_vec();
        openscl4_models::SoundModeWrite::decode(&[0, 11, 1, 0])
            .expect("controls changed at the headset")
            .apply_to_state(&mut current)
            .expect("apply changed controls to the state");
        let refreshed = model
            .decode_state(&current)
            .expect("decode refreshed state");
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.2904.29A3954DEMO0000000"),
        );
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(now, inbound(model.state_command(), &state));

        let id = CommandId(1);
        let requested = SoundModeSetting::NORMAL;
        let refresh = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetSoundMode(requested),
                submitted_at: now,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command, body, .. } if command == model.state_command() && body.is_empty())
        );
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let write = machine.input(now, inbound(model.state_command(), &current));
        assert!(
            matches!(write, Effect::Request { command: SOUND_MODE_COMMAND, body, .. } if body == [2, 6, 1, 0])
        );
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let read_back = machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        assert!(
            matches!(read_back, Effect::Request { command, body, .. } if command == model.state_command() && body.is_empty())
        );
        assert_eq!(machine.view().connection, ConnectionState::Ready(refreshed));

        let waiting = machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        assert!(matches!(waiting, Effect::Receive(Some(_))));
        let retry = machine.input(now, inbound(model.state_command(), &current));
        assert!(matches!(retry, Effect::Receive(Some(deadline)) if deadline == READ_BACK_INTERVAL));
        let completed = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Err(CommandError::ModeMismatch {requested: expected, observed}))
                if completed_id == id && expected == requested && Some(observed) == original.sound_mode_setting()
        ));
    }

    #[test]
    fn rereads_until_the_written_mode_appears_without_sending_another_write() {
        let original = state_body(STATE);
        let model = ModelDriver::A3954;
        let requested = SoundModeSetting::NORMAL;
        let id = CommandId(1);
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.active = Some(ActiveWrite {
            id: Some(id),
            target: WriteTarget::SoundMode(requested),
            preset: None,
            confirmed_preset: None,
            model,
            stage: WriteStage::ReadBack {
                deadline: None,
                observed: None,
            },
            may_have_written: true,
            ack_received: false,
            expected_auto_power_off: None,
            expected_easy_chat: None,
            expected_ambient_noise_canceling: None,
            expected_managed_sound_mode: None,
            expected_ambient_transparency: None,
            expected_spatial_audio: None,
            requests: Vec::new(),
            next_request: 0,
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
            targeted_observed: None,
        });
        machine.input(Duration::ZERO, Input::RequestSent { receive_cutoff: 0 });
        let retry = machine.input(Duration::ZERO, inbound(model.state_command(), &original));
        assert!(matches!(retry, Effect::Receive(Some(deadline)) if deadline == READ_BACK_INTERVAL));

        let request = machine.input(READ_BACK_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(request, Effect::Request { command, body, deadline }
                if command == model.state_command() && body.is_empty() && deadline == REPLY_TIMEOUT)
        );
        machine.input(READ_BACK_INTERVAL, Input::RequestSent { receive_cutoff: 0 });
        let mut changed = original.to_vec();
        model
            .decode_state(&original)
            .expect("baseline state")
            .sound_mode_write(requested)
            .expect("valid write")
            .apply_to_state(&mut changed)
            .expect("write has appeared");
        let completed = machine.input(READ_BACK_INTERVAL, inbound(model.state_command(), &changed));
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id && state.sound_mode_setting() == Some(requested)
        ));
    }

    /// The A3954 fixture with multipoint disabled, so a confirmed state does
    /// not start the legacy peer-list read. Tests that do not exercise the peer
    /// list use it.
    fn state_without_peers() -> Vec<u8> {
        let mut body = state_body(STATE).to_vec();
        body[openscl4_models::A3954_DUAL_CONNECTIONS] = 0;
        body
    }

    /// The captured A3062 peer page, as the session receives it after a state
    /// that enables multipoint.
    fn a3062_peers_body() -> bytes::Bytes {
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(A3062_PEERS);
        let frame = decoder
            .next_frame()
            .expect("valid A3062 peer frame")
            .expect("complete A3062 peer frame");
        assert_eq!(frame.command, DUAL_CONNECTIONS_PEERS_COMMAND);
        frame.body
    }

    fn state_body(fixture: &[u8]) -> bytes::Bytes {
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid state frame")
            .expect("complete state frame");
        assert_eq!(frame.command, STATE_COMMAND);
        assert_eq!(frame.direction, Direction::Inbound);
        frame.body
    }

    /// The A3116 state body from the checksum-less pilot fixture.
    fn a3116_state_body() -> Vec<u8> {
        let mut decoder = openscl4_protocol::FrameDecoder::new(ChecksumKind::None);
        decoder.push(A3116_STATE);
        let frame = decoder
            .next_frame()
            .expect("valid A3116 state frame")
            .expect("complete A3116 state frame");
        assert_eq!(frame.command, STATE_COMMAND);
        frame.body.to_vec()
    }

    #[test]
    fn a3062_write_preserves_fresh_controls_and_waits_for_observed_mode() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        // The measured state enables multipoint, so the peer list is read
        // before the connection is confirmed.
        machine.input(now, sent());
        machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );

        let id = CommandId(1);
        let refresh = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetAmbientSoundMode(SoundMode::Transparency),
                submitted_at: now,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(now, sent());

        // The two captures of normal mode have different ANC and transparency controls.
        let normal = state_body(A3062_NORMAL);
        let Effect::Request { command, body, .. } =
            machine.input(now, inbound(STATE_COMMAND, &normal))
        else {
            panic!("expected a transparency write after refreshing the state");
        };
        let wire = encode_frame(Direction::Outbound, command, &body).expect("encode mode write");
        assert_eq!(wire.as_ref(), A3062_TRANSPARENCY_WRITE);
        machine.input(now, sent());

        let read_back = machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        assert!(
            matches!(read_back, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(now, sent());
        let waiting = machine.input(now, inbound(STATE_COMMAND, &normal));
        assert!(matches!(waiting, Effect::Receive(Some(at)) if at == READ_BACK_INTERVAL));

        let retry = machine.input(READ_BACK_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(retry, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(READ_BACK_INTERVAL, sent());
        let completed = machine.input(
            READ_BACK_INTERVAL,
            inbound(STATE_COMMAND, &state_body(A3062_TRANSPARENCY)),
        );
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id && state.sound_mode == Some(SoundMode::Transparency)
        ));
    }

    #[test]
    fn a3062_state_probe_rejects_positioned_writes_without_another_request() {
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(A3062_STATE);
        let frame = decoder
            .next_frame()
            .expect("valid state frame")
            .expect("complete state frame");
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let probe = machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(now, Input::RequestSent { receive_cutoff: 1 });
        machine.input(
            now,
            Input::Frame {
                frame,
                first_read: 2,
            },
        );
        // The state enables multipoint; the peer read follows it.
        machine.input(now, Input::RequestSent { receive_cutoff: 2 });
        machine.input(
            now,
            inbound_at(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body(), 3),
        );

        let ConnectionState::Ready(snapshot) = machine.view().connection else {
            panic!("expected confirmed A3062 state");
        };
        assert_eq!(snapshot.model, ModelDriver::A3062);
        assert_eq!(snapshot.sound_mode_setting(), None);
        let id = CommandId(1);
        let rejected = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetSoundMode(SoundModeSetting::NOISE_CANCELING),
                submitted_at: now,
            }),
        );
        assert!(matches!(
            rejected,
            Effect::Complete(completed, Err(CommandError::RejectedBeforeWrite(ModelError::InvalidSoundModeWrite)))
                if completed == id
        ));
        assert_eq!(machine.view().connection, ConnectionState::Ready(snapshot));
    }

    /// The captured A3062 peer list split into its two records: the page
    /// container is rebuilt around each record of the measured capture.
    fn a3062_peer_pages() -> (bytes::Bytes, bytes::Bytes) {
        let body = a3062_peers_body();
        assert_eq!(body.len(), 82);
        let mut first = vec![2, 1];
        first.extend_from_slice(&body[2..42]);
        let mut second = vec![2, 2];
        second.extend_from_slice(&body[42..82]);
        (first.into(), second.into())
    }

    /// A machine that answered the measured A3062 identity and state with
    /// multipoint enabled and is now waiting for the peer list pages.
    fn machine_awaiting_a3062_peers() -> SessionMachine {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        machine.input(now, sent());
        machine
    }

    /// The published connection flags of the captured A3062 peers.
    fn captured_a3062_flags() -> [bool; 2] {
        [true, false]
    }

    /// The published connection flags of a view's peer list.
    fn published_flags(view: &SessionView) -> Option<Vec<bool>> {
        view.peers
            .as_ref()
            .map(|peers| peers.iter().map(|peer| peer.connected).collect())
    }

    #[test]
    fn a3062_peer_list_is_confirmed_only_after_every_page_in_any_order() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();

        let waiting = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &second),
        );
        assert!(
            matches!(waiting, Effect::Receive(Some(_))),
            "the last page must not confirm a list without the first page"
        );
        assert!(
            !matches!(machine.view().connection, ConnectionState::Ready(_)),
            "the connection is not confirmed before the complete list"
        );

        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(
            published_flags(&machine.view()).as_deref(),
            Some(&captured_a3062_flags()[..])
        );
        let debug = format!("{:?}", machine.view().peers);
        assert_eq!(
            debug,
            "Some([DualConnectionsPeer { id: <redacted-peer-id>, connected: true }, DualConnectionsPeer { id: <redacted-peer-id>, connected: false }])"
        );
        assert!(!debug.contains("Desktop"));
        assert!(!debug.contains("Phone model"));
        // The opaque identities are distinct, so a command can address one
        // captured peer and never the other.
        let peers = machine.view().peers.expect("the confirmed list");
        assert_ne!(peers[0].id, peers[1].id);
    }

    #[test]
    fn a3062_peer_page_duplicate_does_not_extend_the_read_deadline() {
        let (first, _second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();
        let waiting = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );
        let Effect::Receive(Some(first_deadline)) = waiting else {
            panic!("the first page must wait for the remaining page");
        };

        let duplicate = machine.input(
            Duration::from_millis(500),
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );
        assert!(
            matches!(duplicate, Effect::Receive(Some(at)) if at == first_deadline),
            "a duplicate page must not push the shared peer-list deadline"
        );
        // The startup read is part of the synchronization: an unreadable list
        // leaves the connection confirmed without peers instead of blocking it.
        let stopped = machine.input(first_deadline, Input::TimerElapsed);
        assert!(!matches!(stopped, Effect::Stop));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(machine.view().peers, None);
    }

    #[test]
    fn an_incomplete_peer_list_times_out_at_the_shared_deadline() {
        let (_first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();
        let waiting = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &second),
        );
        let Effect::Receive(Some(deadline)) = waiting else {
            panic!("an incomplete list must wait for its remaining page");
        };

        let stopped = machine.input(deadline, Input::TimerElapsed);
        assert!(!matches!(stopped, Effect::Stop));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(machine.view().peers, None);
    }

    #[test]
    fn a_peer_page_with_a_different_page_count_does_not_complete_the_list() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();
        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );

        // The second response advertises a different number of pages than the
        // first one, so it cannot complete the captured two-page list.
        let mut inconsistent = second.to_vec();
        inconsistent[0] = 3;
        inconsistent[1] = 3;
        let waiting = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &inconsistent),
        );
        assert!(
            matches!(waiting, Effect::Receive(Some(_))),
            "a page count mismatch must not confirm the list"
        );
        assert!(!matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));

        // The consistent page still completes the list.
        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &second),
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(
            published_flags(&machine.view()).as_deref(),
            Some(&captured_a3062_flags()[..])
        );
    }

    #[test]
    fn an_invalid_peer_page_index_neither_completes_nor_blocks_the_list() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();

        let mut invalid = first.to_vec();
        invalid[1] = 3;
        let ignored = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &invalid),
        );
        assert!(matches!(ignored, Effect::Receive(Some(_))));

        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &first),
        );
        machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &second),
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(
            published_flags(&machine.view()).as_deref(),
            Some(&captured_a3062_flags()[..])
        );
    }

    #[test]
    fn a3949_state_probe_enables_reading_and_rejects_sound_mode_writes() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3949_STATE)));

        let ConnectionState::Ready(state) = machine.view().connection else {
            panic!("expected confirmed A3949 state");
        };
        assert_eq!(state.model, ModelDriver::A3949);
        assert_eq!(state.sound_mode, None);

        for (id, command) in [
            (
                CommandId(1),
                SessionCommand::SetSoundMode(SoundModeSetting::NORMAL),
            ),
            (
                CommandId(2),
                SessionCommand::SetAmbientSoundMode(SoundMode::Normal),
            ),
        ] {
            let effect = machine.input(
                now,
                Input::Command(QueuedCommand {
                    id,
                    command,
                    submitted_at: now,
                }),
            );
            assert!(matches!(
                effect,
                Effect::Complete(completed, Err(CommandError::RejectedBeforeWrite(ModelError::InvalidSoundModeWrite)))
                    if completed == id
            ));
        }
        assert_eq!(machine.view().connection, ConnectionState::Ready(state));
    }

    #[test]
    fn reset_buttons_needs_the_device_acknowledgement_to_be_accepted() {
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let id = CommandId(1);
        let reset = SessionCommand::ResetButtons;

        // The acknowledgement deadline expires.
        let mut machine = ready_a3949();
        let refresh = machine.input(
            Duration::ZERO,
            Input::Command(QueuedCommand {
                id,
                command: reset,
                submitted_at: Duration::ZERO,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        let write = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &state_body(A3949_STATE)),
        );
        assert!(
            matches!(write, Effect::Request { command, body, .. } if command == BUTTON_RESET_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        // A reset without a readable value is decided only by the matching
        // acknowledgement: a missed one completes as unconfirmed without a
        // fallback read-back.
        let unconfirmed = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(
            unconfirmed,
            Effect::Complete(completed, Err(CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))))
                if completed == id
        ));

        // A matching acknowledgement confirms the action and the following
        // state read publishes the fresh snapshot.
        let mut machine = ready_a3949();
        let refresh = machine.input(
            Duration::ZERO,
            Input::Command(QueuedCommand {
                id,
                command: reset,
                submitted_at: Duration::ZERO,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        let write = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &state_body(A3949_STATE)),
        );
        assert!(
            matches!(write, Effect::Request { command, body, .. } if command == BUTTON_RESET_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        let read_back = machine.input(Duration::ZERO, inbound(BUTTON_RESET_COMMAND, &[]));
        assert!(
            matches!(read_back, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(Duration::ZERO, sent());
        let accepted = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &state_body(A3949_STATE)),
        );
        assert!(matches!(
            accepted,
            Effect::Complete(completed, Ok(CommandOutcome::Accepted(state)))
                if completed == id && state.model == ModelDriver::A3949
        ));
    }

    fn ready_a3949() -> SessionMachine {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3949_STATE)));
        machine
    }

    #[test]
    fn a3028_malformed_sound_mode_read_back_keeps_the_confirmed_state_and_deadline() {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, A3028_STATE));
        let confirmed = machine.view().connection;
        assert!(matches!(confirmed, ConnectionState::Ready(_)));

        let id = CommandId(1);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetAmbientSoundMode(SoundMode::NoiseCanceling),
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        let read_current_deadline = now + REPLY_TIMEOUT;

        let mut malformed_anc = A3028_STATE.to_vec();
        malformed_anc[36] = 0xff;
        let unusable_current = machine.input(
            now + Duration::from_millis(500),
            inbound(STATE_COMMAND, &malformed_anc),
        );
        assert!(
            matches!(unusable_current, Effect::Receive(Some(at)) if at == read_current_deadline)
        );
        assert_eq!(machine.view().connection, confirmed);

        let write = machine.input(
            now + Duration::from_millis(600),
            inbound(STATE_COMMAND, A3028_STATE),
        );
        assert!(matches!(
            write,
            Effect::Request { command: SOUND_MODE_COMMAND, ref body, .. }
                if body.as_slice() == [0x00, 0x00, 0x01, 0x00]
        ));
        machine.input(now + Duration::from_millis(600), sent());

        let ack = machine.input(
            now + Duration::from_millis(700),
            inbound(SOUND_MODE_COMMAND, &[]),
        );
        assert!(matches!(
            ack,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(now + Duration::from_millis(700), sent());
        let read_back_deadline = now + Duration::from_millis(700) + REPLY_TIMEOUT;

        let mut malformed_transparency = A3028_STATE.to_vec();
        malformed_transparency[37] = 0x02;
        let unusable_read_back = machine.input(
            now + Duration::from_millis(800),
            inbound(STATE_COMMAND, &malformed_transparency),
        );
        assert!(matches!(
            unusable_read_back,
            Effect::Receive(Some(at)) if at == read_back_deadline
        ));
        assert_eq!(machine.view().connection, confirmed);

        let mut anc = A3028_STATE.to_vec();
        anc[35] = 0x00;
        let completed = machine.input(
            now + Duration::from_millis(900),
            inbound(STATE_COMMAND, &anc),
        );
        assert!(matches!(
            completed,
            Effect::Complete(completed, Ok(CommandOutcome::Applied(state)))
                if completed == id && state.sound_mode == Some(SoundMode::NoiseCanceling)
        ));
    }

    #[test]
    fn a_cancelled_send_marks_only_the_attempted_write_as_unconfirmed() {
        let attempted = CommandId(1);
        let queued = CommandId(2);
        for send_started in [false, true] {
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.active = Some(ActiveWrite {
                id: Some(attempted),
                target: WriteTarget::SoundMode(SoundModeSetting::NORMAL),
                preset: None,
                confirmed_preset: None,
                model: ModelDriver::A3954,
                stage: WriteStage::Ack,
                may_have_written: false,
                ack_received: false,
                expected_auto_power_off: None,
                expected_easy_chat: None,
                expected_ambient_noise_canceling: None,
                expected_managed_sound_mode: None,
                expected_ambient_transparency: None,
                expected_spatial_audio: None,
                requests: Vec::new(),
                next_request: 0,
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
                targeted_observed: None,
            });
            let effect = machine.input(
                Duration::ZERO,
                Input::RequestFailed {
                    error: SessionError::Closed,
                    send_started,
                },
            );

            assert!(matches!(effect, Effect::Stop));
            let expected = if send_started {
                CommandError::Unconfirmed(SessionError::Closed)
            } else {
                CommandError::Session(SessionError::Closed)
            };
            assert_eq!(machine.terminal_command_error(attempted), expected);
            assert_eq!(
                machine.terminal_command_error(queued),
                CommandError::Session(SessionError::Closed)
            );
        }
    }

    #[test]
    fn closing_reports_only_the_forget_that_reached_the_transport_as_unconfirmed() {
        let id = CommandId(1);
        for sent in [false, true] {
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.peer_action = Some(PeerAction {
                id,
                kind: PeerActionKind::Forget {
                    position: 0,
                    expected: Vec::new(),
                },
                peer: synthetic_peer_id(),
                sent,
                deadline: Duration::from_secs(4),
            });
            let effect = machine.input(Duration::ZERO, Input::Close);
            assert!(matches!(effect, Effect::Stop));
            let expected = if sent {
                CommandError::Unconfirmed(SessionError::Closed)
            } else {
                CommandError::Session(SessionError::Closed)
            };
            assert_eq!(machine.terminal_command_error(id), expected);
        }
    }

    #[test]
    fn a_terminal_transport_failure_keeps_only_the_sent_forget_unconfirmed() {
        let id = CommandId(1);
        let failure = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Io,
        };
        for sent in [false, true] {
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.peer_action = Some(PeerAction {
                id,
                kind: PeerActionKind::Forget {
                    position: 0,
                    expected: Vec::new(),
                },
                peer: synthetic_peer_id(),
                sent,
                deadline: Duration::from_secs(4),
            });
            let effect = machine.input(Duration::ZERO, Input::Failed(failure));
            assert!(matches!(effect, Effect::Stop));
            assert_eq!(machine.view().connection, ConnectionState::Failed(failure));
            // The removal may have applied when the frame reached the
            // transport, so the terminal failure must keep that uncertainty
            // instead of replacing it with the session error. A forget that
            // never left the session is an ordinary error.
            let expected = if sent {
                CommandError::Unconfirmed(failure)
            } else {
                CommandError::Session(failure)
            };
            assert_eq!(machine.terminal_command_error(id), expected);
        }
    }

    #[test]
    fn a_terminal_transport_failure_keeps_the_forget_verification_unconfirmed() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let id = CommandId(1);
        let peer = machine.view().peers.as_ref().expect("confirmed peer list")[1].id;
        let request = machine.input(
            Duration::ZERO,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ForgetPeer { id: peer },
                submitted_at: Duration::ZERO,
            }),
        );
        assert!(matches!(
            request,
            Effect::Request { command, .. } if command == DUAL_CONNECTIONS_FORGET_COMMAND
        ));
        machine.input(Duration::ZERO, Input::RequestSent { receive_cutoff: 0 });
        // The acknowledgement starts the list read that confirms the removal.
        let read = machine.input(
            Duration::ZERO,
            inbound(DUAL_CONNECTIONS_FORGET_COMMAND, &[]),
        );
        assert!(matches!(
            read,
            Effect::Request { command, .. } if command == DUAL_CONNECTIONS_PEERS_COMMAND
        ));
        machine.input(Duration::ZERO, Input::RequestSent { receive_cutoff: 0 });

        // The removal may have applied and the confirming read never finished,
        // so the terminal failure has to keep the verification's uncertainty.
        let failure = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Io,
        };
        assert!(matches!(
            machine.input(Duration::ZERO, Input::Failed(failure)),
            Effect::Stop
        ));
        assert_eq!(
            machine.terminal_command_error(id),
            CommandError::Unconfirmed(failure)
        );
    }

    fn ready_a3062(reconnect_policy: ReconnectPolicy) -> SessionMachine {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut machine = SessionMachine::new(reconnect_policy);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        // The measured state enables multipoint, so the peer list is read
        // before the connection is confirmed.
        machine.input(now, sent());
        machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );
        machine
    }

    #[test]
    fn a_peer_action_never_reissues_an_unfinished_read() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let peer = machine.view().peers.expect("captured peer list")[1].id;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let now = Duration::ZERO;
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id: CommandId(1),
                command: SessionCommand::ConnectPeer { id: peer },
                submitted_at: now,
            }),
        );
        let pre_read = machine.input(now, sent());
        assert!(matches!(
            pre_read,
            Effect::Receive(Some(deadline)) if deadline == PEER_ACTION_CONFIRM_TIMEOUT
        ));
        machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );
        machine.input(now, sent());
        let confirmation = machine.input(now, sent());
        assert!(matches!(
            confirmation,
            Effect::Receive(Some(deadline)) if deadline == PEER_ACTION_CONFIRM_TIMEOUT
        ));
    }

    #[test]
    fn closing_during_peer_pre_read_reports_a_session_error() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let id = CommandId(1);
        let peer = machine.view().peers.expect("captured peer list")[1].id;
        let now = Duration::ZERO;
        let read = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ConnectPeer { id: peer },
                submitted_at: now,
            }),
        );
        assert!(matches!(
            read,
            Effect::Request {
                command: DUAL_CONNECTIONS_PEERS_COMMAND,
                ..
            }
        ));
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        machine.input(now, Input::Close);
        assert_eq!(
            machine.terminal_command_error(id),
            CommandError::Session(SessionError::Closed)
        );
    }

    #[test]
    fn the_first_confirmation_send_uses_the_remaining_overall_deadline() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let peer = machine.view().peers.expect("captured peer list")[1].id;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let now = Duration::ZERO;
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id: CommandId(1),
                command: SessionCommand::ConnectPeer { id: peer },
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        let write = machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );
        assert!(matches!(
            write,
            Effect::Request {
                command: DUAL_CONNECTIONS_CONNECT_COMMAND,
                ..
            }
        ));
        let verify = machine.input(Duration::from_millis(3900), sent());
        assert!(matches!(
            verify,
            Effect::Request { command: DUAL_CONNECTIONS_PEERS_COMMAND, deadline, .. }
                if deadline == PEER_ACTION_CONFIRM_TIMEOUT
        ));
    }

    #[test]
    fn a_peer_action_send_uses_the_remaining_overall_deadline() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let peer = machine.view().peers.expect("captured peer list")[1].id;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let now = Duration::ZERO;
        let read = machine.input(
            now,
            Input::Command(QueuedCommand {
                id: CommandId(1),
                command: SessionCommand::ConnectPeer { id: peer },
                submitted_at: now,
            }),
        );
        // The outstanding pre-read completes late, leaving less than the
        // standalone two-second send timeout in the action's budget.
        assert!(matches!(
            read,
            Effect::Request {
                command: DUAL_CONNECTIONS_PEERS_COMMAND,
                ..
            }
        ));
        machine.input(now, sent());
        let now = Duration::from_millis(2100);
        let connect = machine.input(
            now,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );
        assert!(matches!(
            connect,
            Effect::Request {
                command: DUAL_CONNECTIONS_CONNECT_COMMAND,
                deadline,
                ..
            } if deadline == PEER_ACTION_CONFIRM_TIMEOUT
        ));
    }

    /// An opaque identity outside every fixture list, for actions the test
    /// drives by hand.
    fn synthetic_peer_id() -> PeerId {
        openscl4_models::decode_dual_connections_page(&[
            1, 1, 0x28, 1, 0x02, 0x00, 0x00, 0x00, 0x00, 0x09,
        ])
        .expect("a synthetic page")
        .peers()[0]
            .id
    }

    fn a3062_state_with_ldac(enabled: bool) -> Vec<u8> {
        let mut body = state_body(A3062_STATE).to_vec();
        body[A3062_LDAC] = u8::from(enabled);
        body
    }

    /// Drives an accepted LDAC write to the dedicated `01 7F` confirmation and
    /// leaves the machine waiting for the state snapshot after it.
    fn ldac_write_awaiting_snapshot(machine: &mut SessionMachine, requested: bool) -> CommandId {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let id = CommandId(1);
        let refresh = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetLdac(requested),
                submitted_at: now,
            }),
        );
        assert!(
            matches!(refresh, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(now, sent());
        let write = machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        assert!(
            matches!(write, Effect::Request { command: LDAC_COMMAND, ref body, .. }
                if body.as_slice() == [u8::from(requested)]),
            "the LDAC write body must carry the requested flag"
        );
        machine.input(now, sent());
        // Sending the LDAC write immediately requests the dedicated flag read;
        // sending that request arms its reply deadline.
        machine.input(now, sent());
        let targeted = machine.input(now, inbound(LDAC_STATE_COMMAND, &[u8::from(requested)]));
        assert!(
            matches!(targeted, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty()),
            "a matching dedicated flag request must be followed by a snapshot read"
        );
        machine.input(now, sent());
        id
    }

    #[test]
    fn a3062_ldac_snapshot_must_agree_with_the_confirmed_flag() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        // The captured state reports LDAC disabled and the request enables it,
        // but the first snapshot contradicts the `01 7F` confirmation.
        let id = ldac_write_awaiting_snapshot(&mut machine, true);
        let waiting = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &a3062_state_with_ldac(false)),
        );
        assert!(
            matches!(waiting, Effect::Receive(Some(at)) if at == READ_BACK_INTERVAL),
            "a contradicting snapshot must not complete the LDAC write"
        );

        let retry = machine.input(READ_BACK_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(retry, Effect::Request { command: STATE_COMMAND, body, .. } if body.is_empty())
        );
        machine.input(READ_BACK_INTERVAL, Input::RequestSent { receive_cutoff: 0 });
        let completed = machine.input(
            READ_BACK_INTERVAL,
            inbound(STATE_COMMAND, &a3062_state_with_ldac(true)),
        );
        assert!(matches!(
            completed,
            Effect::Complete(completed, Ok(CommandOutcome::Applied(state)))
                if completed == id && state.settings.ldac == Some(true)
        ));
    }

    #[test]
    fn a3062_ldac_snapshot_that_never_agrees_is_unconfirmed() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let id = ldac_write_awaiting_snapshot(&mut machine, true);
        let waiting = machine.input(
            Duration::ZERO,
            inbound(STATE_COMMAND, &a3062_state_with_ldac(false)),
        );
        assert!(matches!(waiting, Effect::Receive(Some(at)) if at == READ_BACK_INTERVAL));

        let contradictory = a3062_state_with_ldac(false);
        let mut now = READ_BACK_INTERVAL;
        loop {
            match machine.input(now, Input::TimerElapsed) {
                Effect::Request {
                    command: STATE_COMMAND,
                    body,
                    ..
                } if body.is_empty() => {
                    machine.input(now, Input::RequestSent { receive_cutoff: 0 });
                    match machine.input(now, inbound(STATE_COMMAND, &contradictory)) {
                        Effect::Receive(Some(at)) => now = at,
                        _ => panic!("unexpected effect after a snapshot"),
                    }
                }
                Effect::Receive(Some(at)) => now = at,
                Effect::Complete(completed, Err(error)) => {
                    assert_eq!(completed, id);
                    assert_eq!(
                        error,
                        CommandError::Unconfirmed(SessionError::Timeout(IoStage::Receive))
                    );
                    break;
                }
                _ => panic!("unexpected effect while waiting for the LDAC deadline"),
            }
        }

        // The published snapshot is the device's actual value, not the request.
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(state) if state.settings.ldac == Some(false)
        ));
    }

    /// One band byte in the measured A3062 wire scale.
    fn band_wire(gain: i16) -> u8 {
        (gain + 120) as u8
    }

    fn live_before_command(setting: EqualizerSetting) -> Input {
        Input::EqLive {
            after_command: CommandId(0),
            setting,
        }
    }

    fn curve(preset_id: u16, first_band: i16) -> EqualizerSetting {
        EqualizerSetting {
            preset_id,
            volume_adjustments: [first_band, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        }
    }

    /// Writes the curve into the A3062 state layout: preset at 23, bands at 25.
    fn apply_curve(body: &mut [u8], setting: EqualizerSetting) {
        body[23..25].copy_from_slice(&setting.preset_id.to_le_bytes());
        body[25..35].copy_from_slice(&setting.volume_adjustments.map(band_wire));
    }

    fn a3062_state_with_eq(setting: EqualizerSetting) -> Vec<u8> {
        let mut body = state_body(A3062_STATE).to_vec();
        apply_curve(&mut body, setting);
        body
    }

    fn a3062_transparency_state() -> Vec<u8> {
        let mut body = state_body(A3062_STATE).to_vec();
        body[69] = 1; // Transparency on the A3062 sound-mode byte.
        body
    }

    #[test]
    fn live_eq_coalesces_rapid_values_into_one_write() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let first = curve(0xfefe, 60);
        let second = curve(0xfefe, -60);

        let wait = machine.input(Duration::ZERO, live_before_command(first));
        assert!(matches!(wait, Effect::Receive(Some(at)) if at == EQ_WRITE_INTERVAL));
        // A value inside the interval replaces the pending curve and keeps the deadline.
        let wait = machine.input(Duration::from_millis(20), live_before_command(second));
        assert!(matches!(wait, Effect::Receive(Some(at)) if at == EQ_WRITE_INTERVAL));

        let refresh = machine.input(EQ_WRITE_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(refresh, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(EQ_WRITE_INTERVAL, sent());
        // The write carries the latest curve, not the first one.
        let Effect::Request {
            command,
            body,
            deadline,
        } = machine.input(
            EQ_WRITE_INTERVAL,
            inbound(STATE_COMMAND, &state_body(A3062_STATE)),
        )
        else {
            panic!("expected a live-equalizer write after the refresh");
        };
        assert_eq!(command, EQUALIZER_COMMAND);
        assert_eq!(deadline, EQ_WRITE_INTERVAL + SEND_TIMEOUT);
        assert_eq!(&body[0..2], &0xfefe_u16.to_le_bytes());
        assert_eq!(body[4..14], second.volume_adjustments.map(band_wire));
        machine.input(EQ_WRITE_INTERVAL, sent());

        let read_back = machine.input(EQ_WRITE_INTERVAL, inbound(EQUALIZER_COMMAND, &[]));
        assert!(
            matches!(read_back, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(EQ_WRITE_INTERVAL, sent());
        // A live write publishes the confirmed state and completes no command.
        let idle = machine.input(
            EQ_WRITE_INTERVAL,
            inbound(STATE_COMMAND, &a3062_state_with_eq(second)),
        );
        assert!(matches!(idle, Effect::Receive(None)));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(state) if state.equalizer == Some(second)
        ));
    }

    #[test]
    fn preset_with_equalizer_supersedes_the_pending_live_value() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let preset_curve = curve(5, -30);
        machine.input(now, live_before_command(curve(0xfefe, 60)));

        let id = CommandId(1);
        let accepted = machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    sound_mode: None,
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: Some(preset_curve),
                }),
                submitted_at: now,
            }),
        );
        assert!(
            matches!(accepted, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(now, sent());

        // The ambient field writes first, from a fresh state read. The normal
        // capture carries the controls of the golden transparency write.
        let Effect::Request { command, body, .. } =
            machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_NORMAL)))
        else {
            panic!("expected the ambient-mode write");
        };
        assert_eq!(command, SOUND_MODE_COMMAND);
        let wire = encode_frame(Direction::Outbound, command, &body).expect("encode mode write");
        assert_eq!(wire.as_ref(), A3062_TRANSPARENCY_WRITE);
        machine.input(now, sent());
        machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        machine.input(now, sent());
        // The read-back confirms transparency; the preset continues with its curve.
        let next_field = machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
        assert!(
            matches!(next_field, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(now, sent());
        let Effect::Request { command, body, .. } =
            machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()))
        else {
            panic!("expected the preset's equalizer write");
        };
        assert_eq!(command, EQUALIZER_COMMAND);
        assert_eq!(&body[0..2], &5_u16.to_le_bytes());
        machine.input(now, sent());
        machine.input(now, inbound(EQUALIZER_COMMAND, &[]));
        machine.input(now, sent());
        let mut applied = a3062_transparency_state();
        apply_curve(&mut applied, preset_curve);
        let completed = machine.input(now, inbound(STATE_COMMAND, &applied));
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id
                    && state.sound_mode == Some(SoundMode::Transparency)
                    && state.equalizer == Some(preset_curve)
        ));
        // The superseded live value never writes.
        assert!(matches!(
            machine.input(now, Input::TimerElapsed),
            Effect::Receive(None)
        ));
    }

    #[test]
    fn preset_without_equalizer_keeps_the_pending_live_value() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let live = curve(0xfefe, -60);
        machine.input(now, live_before_command(live));

        let id = CommandId(1);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    sound_mode: None,
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: None,
                }),
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        let write = machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        assert!(matches!(
            write,
            Effect::Request {
                command: SOUND_MODE_COMMAND,
                ..
            }
        ));
        machine.input(now, sent());
        machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        machine.input(now, sent());
        let completed = machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id && state.sound_mode == Some(SoundMode::Transparency)
        ));
        // The deferred live value keeps its interval and writes after the preset.
        let wait = machine.input(now, Input::TimerElapsed);
        assert!(matches!(wait, Effect::Receive(Some(at)) if at == EQ_WRITE_INTERVAL));
        let live_write = machine.input(EQ_WRITE_INTERVAL, Input::TimerElapsed);
        assert!(
            matches!(live_write, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
    }

    #[test]
    fn a_lost_connection_clears_the_pending_live_value() {
        let mut machine = ready_a3062(ReconnectPolicy::Internal);
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        machine.input(Duration::ZERO, live_before_command(curve(0xfefe, 60)));

        let reason = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        assert!(matches!(
            machine.input(Duration::ZERO, Input::Failed(reason)),
            Effect::Release { .. }
        ));
        machine.input(Duration::ZERO, Input::Released);
        assert!(matches!(
            machine.input(RETRY_INTERVAL, Input::RetryElapsed),
            Effect::Open { .. }
        ));
        machine.input(RETRY_INTERVAL, Input::Opened);
        machine.input(RETRY_INTERVAL, sent());
        machine.input(RETRY_INTERVAL, inbound(IDENTITY_COMMAND, &[]));
        machine.input(RETRY_INTERVAL, sent());
        machine.input(
            RETRY_INTERVAL,
            inbound(STATE_COMMAND, &state_body(A3062_STATE)),
        );
        machine.input(RETRY_INTERVAL, sent());
        machine.input(
            RETRY_INTERVAL,
            inbound(DUAL_CONNECTIONS_PEERS_COMMAND, &a3062_peers_body()),
        );

        // The deferred curve was cleared with the connection.
        let idle = machine.input(RETRY_INTERVAL, Input::TimerElapsed);
        assert!(matches!(idle, Effect::Receive(None)));
    }

    #[test]
    fn a_failed_preset_field_keeps_the_confirmed_fields() {
        let mut machine = ready_a3062(ReconnectPolicy::External);
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let preset_curve = curve(0xfefe, -60);
        let id = CommandId(1);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::ApplyQuickPreset(QuickPresetValues {
                    sound_mode: None,
                    ambient_sound_mode: Some(SoundMode::Transparency),
                    equalizer: Some(preset_curve),
                }),
                submitted_at: now,
            }),
        );
        // The ambient field confirms first.
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        machine.input(now, sent());
        machine.input(now, inbound(SOUND_MODE_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));

        // The equalizer field writes, but the read-back never shows the curve.
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
        machine.input(now, sent());

        // The unanswered write ACK and the repeated read-backs each wait their
        // turn on the virtual clock; the state never carries the preset's curve.
        let mut now = REPLY_TIMEOUT;
        loop {
            match machine.input(now, Input::TimerElapsed) {
                Effect::Request { command, body, .. }
                    if command == STATE_COMMAND && body.is_empty() =>
                {
                    machine.input(now, sent());
                    machine.input(now, inbound(STATE_COMMAND, &a3062_transparency_state()));
                }
                Effect::Receive(Some(deadline)) => {
                    now = deadline;
                    continue;
                }
                Effect::Complete(
                    completed_id,
                    Err(CommandError::PresetMismatch {
                        field:
                            PresetFieldMismatch::Equalizer {
                                requested,
                                observed,
                            },
                        confirmed,
                    }),
                ) => {
                    assert_eq!(completed_id, id);
                    assert_eq!(requested, preset_curve);
                    // The fixture reports the Soundcore Signature curve.
                    assert_eq!(
                        observed,
                        Some(EqualizerSetting {
                            preset_id: 0,
                            volume_adjustments: [0, 0, 0, 0, 0, 0, 0, 0, 0, -120],
                        })
                    );
                    // The sound-mode field confirmed before the failure stays applied.
                    assert_eq!(confirmed.sound_mode, Some(SoundMode::Transparency));
                    break;
                }
                _ => panic!("unexpected effect while waiting for the preset deadline"),
            }
            now += READ_BACK_INTERVAL;
        }
    }

    #[test]
    fn unknown_identity_and_state_publish_a_read_only_view() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let probe = machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.3004.309999UNKNOWN00000"),
        );
        assert!(
            matches!(probe, Effect::Receive(None)),
            "an explicit unknown identity must not probe the state"
        );

        assert_eq!(
            machine.view().connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: None,
                reason: UnidentifiedReason::UnknownIdentity,
            })
        );

        // A valid A3062 state pushed without a request cannot select a driver.
        let view = machine.view();
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        assert_eq!(machine.view(), view);

        let view = machine.view();
        assert!(
            machine
                .input_from(view.generation.wrapping_sub(1), now, Input::TimerElapsed)
                .is_none()
        );
        assert_eq!(machine.view(), view);
    }

    #[test]
    fn an_identity_timeout_then_a_fresh_unrecognized_state_publishes_read_only() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let probe = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        assert_eq!(
            machine.view().connection,
            ConnectionState::ProbingState(SessionError::Timeout(IoStage::Receive))
        );
        machine.input(REPLY_TIMEOUT, Input::RequestSent { receive_cutoff: 1 });

        machine.input(
            REPLY_TIMEOUT,
            inbound_at(STATE_COMMAND, &state_body(STATE), 2),
        );
        assert_eq!(
            machine.view().connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: None,
                reason: UnidentifiedReason::UnknownIdentity,
            })
        );
    }

    #[test]
    fn an_identity_and_both_framing_state_timeouts_still_fail() {
        let now = Duration::ZERO;
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let probe = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(REPLY_TIMEOUT, Input::RequestSent { receive_cutoff: 1 });

        assert!(matches!(
            machine.input(REPLY_TIMEOUT + REPLY_TIMEOUT, Input::TimerElapsed),
            Effect::Release { .. }
        ));
        let now = REPLY_TIMEOUT + REPLY_TIMEOUT;
        machine.input(now, Input::Released);
        let now = now + RETRY_INTERVAL;
        assert!(matches!(
            machine.input(now, Input::RetryElapsed),
            Effect::Open {
                checksum_kind: ChecksumKind::None,
                ..
            }
        ));
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let stopped = machine.input(now + REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(stopped, Effect::Stop));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Failed(SessionError::Timeout(IoStage::Receive))
        );
    }

    #[test]
    fn alternate_framing_state_probe_syncs_the_a3116_voice_prompt() {
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(Duration::ZERO, Input::Opened);
        machine.input(Duration::ZERO, Input::RequestSent { receive_cutoff: 0 });
        machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        machine.input(REPLY_TIMEOUT, Input::RequestSent { receive_cutoff: 1 });
        let now = REPLY_TIMEOUT + REPLY_TIMEOUT;
        machine.input(now, Input::TimerElapsed);
        machine.input(now, Input::Released);
        let now = now + RETRY_INTERVAL;
        machine.input(now, Input::RetryElapsed);
        let probe = machine.input(now, Input::Opened);
        assert!(matches!(
            probe,
            Effect::Request {
                command: STATE_COMMAND,
                ..
            }
        ));
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });

        let state_body = a3116_state_body();
        let state_read = machine.input(now, inbound(STATE_COMMAND, &state_body));
        assert!(matches!(
            state_read,
            Effect::Request {
                command: [0x01, 0x10],
                ..
            }
        ));
        assert_eq!(
            machine.view().connection,
            ConnectionState::SyncingState(ModelDriver::A3116)
        );
        machine.input(now, Input::RequestSent { receive_cutoff: 0 });
        let synced = machine.input(now, inbound([0x01, 0x10], &[1]));
        assert!(matches!(synced, Effect::Receive(None)));
        let ConnectionState::Ready(state) = machine.view().connection else {
            panic!("expected a confirmed A3116 state");
        };
        assert_eq!(state.model, ModelDriver::A3116);
        assert_eq!(state.voice_prompt, Some(true));
        assert_eq!(machine.checksum_kind, ChecksumKind::None);
    }

    #[test]
    fn a3954_state_with_a_contradictory_serial_is_read_only() {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut body = state_body(STATE).to_vec();
        body[16..32].copy_from_slice(b"3949TEST00000000");
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.2904.29A3954DEMO0000000"),
        );
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &body));

        assert_eq!(
            machine.view().connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3954),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
    }

    #[test]
    fn a_prefix_valid_unconfirmed_state_layout_is_read_only_for_every_driver() {
        for (model, fixture, identity) in [
            (ModelDriver::A3062, A3062_STATE, b"".as_slice()),
            (ModelDriver::A3949, A3949_STATE, b"".as_slice()),
            (
                ModelDriver::A3954,
                STATE,
                b"04.2904.29A3954DEMO0000000".as_slice(),
            ),
        ] {
            let now = Duration::ZERO;
            let sent = || Input::RequestSent { receive_cutoff: 0 };
            let mut body = state_body(fixture).to_vec();
            body.push(0);
            let mut machine = SessionMachine::new(ReconnectPolicy::External);
            machine.input(now, Input::Opened);
            machine.input(now, sent());
            machine.input(now, inbound(IDENTITY_COMMAND, identity));
            machine.input(now, sent());
            machine.input(now, inbound(model.state_command(), &body));

            assert_eq!(
                machine.view().connection,
                ConnectionState::Unidentified(UnidentifiedState {
                    model: Some(model),
                    reason: UnidentifiedReason::IncompatibleState,
                }),
                "unconfirmed layout accepted for {}",
                model.code()
            );
        }
    }

    #[test]
    fn a_state_buffered_before_its_request_cannot_confirm_the_initial_sync() {
        let now = Duration::ZERO;
        let identity = b"04.2904.29A3954DEMO0000000";
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, Input::RequestSent { receive_cutoff: 1 });

        let stale_identity = machine.input(now, inbound_at(IDENTITY_COMMAND, identity, 1));
        assert!(matches!(stale_identity, Effect::Receive(Some(_))));
        assert_eq!(machine.view().connection, ConnectionState::ProbingIdentity);

        machine.input(now, inbound_at(IDENTITY_COMMAND, identity, 2));
        machine.input(now, Input::RequestSent { receive_cutoff: 3 });

        let stale_state = machine.input(now, inbound_at(STATE_COMMAND, &state_body(STATE), 3));
        assert!(matches!(stale_state, Effect::Receive(Some(_))));
        assert_eq!(
            machine.view().connection,
            ConnectionState::SyncingState(ModelDriver::A3954)
        );

        machine.input(now, inbound_at(STATE_COMMAND, &state_body(STATE)[..50], 4));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3954),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
    }

    #[test]
    fn a_reconnect_with_an_incompatible_state_becomes_read_only_and_keeps_the_snapshot() {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let identity = b"04.2904.29A3954DEMO0000000";
        let mut machine = SessionMachine::new(ReconnectPolicy::Internal);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, identity));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_without_peers()));
        let ConnectionState::Ready(confirmed) = machine.view().connection else {
            panic!("expected a confirmed state");
        };

        let reason = SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        };
        assert!(matches!(
            machine.input(now, Input::Failed(reason)),
            Effect::Release { .. }
        ));
        machine.input(now, Input::Released);
        machine.input(RETRY_INTERVAL, Input::RetryElapsed);
        machine.input(RETRY_INTERVAL, Input::Opened);
        machine.input(RETRY_INTERVAL, sent());
        machine.input(RETRY_INTERVAL, inbound(IDENTITY_COMMAND, identity));
        machine.input(RETRY_INTERVAL, sent());
        machine.input(
            RETRY_INTERVAL,
            inbound(STATE_COMMAND, &state_body(STATE)[..50]),
        );

        let view = machine.view();
        assert_eq!(
            view.connection,
            ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3954),
                reason: UnidentifiedReason::IncompatibleState,
            })
        );
        assert_eq!(view.last_confirmed, Some(confirmed));
    }

    #[test]
    fn an_active_write_ignores_foreign_and_matching_unusable_state_frames() {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let state = state_without_peers();
        let mut machine = SessionMachine::new(ReconnectPolicy::External);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.2904.29A3954DEMO0000000"),
        );
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state));
        let confirmed = machine.view().connection;

        let id = CommandId(1);
        machine.input(
            now,
            Input::Command(QueuedCommand {
                id,
                command: SessionCommand::SetSoundMode(SoundModeSetting::NORMAL),
                submitted_at: now,
            }),
        );
        machine.input(now, sent());
        let deadline = now + REPLY_TIMEOUT;

        let mut unconfirmed = state.to_vec();
        unconfirmed.push(0);
        // A matching state response with a prefix-valid but unconfirmed layout
        // does not change the confirmed state or the original deadline.
        let unusable = machine.input(
            now + Duration::from_millis(500),
            inbound(STATE_COMMAND, &unconfirmed),
        );
        assert!(matches!(unusable, Effect::Receive(Some(at)) if at == deadline));
        assert_eq!(machine.view().connection, confirmed);

        // A valid response starts the write.
        let write = machine.input(
            now + Duration::from_millis(600),
            inbound(STATE_COMMAND, &state),
        );
        assert!(matches!(
            write,
            Effect::Request {
                command: SOUND_MODE_COMMAND,
                ..
            }
        ));
        machine.input(now + Duration::from_millis(600), sent());
        let write_deadline = now + Duration::from_millis(600) + REPLY_TIMEOUT;

        // A correct frame with an unknown opcode is ignored and the deadline stays.
        let foreign = machine.input(
            now + Duration::from_millis(700),
            inbound([0x7f, 0x74], b"unknown-payload"),
        );
        assert!(matches!(foreign, Effect::Receive(Some(at)) if at == write_deadline));
        assert_eq!(machine.view().connection, confirmed);

        // A valid ACK starts the read-back for the same command.
        let read_back = machine.input(
            now + Duration::from_millis(700),
            inbound(SOUND_MODE_COMMAND, &[]),
        );
        assert!(
            matches!(read_back, Effect::Request { command, body, .. } if command == STATE_COMMAND && body.is_empty())
        );
        machine.input(now + Duration::from_millis(700), sent());
        let read_back_deadline = now + Duration::from_millis(700) + REPLY_TIMEOUT;

        // Foreign frames and a prefix-valid unconfirmed layout keep the confirmed
        // state and the original read-back deadline.
        let foreign = machine.input(
            now + Duration::from_millis(800),
            inbound([0x7f, 0x74], b"unknown-payload"),
        );
        assert!(matches!(foreign, Effect::Receive(Some(at)) if at == read_back_deadline));
        assert_eq!(machine.view().connection, confirmed);

        let ignored = machine.input(
            now + Duration::from_millis(900),
            inbound(STATE_COMMAND, &unconfirmed),
        );
        assert!(matches!(ignored, Effect::Receive(Some(at)) if at == read_back_deadline));
        assert_eq!(machine.view().connection, confirmed);

        // A fresh confirmed read-back completes exactly this command.
        let mut applied = state.to_vec();
        openscl4_models::SoundModeWrite::decode(&[2, 6, 0, 1])
            .expect("measured normal write")
            .apply_to_state(&mut applied)
            .expect("apply the write to the state");
        let completed = machine.input(
            now + Duration::from_millis(1000),
            inbound(STATE_COMMAND, &applied),
        );
        assert!(matches!(
            completed,
            Effect::Complete(completed_id, Ok(CommandOutcome::Applied(state)))
                if completed_id == id && state.sound_mode_setting() == Some(SoundModeSetting::NORMAL)
        ));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(state) if state.sound_mode_setting() == Some(SoundModeSetting::NORMAL)
        ));
    }

    fn inbound(command: [u8; 2], body: &[u8]) -> Input {
        inbound_at(command, body, 1)
    }

    fn inbound_at(command: [u8; 2], body: &[u8], first_read: u64) -> Input {
        Input::Frame {
            frame: Frame {
                direction: Direction::Inbound,
                command,
                body: bytes::Bytes::copy_from_slice(body),
            },
            first_read,
        }
    }
}
