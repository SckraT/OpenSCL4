//! The `SessionMachine` implementation: state transitions, effects and command handling.

use std::{collections::VecDeque, sync::Arc, time::Duration};

use openscl4_diagnostics::{ProbeResult, probe};
use openscl4_models::{
    AutoStopTimer, DUAL_CONNECTIONS_CONNECT_COMMAND, DUAL_CONNECTIONS_DISCONNECT_COMMAND,
    DUAL_CONNECTIONS_FORGET_COMMAND, DUAL_CONNECTIONS_PEERS_COMMAND, DeviceState,
    DualConnectionsPeer, DualConnectionsPeers, ExtendedSoundModeSetting, IDENTITY_COMMAND,
    LDAC_STATE_COMMAND, ModelDriver, ModelError, PeerId, STATE_COMMAND,
    d1301::{self, D1301Setting},
    decode_identity_firmware, decode_ldac_state, registry,
};
use openscl4_protocol::{ChecksumKind, DecodeError, Direction, Frame};
use openscl4_transport::TransportError;

use crate::machine::{
    ActiveAux, ActiveProbe, ActiveWrite, AuxExpected, AuxRead, AuxRequest, AuxStage, CLOSE_TIMEOUT,
    CONNECT_TIMEOUT, ConnectionState, EQ_WRITE_INTERVAL, Effect, Input,
    MULTI_RESPONSE_PACKET_TIMEOUT, MULTI_RESPONSE_TIMEOUT, PEER_ACTION_CONFIRM_TIMEOUT,
    PEER_ACTION_POLL_INTERVAL, POWER_OFF_LINK_END_TIMEOUT, PeerAction, PeerActionKind,
    PeerActionStart, PeerSync, PeerSyncCompletion, PendingEq, QueuedCommand, READ_BACK_INTERVAL,
    RECOVERY_WINDOW, REPLY_TIMEOUT, RETRY_INTERVAL, ReconnectPolicy, Recovery, SEND_TIMEOUT,
    SessionMachine, SessionView, SyncExtras, TARGETED_CONFIRMATION_TIMEOUT, UnidentifiedReason,
    UnidentifiedState, WriteStage, is_link_end, parse_flag_body, preserve_extra_state, retryable,
    write_failure,
};
use crate::{
    AlarmChange, CommandError, CommandId, CommandOutcome, IoStage, SessionCommand, SessionError,
    WriteTarget, command::Confirmation, command::ExpectedValues, command::WriteStep,
};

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
