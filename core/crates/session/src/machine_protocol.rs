//! The `SessionMachine` protocol implementation: peer actions, writes and targeted operations.

use std::time::Duration;

use openscl4_models::{
    AutoStopTimer, DUAL_CONNECTIONS_FORGET_COMMAND, DUAL_CONNECTIONS_PEERS_COMMAND, DeviceState,
    DualConnectionsPeers, ModelDriver, ModelError, PeerCommandBody, PeerId,
    d1301::{self, D1301Setting},
};
use openscl4_protocol::Frame;

use crate::machine::{
    ActiveAux, ActiveWrite, AuxExpected, AuxRead, AuxRequest, AuxStage, ConnectionState,
    EQ_WRITE_INTERVAL, Effect, MULTI_RESPONSE_PACKET_TIMEOUT, MULTI_RESPONSE_TIMEOUT,
    PEER_ACTION_CONFIRM_TIMEOUT, PEER_ACTION_POLL_INTERVAL, POWER_OFF_LINK_END_TIMEOUT, PeerAction,
    PeerActionKind, PeerSync, PeerSyncCompletion, READ_BACK_INTERVAL, SEND_TIMEOUT, SessionMachine,
    TARGETED_CONFIRMATION_TIMEOUT, UnidentifiedState, WriteStage, parse_flag_body,
    peers::{PageUpdate, PeerConnection, PeerPages, PeerRemoval},
    preserve_extra_state, write_failure,
};
use crate::{
    AlarmChange, CommandError, CommandId, CommandOutcome, IoStage, SessionError, WriteTarget,
    command::ExpectedValues, command::WriteStep,
};

impl SessionMachine {
    /// Starts a peer-list read for a confirmed state that enables multipoint.
    ///
    /// A startup or toggle read follows a confirmed change of the multipoint
    /// session, so the previous list belongs to the session that just ended or
    /// started and is dropped instead of being published with the new state.
    /// A connect/disconnect pre-read changes nothing on the device yet: the last
    /// confirmed list stays published for display. A complete fresh list
    /// replaces it as soon as every page arrives.
    /// A write that confirmed the enabling flag is completed by the read's
    /// outcome: the fresh list once every page arrived, or the confirmed state
    /// with no list when the shared deadline expires first. The read of a peer
    /// action is bounded by the action's confirmation deadline instead of the
    /// standalone multi-response window.
    pub(super) fn begin_peer_sync(
        &mut self,
        now: Duration,
        model: ModelDriver,
        state: DeviceState,
        completion: PeerSyncCompletion,
        deadline: Duration,
    ) -> Effect {
        if !matches!(
            completion,
            PeerSyncCompletion::PeerActionPrep { .. } | PeerSyncCompletion::Refresh(_)
        ) {
            self.drop_peer_list();
        }
        if self.view.peer_read_requires_reconnect || now >= deadline {
            return self.finish_peer_sync_timeout(now, state, completion);
        }
        self.peer_sync = Some(PeerSync {
            model,
            state,
            deadline,
            pages: PeerPages::new(),
            completion,
        });
        self.limit_to_peer_deadline(Effect::read(now, DUAL_CONNECTIONS_PEERS_COMMAND))
    }

    /// Only a new, incomplete page earns another packet window. The
    /// absolute deadline belongs to the whole read, including any polls.
    pub(super) fn on_peer_list_frame(
        &mut self,
        now: Duration,
        frame: Frame,
        first_read: u64,
    ) -> Effect {
        if first_read <= self.receive_cutoff || frame.command != DUAL_CONNECTIONS_PEERS_COMMAND {
            return self.next_effect(now);
        }
        let Some(sync) = self.peer_sync.as_mut() else {
            return self.next_effect(now);
        };
        match sync.pages.accept(sync.model, &frame.body) {
            PageUpdate::Ignored => self.next_effect(now),
            PageUpdate::Accepted => {
                let extended = self
                    .reply_deadline
                    .unwrap_or(now)
                    .saturating_add(MULTI_RESPONSE_PACKET_TIMEOUT);
                self.reply_deadline = Some(extended.min(sync.deadline));
                self.next_effect(now)
            }
            PageUpdate::Complete(list) => self.finish_peer_sync(now, list),
        }
    }

    /// The forget acknowledgement only triggers the verification read.
    pub(super) fn on_peer_action_frame(
        &mut self,
        now: Duration,
        frame: Frame,
        first_read: u64,
    ) -> Effect {
        if first_read <= self.receive_cutoff || frame.command != DUAL_CONNECTIONS_FORGET_COMMAND {
            return self.next_effect(now);
        }
        let Some(action) = self.peer_action.take() else {
            return self.next_effect(now);
        };
        let PeerActionKind::Forget(removal) = action.kind else {
            self.peer_action = Some(action);
            return self.next_effect(now);
        };
        self.read_after_forget(now, action.id, removal)
    }

