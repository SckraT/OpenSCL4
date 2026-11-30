use std::{collections::VecDeque, time::Duration};

use openscl4_models::{
    AutoPowerOff, DUAL_CONNECTIONS_FORGET_COMMAND, DeviceState, DualConnectionsPage,
    DualConnectionsPeer, DualConnectionsPeers, EqualizerSetting, IDENTITY_COMMAND, LimitHighVolume,
    ModelDriver, ModelError, PEERS_COMMAND, STATE_COMMAND, registry,
};
use openscl4_protocol::{Direction, Frame};
use openscl4_transport::TransportError;

use crate::{
    CommandError, CommandId, CommandOutcome, CommandResult, IoStage, PresetFieldMismatch,
    QuickPresetValues, SessionCommand, SessionError, WriteTarget, command::Confirmation,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const SEND_TIMEOUT: Duration = Duration::from_secs(2);
const REPLY_TIMEOUT: Duration = Duration::from_millis(1500);
const READ_BACK_INTERVAL: Duration = Duration::from_millis(100);
const QUEUE_TIMEOUT: Duration = Duration::from_secs(5);
pub const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);
const RECOVERY_WINDOW: Duration = Duration::from_secs(30);
const RETRY_INTERVAL: Duration = Duration::from_millis(250);
/// The interval a live-equalizer value waits between writes, inside the
/// 50–80 ms window agreed with the Sans-IO session contract.
const EQ_WRITE_INTERVAL: Duration = Duration::from_millis(80);
/// The window in which the dedicated LDAC request confirms a flag write. The
/// legacy driver waits up to fifteen seconds for the switch to settle.
const TARGETED_CONFIRMATION_TIMEOUT: Duration = Duration::from_secs(15);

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
    /// The model is known and the initial state read is in progress.
    SyncingState(ModelDriver),
    /// A validated state response has been parsed for the current link.
    Ready(DeviceState),
    /// The identity or state format is not recognized, so only safe reads are available.
    Unidentified(UnidentifiedState),
    /// Recovery is in progress and the most recent confirmed snapshot is still available.
    Reconnecting {
        /// Snapshot from the last ready connection.
        last_confirmed: DeviceState,
        /// Why recovery started.
        reason: SessionError,
    },
    /// The link has been released.
    Closed,
    /// The session ended with a typed failure.
    Failed(SessionError),
}

impl ConnectionState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Closed | Self::Failed(_))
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
    /// The registered model's state did not match its measured format.
    IncompatibleState,
}

/// An immutable session snapshot.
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
    /// The remembered multipoint peers read for this connection, when the
    /// model reports them. Entries keep only their connection state, in device
    /// order; a peer's position in the list is its opaque identifier, and the
    /// addresses and names never leave the parser. The list is dropped when a
    /// confirmed state cannot have peers, and a confirmed multipoint toggle
    /// drops or re-reads it.
    pub peers: Option<Vec<DualConnectionsPeer>>,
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

pub enum Effect {
    Open {
        deadline: Duration,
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
    /// The dedicated flag request confirmed the target. A fresh state response
    /// must agree with it until this deadline.
    TargetedSnapshot {
        deadline: Duration,
        observed: Option<DeviceState>,
    },
    ReadBack {
        deadline: Option<Duration>,
        observed: Option<DeviceState>,
    },
    WaitForReadBack {
        deadline: Duration,
        observed: DeviceState,
    },
}

/// A peer-list read in progress.
///
/// The legacy driver reads the list when the confirmed state enables
/// multipoint and collects the fixed pages until every advertised page has
/// arrived. Pages may arrive in any order: each one is stored at its reported
/// position and the shared deadline of the read is never extended. Only a
/// complete set becomes the published list; an interrupted or malformed
/// sequence leaves the list unavailable.
struct PeerSync {
    /// The confirmed state published when the list is finished or abandoned.
    state: DeviceState,
    /// Page count reported by the first accepted page.
    total: Option<u8>,
    /// One slot per advertised page, in device order.
    pages: Vec<Option<DualConnectionsPage>>,
    /// What waits for the read's outcome.
    completion: PeerSyncCompletion,
}

/// Who waits for the outcome of a peer-list read.
enum PeerSyncCompletion {
    /// The read follows a confirmed state that enabled multipoint.
    Startup,
    /// A confirmed dual-connections write refreshes the list before reporting.
    Toggle(CommandId),
    /// A forget action verifies its removal by re-reading the list.
    Forget {
        /// The accepted forget command.
        id: CommandId,
        /// The zero-based position requested by the command.
        slot: usize,
        /// The list the removal would leave, with the remaining identifiers in
        /// device order.
        expected: DualConnectionsPeers,
    },
}

/// A peer command waiting for the device's response.
struct PeerAction {
    /// The accepted forget command.
    id: CommandId,
    /// The zero-based position requested by the command.
    slot: usize,
    /// The list the removal would leave, with the remaining identifiers in
    /// device order.
    expected: DualConnectionsPeers,
}

/// A deferred live-equalizer curve waiting for its write interval.
#[derive(Clone, Copy)]
struct PendingEq {
    after_command: CommandId,
    setting: EqualizerSetting,
    ready_at: Duration,
}

/// One in-flight device write: a discrete command, one field of a quick preset,
/// or a coalesced live-equalizer value.
#[derive(Clone, Copy)]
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
    /// The value a read-back must report, resolved from the fresh state.
    expected_auto_power_off: Option<AutoPowerOff>,
    /// The high-volume limiter value a read-back must report.
    expected_limit_high_volume: Option<LimitHighVolume>,
    /// The last flag value a targeted request reported.
    targeted_observed: Option<bool>,
}

