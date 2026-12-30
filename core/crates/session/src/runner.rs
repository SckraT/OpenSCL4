use std::{
    collections::HashMap,
    future::Future,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};

use openscl4_diagnostics::{DiagnosticSession, PROBES, ProbeId, ProbeResult};
use openscl4_models::{ModelDriver, PeerId};
use openscl4_protocol::{ChecksumKind, DecodeError, Direction, Frame, encode_frame_with};
use openscl4_transport::{
    ConnectTarget, LinkRx, LinkTx, TransportError, TransportLink, TransportProvider,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, broadcast, mpsc, oneshot, watch},
    task::JoinHandle,
    time::{Instant, sleep_until, timeout_at},
};

use crate::{
    CommandError, CommandId, CommandOutcome, CommandResult, ConnectionState, DeviceState,
    DiagnosticExportError, DiagnosticRunError, DispatchError, DualConnectionsPeer,
    EqualizerSetting, IoStage, ReconnectPolicy, SessionCommand, SessionError, SessionEvent,
    SessionView,
    diagnostics::{Capture, CaptureDecoder, CaptureLease, CaptureOwner, DiagnosticCaptureError},
    machine::{CLOSE_TIMEOUT, Effect, Input, QueuedCommand, SessionMachine},
};

const COMMAND_CAPACITY: usize = 8;

struct PendingReply {
    /// The command result and the revision of the session view that confirmed it. Both are produced at the
    /// same completion point, so a caller can tell whether its outcome is fresher than a view it already shows.
    result: oneshot::Sender<(CommandResult, u64)>,
    _slot: OwnedSemaphorePermit,
    // A diagnostic probe belongs to the capture that enqueued it, even if a
    // different owner starts while it is waiting in the command queue.
    probe_capture: Option<CaptureOwner>,
}

struct Dispatch {
    generation: u64,
    command: QueuedCommand,
    reply: PendingReply,
}

enum ReceivedInput {
    Dispatch(Dispatch),
    Machine(Input),
}

#[derive(Clone, Copy)]
struct LiveEq {
    generation: u64,
    after_command: CommandId,
    setting: EqualizerSetting,
}

/// A shared handle for observing, controlling and closing one session.
pub struct SessionHandle {
    view: watch::Receiver<Arc<SessionView>>,
    events: broadcast::Receiver<SessionEvent>,
    close_requested: watch::Sender<bool>,
    commands: mpsc::Sender<Dispatch>,
    live_eq: watch::Sender<Option<LiveEq>>,
    slots: Arc<Semaphore>,
    last_command: Arc<Mutex<CommandId>>,
    capture: Capture,
    started: Instant,
}

impl Clone for SessionHandle {
    fn clone(&self) -> Self {
        Self {
            view: self.view.clone(),
            events: self.events.resubscribe(),
            close_requested: self.close_requested.clone(),
            commands: self.commands.clone(),
            live_eq: self.live_eq.clone(),
            slots: Arc::clone(&self.slots),
            last_command: Arc::clone(&self.last_command),
            capture: self.capture.clone(),
            started: self.started,
        }
    }
}

impl SessionHandle {
    /// Subscribes to the latest session snapshot.
    pub fn subscribe(&self) -> watch::Receiver<Arc<SessionView>> {
        self.view.clone()
    }

    /// Starts receiving new session notifications.
    pub fn events(&self) -> broadcast::Receiver<SessionEvent> {
        self.events.resubscribe()
    }

    /// Returns the masked dual-connections peer list of the current connection.
    ///
    /// The list is read during synchronization when the model supports the
    /// legacy read and its state enables multipoint, dropped when a confirmed
    /// state cannot have peers, and re-read after a confirmed toggle enables
    /// multipoint. Entries carry their connection state, the opaque
    /// [`crate::PeerId`] of the same snapshot and any sanitized display label
    /// (ADR-0006), in device order. [`SessionCommand::ForgetPeer`] addresses an
    /// entry by its id: it keeps addressing the same
    /// remembered device when the list shifts, and an id the confirmed list no
    /// longer holds is rejected before a frame. The value is read from the same
    /// session snapshot as [`Self::subscribe`]: it is exactly the `peers` field
    /// of the current revision, so the list and the confirmed connection never
    /// come from different snapshots. The session keeps each address only
    /// inside the opaque list value and builds the `0B 83` forget frame through
    /// the internal, doc-hidden `peer-frame-internals` hook that this crate
    /// enables. That hook is an integration seam, not a barrier: Cargo unifies
    /// features, so a crate that depends on both `openscl4-models` and this
    /// crate compiles it too. Addresses stay internal to the peer values, and
    /// `Debug`, logs and diagnostic exports omit addresses and labels.
    /// `None` means the list is unavailable.
    pub fn dual_connections_peers(&self) -> Option<Arc<[DualConnectionsPeer]>> {
        self.view.borrow().peers.clone()
    }

    /// Enables or pauses capture of sanitized frames for this session.
    pub fn set_frame_capture_enabled(&self, enabled: bool) {
        self.capture.set_enabled(enabled);
    }