    /// With or without an acknowledgement, check the selected identity
    /// and all neighbours against the next complete read.
    pub(super) fn read_after_forget(
        &mut self,
        now: Duration,
        id: CommandId,
        removal: PeerRemoval,
    ) -> Effect {
        self.reply_deadline = None;
        let ConnectionState::Ready(state) = self.view.connection else {
            return Effect::Complete(
                id,
                Err(CommandError::Unconfirmed(SessionError::Timeout(
                    IoStage::Receive,
                ))),
            );
        };
        self.begin_peer_sync(
            now,
            state.model,
            state,
            PeerSyncCompletion::Forget { id, removal },
            now + MULTI_RESPONSE_TIMEOUT,
        )
    }

    /// Even a list that refuses or defers a command is a fresh snapshot.
    fn finish_peer_sync(&mut self, now: Duration, list: DualConnectionsPeers) -> Effect {
        let Some(sync) = self.peer_sync.take() else {
            return self.next_effect(now);
        };
        self.publish_peer_list(list.clone());
        self.transition(ConnectionState::Ready(sync.state));
        match sync.completion {
            PeerSyncCompletion::Startup => self.next_effect(now),
            PeerSyncCompletion::Refresh(id) | PeerSyncCompletion::Toggle(id) => {
                Effect::Complete(id, Ok(CommandOutcome::Applied(sync.state)))
            }
            PeerSyncCompletion::Forget { id, removal } => Effect::Complete(
                id,
                removal
                    .verify(&list)
                    .map(|()| CommandOutcome::Applied(sync.state)),
            ),
            PeerSyncCompletion::PeerAction { id, change } => match change.confirmed(&list) {
                Ok(true) => Effect::Complete(id, Ok(CommandOutcome::Applied(sync.state))),
                Err(error) => Effect::Complete(id, Err(error)),
                Ok(false) if now < sync.deadline => {
                    // A complete read can be polled again. An unanswered
                    // read cannot, because the protocol has no request ID.
                    self.reply_deadline =
                        Some((now + PEER_ACTION_POLL_INTERVAL).min(sync.deadline));
                    self.peer_sync = Some(sync);
                    self.next_effect(now)
                }
                Ok(false) => Effect::Complete(
                    id,
                    Err(CommandError::Unconfirmed(SessionError::Timeout(
                        IoStage::Receive,
                    ))),
                ),
            },
            PeerSyncCompletion::PeerActionPrep { id, change } => match change.prepare(&list) {
                Ok(None) => Effect::Complete(id, Ok(CommandOutcome::AlreadyInState(sync.state))),
                Err(error) => Effect::Complete(id, Err(error)),
                Ok(Some(body)) => self.send_peer_action(
                    now,
                    id,
                    PeerActionKind::Connection(change),
                    body,
                    sync.deadline,
                ),
            },
        }
    }

