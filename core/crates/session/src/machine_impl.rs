//! The `SessionMachine` implementation: state transitions, effects and command handling.

use std::{collections::VecDeque, sync::Arc, time::Duration};

use openscl4_diagnostics::{ProbeResult, probe};
use openscl4_models::{
    DeviceState, DualConnectionsPeer, DualConnectionsPeers, ExtendedSoundModeSetting,
    IDENTITY_COMMAND, LDAC_STATE_COMMAND, ModelDriver, ModelError, STATE_COMMAND,
    d1301::D1301Setting, decode_identity_firmware, decode_ldac_state, registry,
};
use openscl4_protocol::{ChecksumKind, DecodeError, Direction, Frame};
use openscl4_transport::TransportError;

use crate::machine::{
    ActiveAux, ActiveProbe, ActiveWrite, AuxRequest, AuxStage, CLOSE_TIMEOUT, CONNECT_TIMEOUT,
    ConnectionState, EQ_WRITE_INTERVAL, Effect, Input, MULTI_RESPONSE_PACKET_TIMEOUT,
    MULTI_RESPONSE_TIMEOUT, PeerActionKind, PeerActionStart, PeerSync, PeerSyncCompletion,
    PendingEq, QueuedCommand, RECOVERY_WINDOW, REPLY_TIMEOUT, RETRY_INTERVAL, ReconnectPolicy,
    Recovery, SessionMachine, SessionView, SyncExtras, TARGETED_CONFIRMATION_TIMEOUT,
    UnidentifiedReason, UnidentifiedState, WriteStage, is_link_end, retryable,
};
use crate::{
    CommandError, CommandId, CommandOutcome, IoStage, SessionCommand, SessionError, WriteTarget,
    command::Confirmation, command::WriteStep,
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
                peer_read_requires_reconnect: false,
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
            peer_action: None,
            ambiguous_ack_commands: Vec::new(),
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
    pub(super) fn publish_peer_list(&mut self, list: DualConnectionsPeers) {
        let peers: Arc<[DualConnectionsPeer]> = list.peers().into();
        let changed = self.view.peers.as_deref() != Some(peers.as_ref());
        self.peer_list = Some(list);
        self.view.peers = Some(peers);
        if changed {
            self.view.revision += 1;
        }
    }

    /// Drops the peer list of the ended multipoint session.
    pub(super) fn drop_peer_list(&mut self) {
        self.peer_list = None;
        if self.view.peers.is_some() {
            self.view.peers = None;
            self.view.revision += 1;
        }
    }

    pub fn open(&mut self, now: Duration) -> Effect {
        self.view.generation += 1;
        self.view.peer_read_requires_reconnect = false;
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
                // A new connection cannot receive the acknowledgement of a
                // request sent on the previous one.
                self.ambiguous_ack_commands.clear();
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
            if self.view.peer_read_requires_reconnect
                && matches!(
                    command.command,
                    SessionCommand::RefreshPeers
                        | SessionCommand::ForgetPeer { .. }
                        | SessionCommand::ConnectPeer { .. }
                        | SessionCommand::DisconnectPeer { .. }
                )
            {
                return Effect::Complete(command.id, Err(CommandError::PeerListUnavailable));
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
            if command.command == SessionCommand::RefreshPeers {
                if device.dual_connections_enabled() == Some(true) {
                    return self.begin_peer_sync(
                        now,
                        device.model,
                        device,
                        PeerSyncCompletion::Refresh(command.id),
                        now + MULTI_RESPONSE_TIMEOUT,
                    );
                }
                return Effect::Complete(command.id, Err(CommandError::PeerListUnavailable));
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
                SessionCommand::SetAirplaneMode(automatic) => {
                    (WriteTarget::AirplaneMode(automatic), None)
                }
                SessionCommand::SetSoundModeStrength(setting) => {
                    (WriteTarget::SoundModeStrength(setting), None)
                }
                SessionCommand::SetA3909CustomPreset(setting) => {
                    (WriteTarget::A3909CustomPreset(setting), None)
                }
                SessionCommand::SetManagedSoundMode(write) => {
                    (WriteTarget::ManagedSoundMode(write), None)
                }
                SessionCommand::SetAmbientSoundMode(mode) => (WriteTarget::AmbientMode(mode), None),
                SessionCommand::SetAmbientNoiseCancelingMode(mode) => {
                    (WriteTarget::AmbientNoiseCancelingMode(mode), None)
                }
                SessionCommand::SetAmbientCustomNoiseCanceling(level) => {
                    (WriteTarget::AmbientCustomNoiseCanceling(level), None)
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
                SessionCommand::RefreshPeers => {
                    unreachable!("refresh peers is resolved before a write")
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
            if write.stage == WriteStage::Ack && write.leaves_ambiguous_ack() {
                self.mark_acknowledgement_ambiguous(&write);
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
                PeerActionKind::Forget {
                    peer,
                    position,
                    expected,
                } => {
                    if let ConnectionState::Ready(state) = self.view.connection {
                        return self.begin_peer_sync(
                            now,
                            state.model,
                            state,
                            PeerSyncCompletion::Forget {
                                id: action.id,
                                peer,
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
            self.view.peer_read_requires_reconnect |= !complete;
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
            interrupted_commands: Vec::new(),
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
                        && !self.acknowledgement_is_ambiguous(&write) =>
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
    pub(super) fn apply_evidence(&self, state: DeviceState) -> DeviceState {
        let state = match self.identity_firmware {
            Some(firmware) => state.with_identity_firmware(firmware),
            None => state,
        };
        match self.ldac {
            Some(ldac) => state.with_ldac(ldac),
            None => state,
        }
    }

    /// The typed failure of an accepted command when the connection ends with
    /// `failure`.
    ///
    /// The established EOF contract reports a lost link as
    /// [`CommandError::Disconnected`], except for the P40i Immersive
    /// Experience action: its ACK-only write keeps
    /// [`CommandError::Unconfirmed`] with the exact failure after a possible
    /// transmission. For failures other than a disconnected transport, only
    /// evidence that the operation may have reached the device turns the
    /// failure into `Unconfirmed`; other causes keep their typed session or
    /// model failure.
    fn command_error_for(&self, id: CommandId, failure: SessionError) -> CommandError {
        let write = self.active.clone().filter(|write| write.id == Some(id));
        let may_have_written = write.as_ref().is_some_and(|write| write.may_have_written);
        let unconfirmed_link_loss = write
            .as_ref()
            .is_some_and(ActiveWrite::link_loss_keeps_unconfirmed);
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
        ) && !unconfirmed_link_loss
        {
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

    pub fn terminal_command_error(&self, id: CommandId) -> CommandError {
        let failure = match self.view.connection {
            ConnectionState::Failed(error) => error,
            _ => SessionError::Closed,
        };
        self.command_error_for(id, failure)
    }

    /// The typed terminal errors the runner must preserve when internal
    /// recovery clears in-flight state before completing pending replies.
    ///
    /// Only the existing partial-preset contract and the A3955 Immersive
    /// Experience write contract keep an error other than the runner's
    /// original `Disconnected` completion. Peer, auxiliary and other write
    /// operations are still cleared here but complete `Disconnected` as before.
    fn interrupted_commands(&self, error: SessionError) -> Vec<(CommandId, CommandError)> {
        let Some(write) = self.active.as_ref() else {
            return Vec::new();
        };
        let Some(id) = write.id else {
            return Vec::new();
        };
        if let Some(partial) = write.clone().interrupted_preset(error) {
            return vec![(id, partial)];
        }
        if write.link_loss_keeps_unconfirmed() {
            return vec![(id, CommandError::Unconfirmed(error))];
        }
        Vec::new()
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
            let interrupted_commands = self.interrupted_commands(error);
            self.active = None;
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
                interrupted_commands,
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
    pub(super) fn limit_to_peer_deadline(&self, mut effect: Effect) -> Effect {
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

    pub(super) fn transition(&mut self, connection: ConnectionState) {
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