    /// The public model code of the confirmed connection, when one exists.
    ///
    /// The last confirmed snapshot is retained through a link loss, so a
    /// capture export after a disconnect still names the model it belongs to.
    fn confirmed_model(&self) -> Option<openscl4_models::ModelDriver> {
        let view = self.view.borrow();
        match view.connection {
            ConnectionState::Ready(device) => Some(device.model),
            ConnectionState::Unidentified(state) => state.model,
            ConnectionState::Reconnecting { last_confirmed, .. } => Some(last_confirmed.model),
            _ => view.last_confirmed.map(|device| device.model),
        }
    }

    /// Writes a report of the captured frames to a caller-selected local ZIP.
    ///
    /// The report carries the manifest and the sanitized capture; it runs no
    /// probe. The archive is built and written on a blocking task, so the
    /// caller's UI thread is never blocked by the file I/O.
    pub async fn export_diagnostics(
        &self,
        destination: impl Into<PathBuf>,
    ) -> Result<(), DiagnosticExportError> {
        let mut report = match self.confirmed_model() {
            Some(model) => DiagnosticSession::new(model),
            None => DiagnosticSession::without_model(),
        };
        report.set_frames(self.capture.records());
        self.capture.export(destination.into(), report).await
    }

    /// Writes a completed diagnostic report and its sanitized capture to a
    /// caller-selected local ZIP.
    ///
    /// The report was produced by [`Self::run_diagnostics_in_generation`]; this
    /// method only builds the archive and writes it on a blocking task.
    pub async fn export_diagnostics_report(
        &self,
        destination: impl Into<PathBuf>,
        report: DiagnosticSession,
    ) -> Result<(), DiagnosticExportError> {
        self.capture.export(destination.into(), report).await
    }

    /// Starts a fresh, separately consented capture on one connection.
    ///
    /// The returned owner begins with no records, replaces an older scoped
    /// capture, and discards only its own run when dropped. It does not enable,
    /// clear or stop Desktop's independently controlled pause buffer. Copy the
    /// generation from the view before calling; do not hold a watch borrow.
    /// No probe is sent here, including on an unidentified connection.
    pub fn start_diagnostic_capture(
        &self,
        expected_generation: u64,
    ) -> Result<DiagnosticCapture, DiagnosticCaptureError> {
        let (lease, model) = self.capture.begin(expected_generation, || {
            self.diagnostic_capture_model(expected_generation)
        })?;
        Ok(DiagnosticCapture {
            session: self.clone(),
            lease,
            generation: expected_generation,
            model,
        })
    }

    fn diagnostic_capture_model(
        &self,
        expected_generation: u64,
    ) -> Result<Option<ModelDriver>, DiagnosticRunError> {
        self.check_diagnostic_generation(expected_generation)?;
        let view = self.view.borrow();
        if view.generation != expected_generation {
            return Err(DiagnosticRunError::GenerationChanged);
        }
        match view.connection {
            ConnectionState::Ready(device) => Ok(Some(device.model)),
            ConnectionState::Unidentified(state) => Ok(state.model),
            state if state.is_terminal() => Err(DispatchError::Closed.into()),
            _ => Err(DispatchError::NotReady.into()),
        }
    }

    fn check_diagnostic_generation(
        &self,
        expected_generation: u64,
    ) -> Result<(), DiagnosticRunError> {
        if self.view.borrow().generation != expected_generation {
            return Err(DiagnosticRunError::GenerationChanged);
        }
        if *self.close_requested.borrow() {
            return Err(DispatchError::Closed.into());
        }
        Ok(())
    }

    fn diagnostic_probe_model(
        &self,
        expected_generation: u64,
    ) -> Result<ModelDriver, DiagnosticRunError> {
        let view = self.view.borrow();
        if view.generation != expected_generation {
            return Err(DiagnosticRunError::GenerationChanged);
        }
        match view.connection {
            ConnectionState::Ready(device) => Ok(device.model),
            ConnectionState::Unidentified(_) => Err(DiagnosticRunError::Unidentified),
            state if state.is_terminal() => Err(DispatchError::Closed.into()),
            _ => Err(DispatchError::NotReady.into()),
        }
    }

    fn dispatch_probe(
        &self,
        id: ProbeId,
        expected_generation: u64,
        owner: Option<CaptureOwner>,
    ) -> Result<PendingCommand, DiagnosticRunError> {
        self.check_diagnostic_generation(expected_generation)?;
        Ok(self.dispatch_for_generation(
            SessionCommand::DiagnosticProbe(id),
            Some(expected_generation),
            owner,
        )?)
    }