    /// Abandons an incomplete peer-list read at its shared deadline.
    pub(super) fn finish_peer_sync_timeout(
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
            PeerSyncCompletion::Refresh(id) | PeerSyncCompletion::PeerActionPrep { id, .. } => {
                Effect::Complete(
                    id,
                    Err(CommandError::ReadTimeout(SessionError::Timeout(
                        IoStage::Receive,
                    ))),
                )
            }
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

    /// Check membership at dispatch. The fresh pre-read decides whether to
    /// send the frame and shares its deadline with the confirmation polls.
    pub(super) fn begin_peer_connection(
        &mut self,
        now: Duration,
        id: CommandId,
        change: PeerConnection,
        device: DeviceState,
    ) -> Effect {
        let Some(list) = self.peer_list.as_ref() else {
            return Effect::Complete(id, Err(CommandError::PeerListUnavailable));
        };
        if list.slot_of(change.peer()).is_none() {
            return Effect::Complete(id, Err(CommandError::PeerListChanged));
        }
        self.begin_peer_sync(
            now,
            device.model,
            device,
            PeerSyncCompletion::PeerActionPrep { id, change },
            now + PEER_ACTION_CONFIRM_TIMEOUT,
        )
    }

    /// Forget is sent directly from the list confirmed at dispatch.
    pub(super) fn begin_peer_forget(
        &mut self,
        now: Duration,
        id: CommandId,
        peer: PeerId,
    ) -> Effect {
        let Some(list) = self.peer_list.as_ref() else {
            return Effect::Complete(id, Err(CommandError::PeerListUnavailable));
        };
        match PeerRemoval::prepare(list, peer) {
            Ok((removal, body)) => self.send_peer_action(
                now,
                id,
                PeerActionKind::Forget(removal),
                body,
                now + PEER_ACTION_CONFIRM_TIMEOUT,
            ),
            Err(error) => Effect::Complete(id, Err(error)),
        }
    }

    fn send_peer_action(
        &mut self,
        now: Duration,
        id: CommandId,
        kind: PeerActionKind,
        body: PeerCommandBody,
        deadline: Duration,
    ) -> Effect {
        let command = match kind {
            PeerActionKind::Connection(change) => change.command(),
            PeerActionKind::Forget(_) => DUAL_CONNECTIONS_FORGET_COMMAND,
        };
        self.peer_action = Some(PeerAction {
            id,
            kind,
            sent: false,
            deadline,
        });
        Effect::request(now, command, body.into_frame_body().to_vec())
    }

    /// Publishes a read-only view of an unidentified device.
    ///
    /// The view carries the safe model code and reason for the page; no typed
    /// command is accepted and only the sanitized frame capture stays usable.
    pub(super) fn unidentified(&mut self, now: Duration, state: UnidentifiedState) -> Effect {
        // A read-only connection cannot recover a confirmed snapshot by retrying.
        self.recovery = None;
        self.transition(ConnectionState::Unidentified(state));
        self.next_effect(now)
    }

    pub(super) fn send_write(&mut self, now: Duration, write: ActiveWrite, body: &[u8]) -> Effect {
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
                    expected: resolved.expected,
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
                // A submitted acknowledgement-only write needs an attributable
                // ACK. A live equalizer value can still be sent and holds its
                // slot until the deadline when matching ACKs are ambiguous.
                if self.acknowledgement_is_ambiguous(&write)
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

    /// The wire command of the write request currently awaiting an ACK.
    fn pending_ack_command(write: &ActiveWrite) -> Option<[u8; 2]> {
        write
            .requests
            .get(write.next_request)
            .and_then(WriteStep::command)
    }

    /// Whether the write's pending acknowledgement shares a command whose
    /// earlier empty acknowledgement timed out on this connection.
    ///
    /// Old empty ACKs cannot advance any later write on this connection.
    pub(super) fn acknowledgement_is_ambiguous(&self, write: &ActiveWrite) -> bool {
        Self::pending_ack_command(write)
            .is_some_and(|command| self.ambiguous_ack_commands.contains(&command))
    }

    /// Records the write's pending command as leaving an unattributed empty
    /// acknowledgement on this connection.
    pub(super) fn mark_acknowledgement_ambiguous(&mut self, write: &ActiveWrite) {
        if let Some(command) = Self::pending_ack_command(write)
            && !self.ambiguous_ack_commands.contains(&command)
        {
            self.ambiguous_ack_commands.push(command);
        }
    }

    /// Handles the acknowledgement of the request currently awaiting one.
    pub(super) fn ack_write(&mut self, now: Duration, write: ActiveWrite) -> Effect {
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

    pub(super) fn read_back(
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

    pub(super) fn observe_write(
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
        if write.target.matches(state, write.expected) {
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
    pub(super) fn confirm_step(
        &mut self,
        now: Duration,
        write: ActiveWrite,
        body: &[u8],
    ) -> Effect {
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
        write.expected.spatial_audio = resolved.expected.spatial_audio;
        self.active = Some(ActiveWrite {
            stage: WriteStage::Ack,
            ..write
        });
        Effect::request(now, command, request_body)
    }

    pub(super) fn finish_write(
        &mut self,
        now: Duration,
        write: ActiveWrite,
        state: DeviceState,
    ) -> Effect {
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

        if !write.target.matches(state, write.expected) {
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
            self.active = Some(ActiveWrite::start(
                write.id,
                write.model,
                target,
                Some(rest),
                Some(state),
            ));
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
    pub(super) fn observe_targeted(
        &mut self,
        now: Duration,
        write: ActiveWrite,
        body: &[u8],
    ) -> Effect {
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
    pub(super) fn finish_targeted(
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
        if write.target.matches(state, write.expected) {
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
    pub(super) fn reject_targeted_snapshot(&mut self, write: ActiveWrite) -> Effect {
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

    pub(super) fn reject_targeted(&mut self, write: ActiveWrite) -> Effect {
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
    pub(super) fn continue_live_eq(&mut self, now: Duration) -> Effect {
        if let Some(pending) = &mut self.pending_eq {
            pending.ready_at = pending.ready_at.max(now + EQ_WRITE_INTERVAL);
        }
        self.next_effect(now)
    }

    /// The reply deadline a sent request waits for.
    ///
    /// A confirming targeted read keeps the deadline captured on its first
    /// request, so retries stay inside one bounded window.
    pub(super) fn reply_deadline_for(&mut self, timeout: Duration) -> Duration {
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
    pub(super) fn aux_read_current(
        &mut self,
        now: Duration,
        aux: ActiveAux,
        body: &[u8],
    ) -> Effect {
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
    pub(super) fn aux_read_back(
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
    pub(super) fn aux_observe(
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
    pub(super) fn handle_aux_timeout(&mut self, now: Duration, aux: ActiveAux) -> Effect {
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

    pub(super) fn mark_write_attempt(&mut self) {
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
}