impl ActiveWrite {
    fn interrupted_preset(self, error: SessionError) -> Option<CommandError> {
        Some(CommandError::PresetInterrupted {
            error,
            may_have_written: self.may_have_written,
            confirmed: self.confirmed_preset?,
        })
    }
}

#[derive(Clone, Copy)]
struct Recovery {
    deadline: Duration,
    last_confirmed: DeviceState,
    reason: SessionError,
}

/// The state transition logic has no runtime or transport access.
pub struct SessionMachine {
    view: SessionView,
    reconnect_policy: ReconnectPolicy,
    recovery: Option<Recovery>,
    reply_deadline: Option<Duration>,
    receive_cutoff: u64,
    active: Option<ActiveWrite>,
    pending_eq: Option<PendingEq>,
    last_eq_preset: CommandId,
    queue: VecDeque<QueuedCommand>,
    /// The peer list of the current confirmed connection, with the addresses a
    /// peer command addresses. Only its connection flags are published.
    peer_list: Option<DualConnectionsPeers>,
    /// Peer-list synchronization in progress after a confirmed state or toggle.
    peer_sync: Option<PeerSync>,
    /// A forget command whose device response is still awaited.
    peer_action: Option<PeerAction>,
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
            recovery: None,
            reply_deadline: None,
            receive_cutoff: 0,
            active: None,
            pending_eq: None,
            last_eq_preset: CommandId(0),
            queue: VecDeque::new(),
            peer_list: None,
            peer_sync: None,
            peer_action: None,
        }
    }

    pub fn view(&self) -> SessionView {
        let mut view = self.view.clone();
        if let Some(recovery) = self.recovery {
            view.connection = ConnectionState::Reconnecting {
                last_confirmed: recovery.last_confirmed,
                reason: recovery.reason,
            };
        }
        view
    }

    pub fn open(&mut self, now: Duration) -> Effect {
        self.view.generation += 1;
        self.peer_sync = None;
        self.peer_action = None;
        self.drop_peer_list();
        self.transition(ConnectionState::Connecting);
        self.limit_to_recovery(Effect::Open {
            deadline: now + CONNECT_TIMEOUT,
        })
    }

    /// Publishes the confirmed peer list with its connection flags only.
    fn publish_peer_list(&mut self, list: DualConnectionsPeers) {
        self.set_published_peers(Some(list.peers()));
        self.peer_list = Some(list);
    }

    /// Drops the peer list of the previous multipoint session.
    fn drop_peer_list(&mut self) {
        self.peer_list = None;
        self.set_published_peers(None);
    }

    fn set_published_peers(&mut self, peers: Option<Vec<DualConnectionsPeer>>) {
        if self.view.peers != peers {
            self.view.peers = peers;
            self.view.revision += 1;
        }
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
                self.transition(ConnectionState::ProbingIdentity);
                Effect::read(now, IDENTITY_COMMAND)
            }
            Input::Released => Effect::RetryAt(now + RETRY_INTERVAL),
            Input::RetryElapsed => self.open(now),
            Input::RequestSent { receive_cutoff } => {
                self.mark_write_attempt();
                self.receive_cutoff = receive_cutoff;
                if let Some(write) = self.active
                    && write.stage == WriteStage::Ack
                {
                    match write.target.confirmation() {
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
                if let Some(write) = self.active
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
                let timeout = now + REPLY_TIMEOUT;
                let deadline = match &mut self.active {
                    Some(ActiveWrite {
                        stage: WriteStage::ReadBack { deadline, .. },
                        ..
                    }) => *deadline.get_or_insert(timeout),
                    // The targeted confirmation window also caps the snapshot
                    // reads that resolve a contradicting state response.
                    Some(ActiveWrite {
                        stage:
                            WriteStage::TargetedSnapshot {
                                deadline: overall, ..
                            },
                        ..
                    }) => timeout.min(*overall),
                    _ => timeout,
                };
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
                    && command.command.validate(device.model).is_ok()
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
        self.limit_to_recovery(effect)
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
            && let ConnectionState::Ready(device) = self.view.connection
            && let Some(command) = self.queue.pop_front()
        {
            if let Err(error) = command.command.validate(device.model) {
                return Effect::Complete(command.id, Err(error.into()));
            }
            if let SessionCommand::ForgetPeer { slot } = command.command {
                return self.begin_forget(now, command.id, usize::from(slot));
            }
            let (target, preset) = match command.command {
                SessionCommand::SetSoundMode(setting) => (WriteTarget::SoundMode(setting), None),
                SessionCommand::SetAmbientSoundMode(mode) => (WriteTarget::AmbientMode(mode), None),
                SessionCommand::SetGamingMode(enabled) => (WriteTarget::GamingMode(enabled), None),
                SessionCommand::SetAutoPowerOff(setting) => {
                    (WriteTarget::AutoPowerOff(setting), None)
                }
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
                SessionCommand::SetDualConnections(enabled) => {
                    (WriteTarget::DualConnections(enabled), None)
                }
                SessionCommand::SetLdac(enabled) => (WriteTarget::Ldac(enabled), None),
                SessionCommand::SetLowBatteryPrompt(enabled) => {
                    (WriteTarget::LowBatteryPrompt(enabled), None)
                }
                SessionCommand::SetDolbyAudio(enabled) => (WriteTarget::DolbyAudio(enabled), None),
                SessionCommand::SetSideTone(enabled) => (WriteTarget::SideTone(enabled), None),
                SessionCommand::SetVoicePrompt(enabled) => {
                    (WriteTarget::VoicePrompt(enabled), None)
                }
                SessionCommand::ApplyQuickPreset(preset) => match preset.first_field() {
                    Some((target, rest)) => (target, Some(rest)),
                    None => {
                        // A preset with no enabled fields confirms the current state.
                        return Effect::Complete(command.id, Ok(CommandOutcome::Applied(device)));
                    }
                },
                // Peer actions are handled before the write pipeline and never
                // reach a state read-back.
                SessionCommand::ForgetPeer { .. }
                | SessionCommand::ConnectPeer { .. }
                | SessionCommand::DisconnectPeer { .. } => {
                    unreachable!("peer actions are handled before the write pipeline")
                }
            };
            self.active = Some(ActiveWrite {
                id: Some(command.id),
                target,
                preset,
                confirmed_preset: None,
                model: device.model,
                stage: WriteStage::ReadCurrent,
                may_have_written: false,
                expected_auto_power_off: None,
                expected_limit_high_volume: None,
                targeted_observed: None,
            });
            return Effect::read(now, device.model.state_command());
        }

        let next_deadline = self
            .reply_deadline
            .into_iter()
            .chain(self.queue.front().map(QueuedCommand::expires_at))
            .chain(
                (self.active.is_none() && self.peer_sync.is_none() && self.peer_action.is_none())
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
                    expected_auto_power_off: None,
                    expected_limit_high_volume: None,
                    targeted_observed: None,
                });
                return Effect::read(now, device.model.state_command());
            }
            return self.next_effect(now);
        }

        if let Some(write) = self.active {
            match write.stage {
                WriteStage::Ack => return self.read_back(now, write, None, None),
                WriteStage::TargetedRead {
                    deadline: Some(deadline),
                } => {
                    if now >= deadline {
                        return self.reject_targeted(write);
                    }
                    let Confirmation::Targeted(command) = write.target.confirmation() else {
                        return self.next_effect(now);
                    };
                    self.reply_deadline = None;
                    return self.limit_to_recovery(Effect::read(now, command));
                }
                WriteStage::TargetedSnapshot { deadline, observed } if now >= deadline => {
                    return self.reject_targeted_snapshot(now, write, observed);
                }
                WriteStage::TargetedSnapshot { .. } => {
                    self.reply_deadline = None;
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
            // The device did not answer the forget command. The response is
            // only an acknowledgement anyway, so the session re-reads the list
            // and confirms the removal from it instead.
            self.reply_deadline = None;
            if let ConnectionState::Ready(state) = self.view.connection {
                return self.begin_peer_sync(
                    now,
                    state,
                    PeerSyncCompletion::Forget {
                        id: action.id,
                        slot: action.slot,
                        expected: action.expected,
                    },
                );
            }
            return Effect::Complete(
                action.id,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                ))),
            );
        }
        if let Some(sync) = self.peer_sync.take() {
            return self.finish_peer_sync_timeout(now, sync);
        }
        match self.view.connection {
            ConnectionState::ProbingIdentity => {
                self.probe_state(now, SessionError::Timeout(IoStage::Receive))
            }
            ConnectionState::ProbingState(identity_error) => self.fail(now, identity_error),
            _ => self.fail(now, SessionError::Timeout(IoStage::Receive)),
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

        if let Some(write) = self.active {
            if first_read <= self.receive_cutoff {
                return self.next_effect(now);
            }
            return match write.stage {
                WriteStage::ReadCurrent if frame.command == write.model.state_command() => {
                    self.send_write(now, write, &frame.body)
                }
                WriteStage::Ack
                    if frame.command == write.target.command(write.model)
                        && frame.body.is_empty() =>
                {
                    self.read_back(now, write, None, None)
                }
                WriteStage::TargetedRead { .. }
                    if write.target.confirmation() == Confirmation::Targeted(frame.command) =>
                {
                    self.observe_targeted(now, write, &frame.body)
                }
                WriteStage::TargetedSnapshot { .. }
                    if frame.command == write.model.state_command() =>
                {
                    self.observe_targeted_snapshot(now, write, &frame.body)
                }
                WriteStage::ReadBack {
                    deadline: Some(deadline),
                    ..
                } if frame.command == write.model.state_command() => {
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

        match self.view.connection {
            ConnectionState::ProbingIdentity
                if frame.command == IDENTITY_COMMAND && first_read > self.receive_cutoff =>
            {
                match ModelDriver::identify(&frame.body) {
                    Ok(model) => {
                        self.transition(ConnectionState::SyncingState(model));
                        Effect::read(now, model.state_command())
                    }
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
            ConnectionState::ProbingState(_)
                if frame.command == STATE_COMMAND && first_read > self.receive_cutoff =>
            {
                match registry::identify_state(&frame.body) {
                    Ok(model) => self.confirm_state(now, model, &frame.body),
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
            ConnectionState::SyncingState(model)
                if frame.command == model.state_command() && first_read > self.receive_cutoff =>
            {
                self.confirm_state(now, model, &frame.body)
            }
            _ => self.next_effect(now),
        }
    }

    fn probe_state(&mut self, now: Duration, reason: SessionError) -> Effect {
        self.transition(ConnectionState::ProbingState(reason));
        Effect::read(now, STATE_COMMAND)
    }

    fn confirm_state(&mut self, now: Duration, model: ModelDriver, body: &[u8]) -> Effect {
        match model.decode_confirmed_state(body) {
            Some(state) => {
                self.recovery = None;
                if model.capabilities().dual_connections_peer_read
                    && state.settings.dual_connections == Some(true)
                {
                    // The legacy driver reads the peer list right after a state
                    // that enabled multipoint. Publication waits for the
                    // complete page set.
                    return self.begin_peer_sync(now, state, PeerSyncCompletion::Startup);
                }
                // A state that cannot have multipoint peers never keeps a list.
                self.drop_peer_list();
                self.transition(ConnectionState::Ready(state));
                self.next_effect(now)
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

    /// Starts a peer-list read for a confirmed state that enables multipoint.
    ///
    /// The previous list belongs to the multipoint session that just ended or
    /// started, so it is dropped instead of being published with the new state.
    fn begin_peer_sync(
        &mut self,
        now: Duration,
        state: DeviceState,
        completion: PeerSyncCompletion,
    ) -> Effect {
        self.drop_peer_list();
        self.peer_sync = Some(PeerSync {
            state,
            total: None,
            pages: Vec::new(),
            completion,
        });
        Effect::read(now, PEERS_COMMAND)
    }

    /// Applies one inbound page of a peer-list read.
    ///
    /// Pages are accepted in any order at their reported position. A page whose
    /// count disagrees with the first page, a repeated page and a malformed page
    /// are ignored: they neither complete the list nor extend the single
    /// deadline shared by the whole read.
    fn on_peer_list_frame(&mut self, now: Duration, frame: Frame, first_read: u64) -> Effect {
        if first_read <= self.receive_cutoff || frame.command != PEERS_COMMAND {
            return self.next_effect(now);
        }
        let Some(sync) = self.peer_sync.as_mut() else {
            return self.next_effect(now);
        };
        let Ok(page) = openscl4_models::decode_dual_connections_page(&frame.body) else {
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
        self.reply_deadline = None;
        let ConnectionState::Ready(state) = self.view.connection else {
            return Effect::Complete(
                action.id,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                ))),
            );
        };
        self.begin_peer_sync(
            now,
            state,
            PeerSyncCompletion::Forget {
                id: action.id,
                slot: action.slot,
                expected: action.expected,
            },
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
        // A forget is confirmed only by the same remaining peers in the same
        // order, including their retained identifiers. Comparing just the
        // published flags could accept removing a different peer when two
        // entries report the same connection state.
        let verified = match &sync.completion {
            PeerSyncCompletion::Forget { expected, .. } => list == *expected,
            PeerSyncCompletion::Startup | PeerSyncCompletion::Toggle(_) => false,
        };
        self.publish_peer_list(list);
        self.transition(ConnectionState::Ready(sync.state));
        match sync.completion {
            PeerSyncCompletion::Startup => self.next_effect(now),
            PeerSyncCompletion::Toggle(id) => {
                Effect::Complete(id, Ok(CommandOutcome::Applied(sync.state)))
            }
            PeerSyncCompletion::Forget { id, slot, expected } => {
                if verified {
                    Effect::Complete(id, Ok(CommandOutcome::Applied(sync.state)))
                } else {
                    Effect::Complete(
                        id,
                        Err(CommandError::PeerListMismatch {
                            slot,
                            expected: expected.len(),
                            observed,
                        }),
                    )
                }
            }
        }
    }

    /// Abandons an incomplete peer-list read at its shared deadline.
    fn finish_peer_sync_timeout(&mut self, now: Duration, sync: PeerSync) -> Effect {
        self.reply_deadline = None;
        match sync.completion {
            // The startup read is part of the initial synchronization: an
            // unreadable list leaves the connection unconfirmed.
            PeerSyncCompletion::Startup => self.fail(now, SessionError::Timeout(IoStage::Receive)),
            // The flag itself is confirmed; the list stays unavailable.
            PeerSyncCompletion::Toggle(id) => {
                Effect::Complete(id, Ok(CommandOutcome::Applied(sync.state)))
            }
            PeerSyncCompletion::Forget { id, .. } => Effect::Complete(
                id,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                ))),
            ),
        }
    }

    /// Starts the forget command for the peer at `slot` of the confirmed list.
    fn begin_forget(&mut self, now: Duration, id: CommandId, slot: usize) -> Effect {
        let Some(list) = self.peer_list.as_ref() else {
            return Effect::Complete(id, Err(CommandError::PeerListUnavailable));
        };
        let Some(expected) = list.without(slot) else {
            return Effect::Complete(
                id,
                Err(CommandError::PeerSlotOutOfRange {
                    slot,
                    peers: list.len(),
                }),
            );
        };
        let Ok(body) = list.peer_command_body(slot) else {
            return Effect::Complete(id, Err(CommandError::PeerListUnavailable));
        };
        self.peer_action = Some(PeerAction { id, slot, expected });
        Effect::request(now, DUAL_CONNECTIONS_FORGET_COMMAND, body.to_vec())
    }

    /// Publishes a read-only view and keeps only safe reads available.
    fn unidentified(&mut self, now: Duration, state: UnidentifiedState) -> Effect {
        // A read-only connection cannot recover a confirmed snapshot by retrying.
        self.recovery = None;
        self.peer_sync = None;
        self.peer_action = None;
        self.transition(ConnectionState::Unidentified(state));
        self.next_effect(now)
    }

    fn send_write(&mut self, now: Duration, write: ActiveWrite, body: &[u8]) -> Effect {
        let Some(state) = write.model.decode_confirmed_state(body) else {
            // A matching command with an unusable payload keeps the confirmed
            // state and the original deadline; the command waits for a valid reply.
            return self.next_effect(now);
        };
        if self.view.connection == ConnectionState::Ready(state) {
            self.reply_deadline = None;
        } else {
            self.transition(ConnectionState::Ready(state));
        }

        match write.target.write_body(state, body) {
            Ok(resolved) => {
                self.active = Some(ActiveWrite {
                    stage: WriteStage::Ack,
                    expected_auto_power_off: resolved.expected_auto_power_off,
                    expected_limit_high_volume: resolved.expected_limit_high_volume,
                    ..write
                });
                Effect::request(now, write.target.command(write.model), resolved.body)
            }
            Err(error) => self.reject_write(now, write, error),
        }
    }

    /// Completes a write that could not be encoded without touching the device.
    fn reject_write(&mut self, now: Duration, write: ActiveWrite, error: ModelError) -> Effect {
        self.active = None;
        match write.id {
            Some(id) => Effect::Complete(
                id,
                Err(write
                    .interrupted_preset(error.into())
                    .unwrap_or_else(|| error.into())),
            ),
            None => self.next_effect(now),
        }
    }

    fn read_back(
        &mut self,
        now: Duration,
        write: ActiveWrite,
        deadline: Option<Duration>,
        observed: Option<DeviceState>,
    ) -> Effect {
        self.reply_deadline = None;
        self.active = Some(ActiveWrite {
            stage: WriteStage::ReadBack { deadline, observed },
            ..write
        });
        let send_deadline = now + SEND_TIMEOUT;
        Effect::Request {
            command: write.model.state_command(),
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
        let Some(state) = write.model.decode_confirmed_state(body) else {
            // Keep the confirmed state and the original deadline for a valid reply.
            return self.next_effect(now);
        };
        if write.target.matches(
            state,
            write.expected_auto_power_off,
            write.expected_limit_high_volume,
        ) {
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

    fn finish_write(&mut self, now: Duration, write: ActiveWrite, state: DeviceState) -> Effect {
        self.transition(ConnectionState::Ready(state));

        if !write.target.matches(
            state,
            write.expected_auto_power_off,
            write.expected_limit_high_volume,
        ) {
            self.active = None;
            return match write.id {
                Some(id) => Effect::Complete(id, Err(write_failure(write, state))),
                None => self.continue_live_eq(now),
            };
        }

        self.finish_confirmed(now, write, state)
    }

    /// Reads the dedicated flag request's reply and either retries or moves on
    /// to the state snapshot that completes the write.
    fn observe_targeted(&mut self, now: Duration, write: ActiveWrite, body: &[u8]) -> Effect {
        let WriteStage::TargetedRead { deadline } = write.stage else {
            return self.next_effect(now);
        };
        let Some(observed) = parse_flag_body(body) else {
            return self.next_effect(now);
        };
        if write.target.targeted_expected() == Some(observed) {
            self.reply_deadline = None;
            let deadline = deadline.unwrap_or(now + TARGETED_CONFIRMATION_TIMEOUT);
            self.active = Some(ActiveWrite {
                stage: WriteStage::TargetedSnapshot {
                    deadline,
                    observed: None,
                },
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

    /// Accepts a flag write once the dedicated request confirmed it and a fresh
    /// state response agrees with it.
    ///
    /// The fresh state is the source of truth for the published snapshot. When
    /// it contradicts the confirmed flag, the session keeps reading until the
    /// targeted deadline and then reports an unconfirmed write instead of
    /// publishing a contradictory `Applied` snapshot.
    fn observe_targeted_snapshot(
        &mut self,
        now: Duration,
        write: ActiveWrite,
        body: &[u8],
    ) -> Effect {
        let WriteStage::TargetedSnapshot { deadline, .. } = write.stage else {
            return self.next_effect(now);
        };
        let Some(state) = write.model.decode_confirmed_state(body) else {
            return self.next_effect(now);
        };
        if write.target.matches(
            state,
            write.expected_auto_power_off,
            write.expected_limit_high_volume,
        ) {
            self.transition(ConnectionState::Ready(state));
            return self.finish_confirmed(now, write, state);
        }
        self.active = Some(ActiveWrite {
            stage: WriteStage::TargetedSnapshot {
                deadline,
                observed: Some(state),
            },
            ..write
        });
        self.reply_deadline = Some((now + READ_BACK_INTERVAL).min(deadline));
        self.next_effect(now)
    }

    /// Reports a flag write as unconfirmed once its snapshot kept contradicting
    /// the dedicated confirmation until the targeted deadline.
    fn reject_targeted_snapshot(
        &mut self,
        now: Duration,
        write: ActiveWrite,
        observed: Option<DeviceState>,
    ) -> Effect {
        if let Some(state) = observed {
            self.transition(ConnectionState::Ready(state));
        }
        self.active = None;
        self.reply_deadline = None;
        match write.id {
            Some(id) => Effect::Complete(
                id,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                ))),
            ),
            None => self.next_effect(now),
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
            return self.begin_peer_sync(now, state, PeerSyncCompletion::Toggle(id));
        }

        match write.id {
            Some(id) => Effect::Complete(id, Ok(CommandOutcome::Applied(state))),
            None => self.continue_live_eq(now),
        }
    }

    /// Continues after a live-equalizer write reconciled with the confirmed state.
    ///
    /// A value that became ready while the write was in flight waits a full
    /// interval after this write, keeping the interval between live writes.
    fn continue_live_eq(&mut self, now: Duration) -> Effect {
        if let Some(pending) = &mut self.pending_eq
            && pending.ready_at <= now
        {
            pending.ready_at = now + EQ_WRITE_INTERVAL;
        }
        self.next_effect(now)
    }

    fn mark_write_attempt(&mut self) {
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
        let write = self.active.filter(|write| write.id == Some(id));
        if let Some(partial) = write.and_then(|write| write.interrupted_preset(failure)) {
            return partial;
        }
        let pending_peer = self
            .peer_action
            .as_ref()
            .is_some_and(|action| action.id == id)
            || self.peer_sync.as_ref().is_some_and(|sync| {
                matches!(
                    &sync.completion,
                    PeerSyncCompletion::Forget { id: pending, .. } if *pending == id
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
        } else if write.is_some_and(|write| write.may_have_written) || pending_peer {
            CommandError::Unconfirmed(failure)
        } else {
            failure.into()
        }
    }

    fn fail(&mut self, now: Duration, error: SessionError) -> Effect {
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
            self.pending_eq = None;
            self.peer_sync = None;
            self.peer_action = None;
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

    fn limit_to_recovery(&self, mut effect: Effect) -> Effect {
        if let Some(recovery) = self.recovery {
            match &mut effect {
                Effect::Open { deadline }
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

    fn transition(&mut self, connection: ConnectionState) {
        self.reply_deadline = None;
        if let ConnectionState::Ready(state) = connection {
            self.view.last_confirmed = Some(state);
            // A state that cannot have multipoint peers never keeps a list.
            if state.settings.dual_connections != Some(true) {
                self.drop_peer_list();
            }
        } else {
            // The peer list belongs to one confirmed connection and is not
            // carried across a reconnect or a read-only fallback.
            self.peer_sync = None;
            self.peer_action = None;
            self.drop_peer_list();
        }
        self.view.connection = connection;
        self.view.revision += 1;
    }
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
        WriteTarget::SoundMode(requested) => {
            let Some(observed) = state.sound_mode_setting() else {
                return CommandError::Model(ModelError::InvalidSoundModeWrite);
            };
            if write.preset.is_some() {
                CommandError::PresetMismatch {
                    field: PresetFieldMismatch::SoundMode {
                        requested,
                        observed,
                    },
                    confirmed: state,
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
                    confirmed: state,
                }
            } else {
                CommandError::AmbientModeMismatch {
                    requested,
                    observed,
                }
            }
        }
        WriteTarget::Equalizer(requested) => CommandError::PresetMismatch {
            field: PresetFieldMismatch::Equalizer {
                requested,
                observed: state.equalizer,
            },
            confirmed: state,
        },
        WriteTarget::GamingMode(requested) => CommandError::GamingModeMismatch {
            requested,
            observed: state.gaming_mode,
        },
        WriteTarget::AutoPowerOff(requested) => CommandError::AutoPowerOffMismatch {
            requested,
            observed: state.auto_power_off,
        },
        WriteTarget::ButtonConfiguration(requested) => CommandError::ButtonConfigurationMismatch {
            requested,
            observed: state.settings.button_double_press,
        },
        WriteTarget::AmbientSoundModeCycle(requested) => {
            CommandError::AmbientSoundModeCycleMismatch {
                requested,
                observed: state.settings.ambient_sound_mode_cycle,
            }
        }
        WriteTarget::LimitHighVolume { .. } | WriteTarget::LimitHighVolumeRefreshRate(_) => {
            CommandError::LimitHighVolumeMismatch {
                requested: write.expected_limit_high_volume,
                observed: state.settings.limit_high_volume,
            }
        }
        WriteTarget::DualConnections(requested) => CommandError::DualConnectionsMismatch {
            requested,
            observed: state.settings.dual_connections,
        },
        WriteTarget::Ldac(requested) => CommandError::LdacMismatch {
            requested,
            observed: state.settings.ldac,
        },
        WriteTarget::LowBatteryPrompt(requested) => CommandError::FlagMismatch {
            flag: "low battery prompt",
            requested,
            observed: state.settings.low_battery_prompt,
        },
        WriteTarget::DolbyAudio(requested) => CommandError::FlagMismatch {
            flag: "Dolby Audio",
            requested,
            observed: state.settings.dolby_audio,
        },
        WriteTarget::SideTone(requested) => CommandError::FlagMismatch {
            flag: "side tone",
            requested,
            observed: state.settings.side_tone,
        },
        WriteTarget::VoicePrompt(requested) => CommandError::FlagMismatch {
            flag: "voice prompt",
            requested,
            observed: state.settings.voice_prompt,
        },
    }
}

/// Reads the one-byte flag body of the dedicated LDAC request. Only the
/// confirmed `0` and `1` values are flags; an unrecognized byte reports none.
fn parse_flag_body(body: &[u8]) -> Option<bool> {
    match body {
        [0] => Some(false),
        [1] => Some(true),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use openscl4_models::{
        A3062_LDAC, EQUALIZER_COMMAND, LDAC_COMMAND, LDAC_STATE_COMMAND, SOUND_MODE_COMMAND,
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
        let state = state_body(STATE);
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
        let stopped = machine.input(expected + REPLY_TIMEOUT, Input::TimerElapsed);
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
        let state = state_body(STATE);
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
            expected_auto_power_off: None,
            expected_limit_high_volume: None,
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

    fn state_body(fixture: &[u8]) -> bytes::Bytes {
        frame_body(fixture, STATE_COMMAND)
    }

    fn frame_body(fixture: &[u8], expected: [u8; 2]) -> bytes::Bytes {
        let mut decoder = openscl4_protocol::FrameDecoder::default();
        decoder.push(fixture);
        let frame = decoder
            .next_frame()
            .expect("valid frame")
            .expect("complete frame");
        assert_eq!(frame.command, expected);
        assert_eq!(frame.direction, Direction::Inbound);
        frame.body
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
        machine.input(now, sent());
        machine.input(now, inbound(PEERS_COMMAND, &a3062_peers_body()));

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
        machine.input(now, Input::RequestSent { receive_cutoff: 2 });
        machine.input(
            now,
            Input::Frame {
                frame: Frame {
                    direction: Direction::Inbound,
                    command: PEERS_COMMAND,
                    body: a3062_peers_body(),
                },
                first_read: 3,
            },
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
            Effect::Complete(completed, Err(CommandError::Model(ModelError::InvalidSoundModeWrite)))
                if completed == id
        ));
        assert_eq!(machine.view().connection, ConnectionState::Ready(snapshot));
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
                Effect::Complete(completed, Err(CommandError::Model(ModelError::InvalidSoundModeWrite)))
                    if completed == id
            ));
        }
        assert_eq!(machine.view().connection, ConnectionState::Ready(state));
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
                expected_auto_power_off: None,
                expected_limit_high_volume: None,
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

    fn ready_a3062(reconnect_policy: ReconnectPolicy) -> SessionMachine {
        let now = Duration::ZERO;
        let sent = || Input::RequestSent { receive_cutoff: 0 };
        let mut machine = SessionMachine::new(reconnect_policy);
        machine.input(now, Input::Opened);
        machine.input(now, sent());
        machine.input(now, inbound(IDENTITY_COMMAND, &[]));
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        // The measured state reports multipoint enabled, so the peer list follows.
        machine.input(now, sent());
        machine.input(now, inbound(PEERS_COMMAND, &a3062_peers_body()));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        machine
    }

    fn a3062_peers_body() -> bytes::Bytes {
        frame_body(A3062_PEERS, PEERS_COMMAND)
    }

    /// The captured peer list split into its two entries: page one carries the
    /// connected desktop, page two the remembered phone.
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
        machine.input(
            now,
            inbound(IDENTITY_COMMAND, b"04.3004.30A3062DEMO0000000"),
        );
        machine.input(now, sent());
        machine.input(now, inbound(STATE_COMMAND, &state_body(A3062_STATE)));
        machine.input(now, sent());
        machine
    }

    fn captured_a3062_peers() -> Vec<openscl4_models::DualConnectionsPeer> {
        vec![
            openscl4_models::DualConnectionsPeer { connected: true },
            openscl4_models::DualConnectionsPeer { connected: false },
        ]
    }

    #[test]
    fn a3062_peer_list_is_confirmed_only_after_every_page_in_any_order() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();

        let waiting = machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &second));
        assert!(
            matches!(waiting, Effect::Receive(Some(at)) if at == REPLY_TIMEOUT),
            "the last page must not confirm a list without the first page"
        );
        assert!(
            matches!(machine.view().connection, ConnectionState::SyncingState(_)),
            "unexpected connection: {:?}",
            machine.view().connection
        );

        machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &first));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(machine.view().peers, Some(captured_a3062_peers()));
        let debug = format!("{:?}", machine.view().peers);
        assert_eq!(
            debug,
            "Some([DualConnectionsPeer { connected: true }, DualConnectionsPeer { connected: false }])"
        );
        assert!(!debug.contains("Desktop"));
        assert!(!debug.contains("Phone model"));
    }

    #[test]
    fn a3062_peer_page_duplicate_does_not_extend_the_read_deadline() {
        let (first, _second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();
        let waiting = machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &first));
        assert!(matches!(waiting, Effect::Receive(Some(at)) if at == REPLY_TIMEOUT));

        let duplicate = machine.input(Duration::from_millis(500), inbound(PEERS_COMMAND, &first));
        assert!(
            matches!(duplicate, Effect::Receive(Some(at)) if at == REPLY_TIMEOUT),
            "a duplicate page must not push the shared peer-list deadline"
        );
        let stopped = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(stopped, Effect::Stop));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Failed(SessionError::Timeout(IoStage::Receive))
        );
        assert_eq!(machine.view().peers, None);
    }

    #[test]
    fn an_incomplete_peer_list_times_out_at_the_shared_deadline() {
        let (_first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();
        let waiting = machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &second));
        assert!(matches!(waiting, Effect::Receive(Some(at)) if at == REPLY_TIMEOUT));

        let stopped = machine.input(REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(stopped, Effect::Stop));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Failed(SessionError::Timeout(IoStage::Receive))
        );
        assert_eq!(machine.view().peers, None);
    }

    #[test]
    fn a_peer_page_with_a_different_page_count_does_not_complete_the_list() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();
        machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &first));

        // The second response advertises a different number of pages than the
        // first one, so it cannot complete the captured two-page list.
        let mut inconsistent = second.to_vec();
        inconsistent[0] = 3;
        inconsistent[1] = 3;
        let waiting = machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &inconsistent));
        assert!(
            matches!(waiting, Effect::Receive(Some(at)) if at == REPLY_TIMEOUT),
            "a page count mismatch must not confirm the list"
        );
        assert!(matches!(
            machine.view().connection,
            ConnectionState::SyncingState(_)
        ));

        // The consistent page still completes the list.
        machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &second));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(machine.view().peers, Some(captured_a3062_peers()));
    }

    #[test]
    fn an_invalid_peer_page_index_neither_completes_nor_blocks_the_list() {
        let (first, second) = a3062_peer_pages();
        let mut machine = machine_awaiting_a3062_peers();

        let mut invalid = first.to_vec();
        invalid[1] = 3;
        let ignored = machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &invalid));
        assert!(matches!(ignored, Effect::Receive(Some(at)) if at == REPLY_TIMEOUT));

        machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &first));
        machine.input(Duration::ZERO, inbound(PEERS_COMMAND, &second));
        assert!(matches!(
            machine.view().connection,
            ConnectionState::Ready(_)
        ));
        assert_eq!(machine.view().peers, Some(captured_a3062_peers()));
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
        machine.input(RETRY_INTERVAL, inbound(PEERS_COMMAND, &a3062_peers_body()));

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
    fn an_identity_and_state_timeout_still_fails() {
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

        let stopped = machine.input(REPLY_TIMEOUT + REPLY_TIMEOUT, Input::TimerElapsed);
        assert!(matches!(stopped, Effect::Stop));
        assert_eq!(
            machine.view().connection,
            ConnectionState::Failed(SessionError::Timeout(IoStage::Receive))
        );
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
        machine.input(now, inbound(STATE_COMMAND, &state_body(STATE)));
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
        let state = state_body(STATE);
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