    async fn await_probe(
        &self,
        pending: PendingCommand,
        expected_generation: u64,
    ) -> Result<ProbeResult, DiagnosticRunError> {
        // A link lost inside the reply window finishes the typed command. A
        // visible generation change takes precedence over that failure.
        let outcome = match pending.wait().await {
            Ok(outcome) => outcome,
            Err(_) if self.view.borrow().generation != expected_generation => {
                return Err(DiagnosticRunError::GenerationChanged);
            }
            Err(error) => return Err(error.into()),
        };
        match outcome {
            CommandOutcome::Probe(result) => Ok(result),
            _ => Err(DiagnosticRunError::UnexpectedOutcome),
        }
    }

    /// Runs the three read-only diagnostic probes on one connection generation.
    ///
    /// Each probe is an ordinary typed command dispatched in that generation.
    /// A lost link or generation change returns an error, never a partial
    /// report; silence becomes a typed Timeout outcome. The existing Desktop
    /// path retains the explicitly enabled/paused legacy capture as its frame
    /// source. Independently consented runs should instead start a fresh
    /// owner with [`Self::start_diagnostic_capture`].
    pub async fn run_diagnostics_in_generation(
        &self,
        expected_generation: u64,
    ) -> Result<DiagnosticSession, DiagnosticRunError> {
        let model = self.diagnostic_probe_model(expected_generation)?;
        let mut report = DiagnosticSession::new(model);
        for probe in PROBES {
            let pending = self.dispatch_probe(probe.id, expected_generation, None)?;
            let result = self.await_probe(pending, expected_generation).await?;
            report.record_probe(result);
        }
        // Keep the existing Desktop semantics: pause does not clear frames.
        if self.view.borrow().generation != expected_generation {
            return Err(DiagnosticRunError::GenerationChanged);
        }
        report.set_frames(self.capture.records());
        Ok(report)
    }

    /// Waits for the first confirmed device snapshot or read-only identity.
    pub async fn confirmed_view(&self) -> Result<Arc<SessionView>, SessionError> {
        let mut view = self.subscribe();
        let snapshot = view
            .wait_for(|view| {
                matches!(
                    view.connection,
                    ConnectionState::Ready(_) | ConnectionState::Unidentified(_)
                ) || view.connection.is_terminal()
            })
            .await
            .map_err(|_| SessionError::Closed)?;
        match snapshot.connection {
            ConnectionState::Ready(_) | ConnectionState::Unidentified(_) => {
                Ok(Arc::clone(&snapshot))
            }
            ConnectionState::Failed(error) => Err(error),
            _ => Err(SessionError::Closed),
        }
    }

    /// Reads the ready device and its generation in one snapshot.
    fn ready_device(&self) -> Result<(u64, DeviceState), DispatchError> {
        if *self.close_requested.borrow() {
            return Err(DispatchError::Closed);
        }
        let view = self.view.borrow();
        match view.connection {
            ConnectionState::Ready(device) => Ok((view.generation, device)),
            ConnectionState::Unidentified(_) => Err(DispatchError::ReadOnly),
            state if state.is_terminal() => Err(DispatchError::Closed),
            _ => Err(DispatchError::NotReady),
        }
    }

    /// Validates a peer command against the same published snapshot the caller
    /// selected the identity from. An identity the current confirmed list does
    /// not hold — an already forgotten peer, or one from a stale list — is
    /// rejected before any frame is sent.
    fn check_peer_submission(&self, id: PeerId) -> Result<(), DispatchError> {
        let view = self.view.borrow();
        let Some(peers) = view.peers.as_ref() else {
            return Err(DispatchError::PeerListUnavailable);
        };
        if !peers.iter().any(|peer| peer.id == id) {
            return Err(DispatchError::PeerNotFound);
        }
        Ok(())
    }

    /// Enqueues a discrete command and returns its independent completion handle.
    pub fn dispatch(&self, command: SessionCommand) -> Result<PendingCommand, DispatchError> {
        self.dispatch_for_generation(command, None, None)
    }

    /// Enqueues a command based on the ready snapshot of a specific connection generation.
    ///
    /// Returns [`DispatchError::NotReady`] if that generation has been replaced.
    pub fn dispatch_in_generation(
        &self,
        command: SessionCommand,
        expected_generation: u64,
    ) -> Result<PendingCommand, DispatchError> {
        self.dispatch_for_generation(command, Some(expected_generation), None)
    }

    fn dispatch_for_generation(
        &self,
        command: SessionCommand,
        expected_generation: Option<u64>,
        probe_capture: Option<CaptureOwner>,
    ) -> Result<PendingCommand, DispatchError> {
        // Discrete admission and live publication share an order across cloned handles.
        let mut last_command = self.last_command.lock().expect("session submission order");
        let (generation, device) = self.ready_device()?;
        if expected_generation.is_some_and(|expected| expected != generation) {
            return Err(DispatchError::NotReady);
        }
        command.check_state(device)?;
        // The legacy driver sends the peer connect/disconnect actions without
        // waiting for a response. Only a model whose firmware confirmed the
        // list-based contract admits them; every other model keeps the typed
        // rejection instead of reporting an unconfirmed result.
        let peer_connect = device.model.capabilities().dual_connections_peer_connect;
        match command {
            SessionCommand::ConnectPeer { .. } | SessionCommand::DisconnectPeer { .. }
                if !peer_connect =>
            {
                return Err(DispatchError::UnconfirmedPeerAction);
            }
            SessionCommand::ConnectPeer { id } => {
                self.check_peer_submission(id)?;
            }
            SessionCommand::DisconnectPeer { id } => {
                self.check_peer_submission(id)?;
            }
            SessionCommand::ForgetPeer { id } => {
                self.check_peer_submission(id)?;
            }
            _ => {}
        }
        let slot = Arc::clone(&self.slots)
            .try_acquire_owned()
            .map_err(|_| DispatchError::QueueFull)?;
        let id = CommandId(last_command.0 + 1);
        let (result, outcome) = oneshot::channel();
        self.commands
            .try_send(Dispatch {
                generation,
                command: QueuedCommand {
                    id,
                    command,
                    submitted_at: self.started.elapsed(),
                },
                reply: PendingReply {
                    result,
                    _slot: slot,
                    probe_capture,
                },
            })
            .map_err(|error| match error {
                mpsc::error::TrySendError::Full(_) => DispatchError::QueueFull,
                mpsc::error::TrySendError::Closed(_) => DispatchError::Closed,
            })?;
        *last_command = id;

        Ok(PendingCommand {
            id,
            outcome,
            _session: self.close_requested.clone(),
            _commands: self.commands.clone(),
        })
    }

    /// Publishes the latest live-equalizer curve for the session to write.
    ///
    /// Rapid values coalesce into one pending curve. The latest position is
    /// scheduled after the write interval and any earlier accepted presets.
    /// A live value has no completion handle. Readable values are published
    /// after confirmation from device state.
    /// Model support and gain bounds are checked before publication.
    pub fn set_eq_live(&self, setting: EqualizerSetting) -> Result<(), DispatchError> {
        self.set_eq_live_for_generation(setting, None)
    }

    /// Publishes the latest live-equalizer curve only while the session is in `expected_generation`.
    ///
    /// The generation check and the publication happen under the same submission order as
    /// [`Self::dispatch_in_generation`], so a value moved on a generation the caller no longer shows is
    /// refused with [`DispatchError::NotReady`] before any frame instead of being stamped with the session's
    /// newer generation. The caller never needs to hold a watch borrow while calling this method.
    pub fn set_eq_live_in_generation(
        &self,
        setting: EqualizerSetting,
        expected_generation: u64,
    ) -> Result<(), DispatchError> {
        self.set_eq_live_for_generation(setting, Some(expected_generation))
    }

    fn set_eq_live_for_generation(
        &self,
        setting: EqualizerSetting,
        expected_generation: Option<u64>,
    ) -> Result<(), DispatchError> {
        // Discrete admission and live publication share an order across cloned handles.
        let last_command = self.last_command.lock().expect("session submission order");
        let (generation, device) = self.ready_device()?;
        if expected_generation.is_some_and(|expected| expected != generation) {
            return Err(DispatchError::NotReady);
        }
        if !device.model.capabilities().equalizer_write {
            return Err(DispatchError::UnsupportedEqualizer);
        }
        if !device.equalizer_write_available() {
            return Err(DispatchError::EqualizerUnavailable);
        }
        if !device.model.equalizer_is_writable(setting) {
            return Err(DispatchError::InvalidEqualizer);
        }
        if !device.equalizer_write_available()
            || !device.reports_equalizer_channels(device.model.equalizer_expected_state(setting))
        {
            return Err(DispatchError::EqualizerUnavailable);
        }
        self.live_eq.send_replace(Some(LiveEq {
            generation,
            after_command: *last_command,
            setting,
        }));
        Ok(())
    }

    /// Closes the session and waits until the link is released.
    pub async fn close(&self) -> Result<(), SessionError> {
        self.close_requested.send_replace(true);
        let mut view = self.subscribe();
        let snapshot = view
            .wait_for(|view| view.connection.is_terminal())
            .await
            .map_err(|_| SessionError::Closed)?;
        match snapshot.connection {
            ConnectionState::Closed | ConnectionState::PoweredOff => Ok(()),
            ConnectionState::Failed(error) => Err(error),
            _ => Err(SessionError::Closed),
        }
    }
}

/// Exclusive owner of a fresh diagnostic capture within one connection.
///
/// Finishing consumes the owner and returns a detached, sanitized snapshot;
/// its ZIP can be exported repeatedly without reading the session again.
/// Dropping the owner (including cancellation of an in-flight probe future)
/// stops just this capture. Replacing it invalidates any late result.
pub struct DiagnosticCapture {
    session: SessionHandle,
    lease: CaptureLease,
    generation: u64,
    model: Option<ModelDriver>,
}

impl DiagnosticCapture {
    /// Completes a capture-only run. No diagnostic probe is dispatched,
    /// including when the device is unidentified. The returned report can be
    /// written to memory with [`DiagnosticSession::export_zip`].
    pub fn finish_capture(self) -> Result<DiagnosticSession, DiagnosticCaptureError> {
        let report = match self.model {
            Some(model) => DiagnosticSession::new(model),
            None => DiagnosticSession::without_model(),
        };
        self.complete(report)
    }

    /// Cancels this run and discards its sanitized exchange.
    pub fn cancel(self) {
        drop(self);
    }

    /// Runs the three existing typed read-only probes and freezes the report.
    /// An unidentified device refuses before sending any probe.
    pub async fn run_probes(self) -> Result<DiagnosticSession, DiagnosticCaptureError> {
        self.run_probes_with_progress(|_| {}).await
    }

    /// Runs the same read-only probes, publishing each completed result to the
    /// caller. Like the terminal report, the caller must associate progress
    /// with its own run identity when delivering it to another thread.
    pub async fn run_probes_with_progress(
        self,
        mut on_probe: impl FnMut(&ProbeResult),
    ) -> Result<DiagnosticSession, DiagnosticCaptureError> {
        let model = self
            .lease
            .with_active(|| self.session.diagnostic_probe_model(self.generation))?;
        let mut report = DiagnosticSession::new(model);
        for probe in PROBES {
            // Validate ownership and admit the command atomically; an old
            // owner may not enqueue another probe after replacement.
            let pending = self.lease.with_active(|| {
                self.session
                    .dispatch_probe(probe.id, self.generation, Some(self.lease.owner()))
            })?;
            let result = self.session.await_probe(pending, self.generation).await?;
            self.lease
                .with_active(|| self.session.check_diagnostic_generation(self.generation))?;
            on_probe(&result);
            report.record_probe(result);
        }
        self.complete(report)
    }

    fn complete(
        self,
        mut report: DiagnosticSession,
    ) -> Result<DiagnosticSession, DiagnosticCaptureError> {
        let records = self.lease.finish(|| {
            self.session
                .diagnostic_capture_model(self.generation)
                .map(|_| ())
        })?;
        report.set_frames(records);
        Ok(report)
    }
}

/// An accepted command and its completion result.
pub struct PendingCommand {
    id: CommandId,
    outcome: oneshot::Receiver<(CommandResult, u64)>,
    _session: watch::Sender<bool>,
    _commands: mpsc::Sender<Dispatch>,
}

impl PendingCommand {
    /// Identifies this command in session events.
    pub const fn id(&self) -> CommandId {
        self.id
    }

    /// Waits independently of any session event subscriber.
    ///
    /// Model refusals retain the same error representation as session events.
    pub async fn wait(self) -> CommandResult {
        self.wait_with_admission()
            .await
            .map_err(CommandError::without_admission)
    }

    /// Waits for the command and returns the revision of the confirmed session view it completed on.
    ///
    /// The result and the revision are captured at the same completion point, so a caller can compare the
    /// revision with a snapshot it already shows without pairing an older snapshot with a newer revision.
    pub async fn wait_with_revision(self) -> (CommandResult, u64) {
        let (result, revision) = self.wait_with_admission_and_revision().await;
        (result.map_err(CommandError::without_admission), revision)
    }

    /// Waits for the command and distinguishes a pre-write refusal from a
    /// model error after a write was attempted.
    pub async fn wait_with_admission(self) -> CommandResult {
        self.wait_with_admission_and_revision().await.0
    }

    /// Waits for the command with the admission distinction and the completion revision.
    pub async fn wait_with_admission_and_revision(self) -> (CommandResult, u64) {
        self.outcome
            .await
            .unwrap_or_else(|_| (Err(SessionError::Closed.into()), 0))
    }
}

/// Executes the state machine's transport operations on a Tokio runtime.
pub struct SessionRunner {
    machine: SessionMachine,
    capture: Capture,
    view: watch::Sender<Arc<SessionView>>,
    events: broadcast::Sender<SessionEvent>,
    close_requested: watch::Receiver<bool>,
    commands: mpsc::Receiver<Dispatch>,
    live_eq: watch::Receiver<Option<LiveEq>>,
    replies: HashMap<CommandId, PendingReply>,
}

impl SessionRunner {
    /// Starts one connection in the current Tokio runtime.
    pub fn start(provider: impl TransportProvider, target: ConnectTarget) -> SessionHandle {
        Self::start_with_policy(provider, target, ReconnectPolicy::External)
    }

    /// Starts a session with an explicit policy for recovering a lost connection.
    pub fn start_with_policy(
        provider: impl TransportProvider,
        target: ConnectTarget,
        reconnect_policy: ReconnectPolicy,
    ) -> SessionHandle {
        let machine = SessionMachine::new(reconnect_policy);
        let (view, view_rx) = watch::channel(Arc::new(machine.view()));
        let (events, events_rx) = broadcast::channel(16);
        let (close, close_requested) = watch::channel(false);
        let (commands, incoming) = mpsc::channel(COMMAND_CAPACITY);
        let (live_eq, live_eq_updates) = watch::channel(None);
        let started = Instant::now();
        let capture = Capture::new(started);
        let runner = Self {
            machine,
            capture: capture.clone(),
            view,
            events,
            close_requested,
            commands: incoming,
            live_eq: live_eq_updates,
            replies: HashMap::new(),
        };
        tokio::spawn(runner.run(provider, target, started));

        SessionHandle {
            view: view_rx,
            events: events_rx,
            close_requested: close,
            commands,
            live_eq,
            slots: Arc::new(Semaphore::new(COMMAND_CAPACITY)),
            last_command: Arc::new(Mutex::new(CommandId(0))),
            capture,
            started,
        }
    }

    async fn run(
        mut self,
        provider: impl TransportProvider,
        target: ConnectTarget,
        started: Instant,
    ) {
        let mut active = None;
        let mut last_disconnected = 0;
        let mut checksum_kind = ChecksumKind::Suffix;
        let mut effect = self.machine.open(started.elapsed());

        loop {
            let generation = self.machine.view().generation;
            let input = match effect {
                Effect::Open {
                    deadline,
                    checksum_kind: requested,
                } => {
                    self.publish();
                    let opening = async {
                        timeout_at(started + deadline, provider.connect(&target))
                            .await
                            .map_err(|_| SessionError::Timeout(IoStage::Connect))?
                            .map_err(|error| transport_error(IoStage::Connect, error))
                    };
                    match until_close(&mut self.close_requested, opening).await {
                        Ok(link) => {
                            self.machine.set_opened_service(link.service_uuid());
                            checksum_kind = requested;
                            let decoder = CaptureDecoder::new(
                                self.capture.clone(),
                                self.view.subscribe(),
                                checksum_kind,
                                generation,
                            );
                            active = Some(ActiveLink::new(link, self.events.clone(), decoder));
                            Input::Opened
                        }
                        Err(error) => terminal_input(error),
                    }
                }
                Effect::Release {
                    deadline,
                    interrupted_commands,
                } => {
                    last_disconnected = generation;
                    self.publish();
                    self.finish_disconnected_commands(interrupted_commands);
                    match active.take() {
                        Some(link) => self.release(link, started + deadline).await,
                        None => Input::Released,
                    }
                }
                Effect::RetryAt(deadline) => {
                    self.publish();
                    tokio::select! {
                        biased;
                        _ = self.close_requested.wait_for(|requested| *requested) => Input::Close,
                        () = sleep_until(started + deadline) => Input::RetryElapsed,
                    }
                }
                Effect::Request {
                    command,
                    body,
                    deadline,
                } => {
                    self.publish();
                    let link = active.as_mut().expect("requests use the active link");
                    let mut send_started = false;
                    let frame = Frame {
                        direction: Direction::Outbound,
                        command,
                        body: body.into(),
                    };
                    let connection = self.machine.view().connection;
                    let sending = async {
                        let request = encode_frame_with(
                            checksum_kind,
                            frame.direction,
                            frame.command,
                            &frame.body,
                        )?;
                        let receive_cutoff = link.receive_order.load(Ordering::SeqCst);
                        timeout_at(started + deadline, async {
                            send_started = true;
                            let owner = if let Some(probe) = &self.machine.active_probe {
                                // Unlike general session traffic, a probe has a
                                // known initiating capture. Never reassign it
                                // to whoever owns the tap at the wire send.
                                // Legacy/unscoped probes still go to the legacy tap.
                                self.replies
                                    .get(&probe.id)
                                    .and_then(|reply| reply.probe_capture.clone())
                            } else {
                                self.capture.owner_at(generation)
                            };
                            self.capture.record_frame(
                                connection,
                                checksum_kind,
                                &frame,
                                owner.as_ref(),
                            );
                            link.tx.send(request).await
                        })
                        .await
                        .map_err(|_| SessionError::Timeout(IoStage::Send))?
                        .map_err(|error| transport_error(IoStage::Send, error))?;
                        Ok(receive_cutoff)
                    };
                    match until_close(&mut self.close_requested, sending).await {
                        Ok(receive_cutoff) => Input::RequestSent { receive_cutoff },
                        Err(error) => Input::RequestFailed {
                            error,
                            send_started,
                        },
                    }
                }
                Effect::Receive(deadline) => {
                    self.publish();
                    let link = active.as_mut().expect("receives use the active link");
                    let receiving = receive_input(
                        &mut link.received,
                        deadline.map(|deadline| started + deadline),
                    );
                    let received = tokio::select! {
                        biased;
                        _ = self.close_requested.wait_for(|requested| *requested) => ReceivedInput::Machine(Input::Close),
                        dispatch = self.commands.recv() => dispatch
                            .map_or(ReceivedInput::Machine(Input::Close), ReceivedInput::Dispatch),
                        live_eq = next_live_eq(&mut self.live_eq) => {
                            match live_eq {
                                Some(update) if update.generation == generation => {
                                    // A command can have arrived after its branch was polled.
                                    match self.commands.try_recv() {
                                        Ok(dispatch) => {
                                            self.live_eq.mark_changed();
                                            ReceivedInput::Dispatch(dispatch)
                                        }
                                        Err(_) => ReceivedInput::Machine(Input::EqLive {
                                            after_command: update.after_command,
                                            setting: update.setting,
                                        }),
                                    }
                                }
                                // A value stamped by a previous connection is not a
                                // new user action and is not replayed on the new one.
                                Some(_) | None => {
                                    effect = Effect::Receive(deadline);
                                    continue;
                                }
                            }
                        }
                        result = receiving => {
                            let input = result.unwrap_or_else(terminal_input);
                            if matches!(input, Input::TimerElapsed) {
                                self.commands.try_recv().map_or(
                                    ReceivedInput::Machine(input),
                                    ReceivedInput::Dispatch,
                                )
                            } else {
                                ReceivedInput::Machine(input)
                            }
                        }
                    };
                    match received {
                        ReceivedInput::Dispatch(dispatch) if dispatch.generation == generation => {
                            self.replies.insert(dispatch.command.id, dispatch.reply);
                            Input::Command(dispatch.command)
                        }
                        ReceivedInput::Dispatch(dispatch) => {
                            let revision = self.machine.view().revision;
                            Self::complete(
                                &self.events,
                                dispatch.command.id,
                                dispatch.reply,
                                Err(CommandError::Disconnected),
                                revision,
                            );
                            effect = Effect::Receive(deadline);
                            continue;
                        }
                        ReceivedInput::Machine(input) => input,
                    }
                }
                Effect::Complete(id, result) => {
                    self.publish();
                    if let Some(reply) = self.replies.remove(&id) {
                        let revision = self.machine.view().revision;
                        Self::complete(&self.events, id, reply, result, revision);
                    }
                    effect = self.machine.next_effect(started.elapsed());
                    continue;
                }
                Effect::Stop => break,
            };
            effect = self
                .machine
                .input_from(generation, started.elapsed(), input)
                .expect("inputs in this loop belong to the current attempt");
        }

        if let Some(link) = active {
            let result = self.release(link, Instant::now() + CLOSE_TIMEOUT).await;
            if let Input::CleanupFailed(_) = result {
                self.machine.input(started.elapsed(), result);
            }
        }
        self.publish();
        self.commands.close();
        let generation = self.machine.view().generation;
        let revision = self.machine.view().revision;
        while let Ok(dispatch) = self.commands.try_recv() {
            Self::complete(
                &self.events,
                dispatch.command.id,
                dispatch.reply,
                Err(
                    if dispatch.generation == generation && generation > last_disconnected {
                        self.machine.terminal_command_error(dispatch.command.id)
                    } else {
                        CommandError::Disconnected
                    },
                ),
                revision,
            );
        }
        for (id, reply) in std::mem::take(&mut self.replies) {
            Self::complete(
                &self.events,
                id,
                reply,
                Err(self.machine.terminal_command_error(id)),
                revision,
            );
        }
    }

    async fn release(&self, link: ActiveLink, deadline: Instant) -> Input {
        if link.close(deadline).await.is_err() {
            let error = SessionError::Timeout(IoStage::Close);
            let _ = self.events.send(SessionEvent::CleanupFailed(error));
            Input::CleanupFailed(error)
        } else {
            Input::Released
        }
    }

    fn finish_disconnected_commands(
        &mut self,
        interrupted_commands: Vec<(CommandId, CommandError)>,
    ) {
        // Only the contracts named in `interrupted_commands` (a partial preset
        // and the A3955 Immersive Experience write) keep a typed terminal
        // error across an internal reconnect. Every other pending reply keeps
        // the original Disconnected result.
        let revision = self.machine.view().revision;
        for (id, reply) in std::mem::take(&mut self.replies) {
            let error = interrupted_commands
                .iter()
                .find_map(|(interrupted, error)| (*interrupted == id).then(|| error.clone()))
                .unwrap_or(CommandError::Disconnected);
            Self::complete(&self.events, id, reply, Err(error), revision);
        }
        while let Ok(dispatch) = self.commands.try_recv() {
            Self::complete(
                &self.events,
                dispatch.command.id,
                dispatch.reply,
                Err(CommandError::Disconnected),
                revision,
            );
        }
    }

    fn complete(
        events: &broadcast::Sender<SessionEvent>,
        id: CommandId,
        reply: PendingReply,
        result: CommandResult,
        revision: u64,
    ) {
        let PendingReply {
            result: sender,
            _slot: slot,
            probe_capture: _,
        } = reply;
        drop(slot);
        // The submitter and the event subscribers each receive the outcome. The submitter also learns the
        // revision of the view the outcome was completed on, captured at this same point.
        let _ = sender.send((result.clone(), revision));
        let _ = events.send(SessionEvent::CommandCompleted {
            id,
            result: result.map_err(CommandError::without_admission),
        });
    }

    fn publish(&self) {
        let next = self.machine.view();
        // The masked peer list is part of the view, so a new list always moves
        // the revision and every subscriber sees one consistent snapshot.
        if self.view.borrow().revision == next.revision {
            return;
        }
        let view = Arc::new(next);
        self.view.send_replace(Arc::clone(&view));
        let _ = self.events.send(SessionEvent::ViewChanged(view));
    }
}

struct ActiveLink {
    tx: Box<dyn LinkTx>,
    received: mpsc::Receiver<Received>,
    receive_order: Arc<AtomicU64>,
    reader: JoinHandle<()>,
}

impl ActiveLink {
    fn new(
        link: Box<dyn TransportLink>,
        events: broadcast::Sender<SessionEvent>,
        decoder: CaptureDecoder,
    ) -> Self {
        let (tx, rx) = link.split();
        let (frames, received) = mpsc::channel(16);
        let receive_order = Arc::new(AtomicU64::new(0));
        let reader = tokio::spawn(read_link(
            rx,
            frames,
            Arc::clone(&receive_order),
            events,
            decoder,
        ));
        Self {
            tx,
            received,
            receive_order,
            reader,
        }
    }

    async fn close(self, deadline: Instant) -> Result<(), tokio::time::error::Elapsed> {
        let Self {
            mut tx,
            received,
            reader,
            ..
        } = self;
        drop(received);
        let result = timeout_at(deadline, tx.close()).await;
        drop(tx);
        reader.abort();
        let _ = reader.await;
        result
    }
}

async fn until_close<T>(
    close: &mut watch::Receiver<bool>,
    operation: impl Future<Output = Result<T, SessionError>>,
) -> Result<T, SessionError> {
    tokio::select! {
        biased;
        _ = close.wait_for(|requested| *requested) => Err(SessionError::Closed),
        result = operation => result,
    }
}

struct ReceivedFrame {
    frame: Frame,
    first_read: u64,
}

/// One event of the ordered inbound stream of a link.
///
/// Frames, rejected frames and the terminal transport error share one channel
/// so their order is preserved; a diagnostic probe can attribute a checksum
/// rejection inside its own reply window.
enum Received {
    Frame(ReceivedFrame),
    Rejected(DecodeError),
    Failed(TransportError),
}

async fn read_link(
    mut rx: Box<dyn LinkRx>,
    frames: mpsc::Sender<Received>,
    receive_order: Arc<AtomicU64>,
    events: broadcast::Sender<SessionEvent>,
    mut decoder: CaptureDecoder,
) {
    let mut partial_start = None;
    loop {
        let chunk = match rx.recv().await {
            Ok(chunk) => chunk,
            Err(error) => {
                let _ = frames.send(Received::Failed(error)).await;
                return;
            }
        };
        let current_read = receive_order.fetch_add(1, Ordering::SeqCst) + 1;
        let mut first_read = partial_start.take().unwrap_or(current_read);
        decoder.push(&chunk);
        loop {
            match decoder.next_frame() {
                Ok(Some(frame)) => {
                    if frames
                        .send(Received::Frame(ReceivedFrame { frame, first_read }))
                        .await
                        .is_err()
                    {
                        return;
                    }
                }
                Ok(None) => {
                    // A frame that spans reads keeps the order of its first bytes.
                    partial_start = decoder.has_pending_bytes().then_some(first_read);
                    break;
                }
                Err(error) => {
                    let _ = events.send(SessionEvent::FrameRejected(error));
                    if frames.send(Received::Rejected(error)).await.is_err() {
                        return;
                    }
                }
            }
            first_read = current_read;
        }
    }
}

/// Waits for the next published live-equalizer value.
///
/// Once the handle is gone no further values can arrive, and this future
/// never completes, so the loop keeps waiting on frames and commands instead
/// of spinning on the closed channel.
async fn next_live_eq(live_eq: &mut watch::Receiver<Option<LiveEq>>) -> Option<LiveEq> {
    if live_eq.changed().await.is_err() {
        std::future::pending::<()>().await;
    }
    *live_eq.borrow_and_update()
}

async fn receive_input(
    frames: &mut mpsc::Receiver<Received>,
    deadline: Option<Instant>,
) -> Result<Input, SessionError> {
    let receive = async {
        let received = frames
            .recv()
            .await
            .unwrap_or(Received::Failed(TransportError::Closed));
        match received {
            Received::Frame(ReceivedFrame { frame, first_read }) => {
                Ok(Input::Frame { frame, first_read })
            }
            Received::Rejected(error) => Ok(Input::FrameRejected(error)),
            Received::Failed(error) => Err(transport_error(IoStage::Receive, error)),
        }
    };
    if let Some(deadline) = deadline {
        match timeout_at(deadline, receive).await {
            Ok(result) => result,
            Err(_) => Ok(Input::TimerElapsed),
        }
    } else {
        receive.await
    }
}

fn transport_error(stage: IoStage, error: TransportError) -> SessionError {
    SessionError::Transport { stage, error }
}

fn terminal_input(error: SessionError) -> Input {
    if error == SessionError::Closed {
        Input::Close
    } else {
        Input::Failed(error)
    }
}
