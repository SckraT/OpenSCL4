//! The pilot's device-settings binding: buttons, LDAC, case features and prompt language, multipoint and
//! remembered sources.
//!
//! The binding publishes only what the session confirms and submits every change as a typed
//! [`SessionCommand`]. Capabilities and availability come from the core's `ModelDriver::capabilities()` and the
//! confirmed [`DeviceState`], never from a pilot-local table: a model that does not register a setting gets no
//! control, and a state that cannot confirm a write gets no control that would be refused anyway. A setting the
//! state reports but cannot confirm as a write (LDAC with one earbud, the shared client's `ReadOnly` rule) stays
//! visible with its confirmed value and the reason, and a submission that is still refused is shown with its
//! typed dispatch or command error.
//!
//! Multipoint sources are addressed by their opaque [`PeerId`]. The window sees a session-local source ordinal
//! that stays with the peer identity when the device reorders its list; the ordinal never encodes an address,
//! a name or a position, and the command resolves the identity from the confirmed list before dispatch.
//!
//! The binding is deliberately separate from [`super::connection`] (which publishes the confirmed snapshot)
//! and [`super::audio`] (which owns the sound-mode and equalizer actions): each one is the only pilot path to
//! its settings, and all of them share the same session handle and generation. The command completion contract
//! itself is shared with the audio binding in [`super::commands`].

use openscl4_models::{CaseFeatures, CaseLanguage, DISABLED_ACTION};
use openscl4_session::{
    A3954_BUTTONS, ButtonAction, ConnectionState, DeviceState, DispatchError,
    DoublePressConfiguration, DualConnectionsPeer, FamilyButton, PeerId, SessionCommand,
    SessionHandle, SessionView,
};
use openscq30_i18n::Translate;
use openscq30_lib::client::availability::{self, AvailabilityReason, SettingAvailability};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    Dispatch, Event,
    commands::{self, End, Operation, Outcome},
    ui::{
        PilotButtonRow, PilotCaseLanguage, PilotOutcome, PilotSettings, PilotSourceRow, PilotWindow,
    },
};

/// Which part of this binding an action or its result belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Area {
    Buttons,
    Ldac,
    CaseFeatures,
    CaseLanguage,
    Connections,
    Sources,
    /// A row the shared catalog translated into its typed command.
    Catalog,
}

/// One finished action, as the window needs it.
pub(super) struct Report {
    pub(super) area: Area,
    /// The connection generation the action was accepted for.
    pub(super) generation: u64,
    /// The confirmed snapshot revision the session had when the command completed.
    pub(super) snapshot_revision: u64,
    pub(super) end: End,
}

/// Why the card cannot submit a settings change right now.
///
/// The reason is published as its stable code, so the card can show why its controls are unavailable instead
/// of silently dropping a submission or hiding the section.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BlockedReason {
    /// No session exists for the selected profile (before the open, or after a failed open).
    NoSession,
    /// The session connected but did not confirm the selected profile for this connection.
    ProfileUnconfirmed,
    /// The session identified a device it only reads: its identity or state is not recognized.
    ReadOnly,
    /// The link is lost and the session is recovering it.
    Recovering,
    /// The link is lost and the session is not recovering it.
    Disconnected,
    /// The session has not confirmed a synchronized state yet.
    NotReady,
}

impl BlockedReason {
    /// The stable code the card shows.
    const fn code(self) -> &'static str {
        match self {
            Self::NoSession => "Connection::NoSession",
            Self::ProfileUnconfirmed => "Profile::Unconfirmed",
            Self::ReadOnly => "Connection::ReadOnly",
            Self::Recovering => "Connection::Recovering",
            Self::Disconnected => "Connection::Disconnected",
            Self::NotReady => "Connection::NotReady",
        }
    }
}

/// A submission this binding refused before the session saw it.
///
/// These are the binding's own admissions (a control used while the card is blocked or busy), kept as typed
/// values instead of formatted strings so a renamed variant changes its code here alone.
#[derive(Clone, Copy)]
enum Refusal {
    Busy,
    Blocked(BlockedReason),
    /// The source list no longer holds the ordinal the window selected.
    StaleSource,
    /// The confirmed state does not report the charging case's prompt language, so no write could be confirmed.
    CaseLanguageUnavailable,
    /// The session refused the command in its own admission before it entered the queue.
    Dispatch(DispatchError),
}

impl Refusal {
    /// The stable code the card shows.
    fn code(self) -> String {
        match self {
            Self::Busy => "Rejected(Busy)".to_string(),
            Self::Blocked(reason) => format!("Rejected({})", reason.code()),
            Self::StaleSource => "Rejected(StaleSource)".to_string(),
            Self::CaseLanguageUnavailable => "Rejected(CaseLanguageUnavailable)".to_string(),
            Self::Dispatch(error) => commands::dispatch_code(error),
        }
    }
}

/// One source of the confirmed multipoint list: its opaque identity, the session-local ordinal the window
/// shows, and its confirmed connection flag.
struct PeerSlot {
    id: PeerId,
    handle: i32,
    connected: bool,
}

/// The buttons, LDAC, case-feature, multipoint and source actions of the open session.
pub(super) struct SettingsBinding {
    /// The open session, while the lifecycle worker has one.
    handle: Option<SessionHandle>,
    /// The attempt the handle belongs to, so a report of a closed session is ignored.
    epoch: u64,
    /// The connection generation of the latest session snapshot shown by the card.
    generation: u64,
    /// Whether the session confirmed the selected profile for this connection.
    profile_ready: bool,
    /// Whether the shown connection is ready to accept writes.
    connection_ready: bool,
    /// Why the card cannot submit settings changes right now.
    blocked: Option<BlockedReason>,
    /// The last confirmed device state, kept through a lost link.
    confirmed: Option<DeviceState>,
    /// The confirmed multipoint sources, in the order the device reported them.
    sources: Vec<PeerSlot>,
    /// Whether the current session view publishes a confirmed source list.
    ///
    /// A peer action drops the list while it re-reads it, and a list that cannot be read stays unavailable.
    /// The remembered ordinals are kept across such a gap, so a source the device reports again keeps the
    /// ordinal the window showed instead of looking like a new source.
    peers_published: bool,
    /// The next session-local source ordinal. It is unique within one session and never a device identifier.
    next_source: i32,
    /// The discrete operation in flight and the connection generation it belongs to.
    operation: Option<Operation<Area>>,
    /// The revision of the confirmed snapshot the card shows.
    snapshot_revision: u64,
    busy: bool,
    waiting: Option<tokio::task::JoinHandle<()>>,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
    outcome: Outcome,
}

impl SettingsBinding {
    pub(super) fn new(runtime: tokio::runtime::Handle, dispatch: Dispatch) -> Self {
        Self {
            handle: None,
            epoch: 0,
            generation: 0,
            profile_ready: false,
            connection_ready: false,
            blocked: Some(BlockedReason::NoSession),
            confirmed: None,
            sources: Vec::new(),
            peers_published: false,
            next_source: 0,
            operation: None,
            snapshot_revision: 0,
            busy: false,
            waiting: None,
            runtime,
            dispatch,
            outcome: Outcome::default(),
        }
    }

    /// Takes the handle of the session the lifecycle worker just opened.
    pub(super) fn attach(&mut self, epoch: u64, handle: SessionHandle) {
        self.forget_session();
        self.handle = Some(handle);
        self.epoch = epoch;
    }

    /// Forgets the session before the worker closes it or a new one is opened.
    pub(super) fn detach(&mut self, window: &PilotWindow) {
        self.forget_session();
        self.clear_published(window);
    }

    /// Drops the handle and the pending wait before the runtime stops.
    pub(super) fn stop(&mut self) {
        self.forget_session();
    }

    /// Drops everything that belongs to one session: its handle, the state the card showed, and the task that
    /// watches it.
    fn forget_session(&mut self) {
        self.handle = None;
        self.generation = 0;
        self.profile_ready = false;
        self.connection_ready = false;
        self.blocked = Some(BlockedReason::NoSession);
        self.confirmed = None;
        self.sources.clear();
        self.peers_published = false;
        self.next_source = 0;
        self.operation = None;
        self.snapshot_revision = 0;
        self.busy = false;
        self.outcome = Outcome::default();
        if let Some(waiting) = self.waiting.take() {
            waiting.abort();
        }
    }

    /// Clears the Slint global of the previous session before the card shows a new one.
    fn clear_published(&self, window: &PilotWindow) {
        let global = window.global::<PilotSettings>();
        global.set_writable(false);
        global.set_busy(false);
        global.set_ldac_available(false);
        global.set_ldac_writable(false);
        global.set_ldac_read_only_reason(String::new().into());
        global.set_ldac_read_only_text(String::new().into());
        global.set_ldac(false);
        global.set_case_available(false);
        global.set_atmospheric(false);
        global.set_remote_camera(false);
        global.set_find_device(false);
        global.set_case_spatial_audio(false);
        global.set_case_language_available(false);
        global.set_case_language_writable(false);
        global.set_case_language(PilotCaseLanguage::English);
        global.set_connections_available(false);
        global.set_dual_connections(false);
        global.set_buttons_available(false);
        global.set_reset_available(false);
        global.set_buttons(ModelRc::new(VecModel::from(Vec::new())));
        global.set_sources_available(false);
        global.set_sources(ModelRc::new(VecModel::from(Vec::new())));
        global.set_blocked_code(String::new().into());
        global.set_outcome(PilotOutcome::None);
        global.set_outcome_code(String::new().into());
    }

    /// Publishes the confirmed settings, their availability from the core and the remembered sources.
    pub(super) fn apply_view(
        &mut self,
        window: &PilotWindow,
        view: &SessionView,
        profile_ready: bool,
    ) {
        self.generation = view.generation;
        self.snapshot_revision = view.revision;
        self.profile_ready = profile_ready;
        self.connection_ready = matches!(view.connection, ConnectionState::Ready(_));
        self.blocked = self.blocked_reason(view);
        self.confirmed = view.last_confirmed;
        // A confirmed multipoint-off state has no peer list by the session's contract: the remembered sources
        // belong to the previous state and are dropped. Any other view without a list (a lost link, an action
        // re-reading the list) keeps the remembered sources on screen, with their actions disabled.
        if self.multipoint_confirmed_off(view) {
            self.sources.clear();
            self.peers_published = false;
            self.next_source = 0;
        } else {
            self.sync_sources(view.peers.as_deref());
        }
        self.publish(window);
    }

    /// Whether this view confirms that multipoint is off, which is the only state that has no peer list.
    fn multipoint_confirmed_off(&self, view: &SessionView) -> bool {
        matches!(view.connection, ConnectionState::Ready(_))
            && view
                .last_confirmed
                .and_then(|state| state.dual_connections_enabled())
                == Some(false)
    }

    /// The reason the card cannot submit a settings change for this view, or none when it can.
    fn blocked_reason(&self, view: &SessionView) -> Option<BlockedReason> {
        if self.handle.is_none() {
            return Some(BlockedReason::NoSession);
        }
        if !self.connection_ready {
            return Some(match view.connection {
                ConnectionState::Reconnecting { .. } => BlockedReason::Recovering,
                ConnectionState::Failed(_)
                | ConnectionState::PoweringOff
                | ConnectionState::PoweredOff
                | ConnectionState::Closed => BlockedReason::Disconnected,
                ConnectionState::Unidentified(_) => BlockedReason::ReadOnly,
                _ => BlockedReason::NotReady,
            });
        }
        if !self.profile_ready {
            return Some(BlockedReason::ProfileUnconfirmed);
        }
        None
    }

    /// Synchronizes the session-local source ordinals with the confirmed list.
    ///
    /// A peer keeps its ordinal when the device reorders the list, so an action the user chose before the list
    /// moved still addresses the same remembered source. A peer that leaves the list and is later remembered
    /// again is a new session-local entry. A view that publishes no list (an action re-reading it, or a read
    /// that could not complete) keeps the remembered ordinals hidden instead of discarding them.
    fn sync_sources(&mut self, peers: Option<&[DualConnectionsPeer]>) {
        let Some(peers) = peers else {
            self.peers_published = false;
            return;
        };
        let mut synchronized = Vec::with_capacity(peers.len());
        for peer in peers {
            let handle = self
                .sources
                .iter()
                .find(|slot| slot.id == peer.id)
                .map_or_else(
                    || {
                        let handle = self.next_source;
                        self.next_source += 1;
                        handle
                    },
                    |slot| slot.handle,
                );
            synchronized.push(PeerSlot {
                id: peer.id,
                handle,
                connected: peer.connected,
            });
        }
        self.sources = synchronized;
        self.peers_published = true;
    }

    /// Enables or disables LDAC through the session.
    pub(super) fn set_ldac(&mut self, window: &PilotWindow, enabled: bool) {
        self.submit(window, Area::Ldac, SessionCommand::SetLdac(enabled));
    }

    /// Toggles one charging-case feature through the session, keeping the other reported toggles.
    pub(super) fn set_case_feature(
        &mut self,
        window: &PilotWindow,
        feature: CaseFeature,
        enabled: bool,
    ) {
        let Some(features) = self.confirmed.and_then(|state| state.case_features) else {
            return;
        };
        let mut requested = features;
        feature.apply(&mut requested, enabled);
        self.submit(
            window,
            Area::CaseFeatures,
            SessionCommand::SetCaseFeatures(requested),
        );
    }

    /// Cycles the charging case's prompt language through the measured order, one step per request.
    ///
    /// The language is a confirmed state value: the session writes `SetCaseLanguage` and the card shows the
    /// requested language only once a fresh state read reports it. A model or state that does not report the
    /// language gets a typed refusal instead of a command the session could not confirm.
    pub(super) fn cycle_case_language(&mut self, window: &PilotWindow, direction: i32) {
        if direction == 0 {
            return;
        }
        let Some(language) = self.case_language() else {
            let refusal = self
                .blocked
                .map_or(Refusal::CaseLanguageUnavailable, Refusal::Blocked);
            return self.reject(window, refusal);
        };
        self.submit(
            window,
            Area::CaseLanguage,
            SessionCommand::SetCaseLanguage(next_case_language(language, direction)),
        );
    }

    /// Cycles one reported button gesture to the next action of the model's legacy table.
    ///
    /// The action list and the writable half come from the confirmed state; the disabled marker is part of the
    /// cycle because the legacy registration expresses a disabled gesture as the sentinel action.
    pub(super) fn cycle_button(&mut self, window: &PilotWindow, id: i32, direction: i32) {
        let Some(state) = self.confirmed else {
            return;
        };
        if direction == 0 {
            return;
        }
        if id < 0 {
            // The A3062 reports one double-press configuration byte instead of a per-button block.
            let Some(configuration) = state.settings.button_double_press else {
                return;
            };
            let current = match configuration {
                DoublePressConfiguration::Disabled => DISABLED_ACTION,
                DoublePressConfiguration::Action(action) => action.wire(),
            };
            let next = if current == DISABLED_ACTION {
                ButtonAction::BassUp
            } else {
                // `BassUp` is the only action the model's state parser recognizes, so the other position of
                // the cycle is the disabled marker.
                return self.submit(
                    window,
                    Area::Buttons,
                    SessionCommand::SetButtonDoublePress(None),
                );
            };
            return self.submit(
                window,
                Area::Buttons,
                SessionCommand::SetButtonDoublePress(Some(next)),
            );
        }
        let Some(button) = A3954_BUTTONS
            .into_iter()
            .find(|button| button.index() == id as usize)
        else {
            return;
        };
        let Some(tws_connected) = state.tws_connected else {
            return;
        };
        let Some(actions) = state.model.family_button_actions(button) else {
            return;
        };
        let Some(buttons) = state.family_buttons else {
            return;
        };
        let Some(status) = buttons.status(button) else {
            return;
        };
        let current = status.action(tws_connected);
        let options = actions
            .iter()
            .copied()
            .chain(std::iter::once(DISABLED_ACTION))
            .collect::<Vec<_>>();
        let position = options
            .iter()
            .position(|action| *action == current)
            .unwrap_or(options.len() - 1);
        let length = i32::try_from(options.len()).unwrap_or(1);
        let next = options[(position as i32 + direction).rem_euclid(length) as usize];
        self.submit(
            window,
            Area::Buttons,
            SessionCommand::SetFamilyButtonActionForTws {
                button,
                action: (next != DISABLED_ACTION).then_some(next),
                tws_connected,
            },
        );
    }

    /// Resets every button gesture to the device defaults.
    ///
    /// The action has no readable post-reset value: the session reports `Accepted` only after the matching
    /// device acknowledgement, which the card shows as its own typed result.
    pub(super) fn reset_buttons(&mut self, window: &PilotWindow) {
        self.submit(window, Area::Buttons, SessionCommand::ResetButtons);
    }

    /// Enables or disables simultaneous connections to two devices.
    pub(super) fn set_dual_connections(&mut self, window: &PilotWindow, enabled: bool) {
        self.submit(
            window,
            Area::Connections,
            SessionCommand::SetDualConnections(enabled),
        );
    }

    /// Connects the remembered source the window selected by its session-local ordinal.
    pub(super) fn connect_source(&mut self, window: &PilotWindow, handle: i32) {
        let Some(id) = self.source_id(handle) else {
            return self.reject(window, Refusal::StaleSource);
        };
        self.submit(window, Area::Sources, SessionCommand::ConnectPeer { id });
    }

    /// Disconnects the remembered source the window selected by its session-local ordinal.
    pub(super) fn disconnect_source(&mut self, window: &PilotWindow, handle: i32) {
        let Some(id) = self.source_id(handle) else {
            return self.reject(window, Refusal::StaleSource);
        };
        self.submit(window, Area::Sources, SessionCommand::DisconnectPeer { id });
    }

    /// Forgets the remembered source the window selected by its session-local ordinal.
    pub(super) fn forget_source(&mut self, window: &PilotWindow, handle: i32) {
        let Some(id) = self.source_id(handle) else {
            return self.reject(window, Refusal::StaleSource);
        };
        self.submit(window, Area::Sources, SessionCommand::ForgetPeer { id });
    }

    /// The opaque identity of the source the window selected, or none when the list no longer holds it.
    ///
    /// The identity, not the position, is what the command addresses: the confirmed list can be reordered by
    /// the device between the snapshot the window shows and the submission.
    fn source_id(&self, handle: i32) -> Option<PeerId> {
        if !self.peers_published {
            return None;
        }
        self.sources
            .iter()
            .find(|slot| slot.handle == handle)
            .map(|slot| slot.id)
    }

    /// Submits one discrete command and watches it on the runtime.
    fn submit(&mut self, window: &PilotWindow, area: Area, command: SessionCommand) {
        if self.busy {
            return self.reject(window, Refusal::Busy);
        }
        if let Some(reason) = self.blocked {
            return self.reject(window, Refusal::Blocked(reason));
        }
        let Some(handle) = self.handle.as_ref() else {
            return self.reject(window, Refusal::Blocked(BlockedReason::NoSession));
        };
        let generation = self.generation;
        let epoch = self.epoch;
        let waiting = match commands::submit(
            handle,
            generation,
            command,
            &self.runtime,
            &self.dispatch,
            move |finished| Event::SettingsFinished {
                epoch,
                report: Report {
                    area,
                    generation: finished.generation,
                    snapshot_revision: finished.snapshot_revision,
                    end: finished.end,
                },
            },
        ) {
            Ok(waiting) => waiting,
            Err(error) => return self.reject(window, Refusal::Dispatch(error)),
        };
        self.busy = true;
        self.operation = Some(Operation { generation, area });
        self.set_outcome(Outcome::pending());
        self.publish(window);
        self.waiting = Some(waiting);
    }

    /// Publishes a typed refusal without starting a session command.
    fn reject(&mut self, window: &PilotWindow, refusal: Refusal) {
        self.set_outcome(Outcome::rejected(refusal.code()));
        self.publish(window);
    }

    /// Publishes the last operation result without changing the session's confirmed state.
    pub(super) fn apply_report(&mut self, window: &PilotWindow, report: Report) {
        let (kind, code, confirmed) = commands::describe(&report.end);
        if self.operation
            != Some(Operation {
                generation: report.generation,
                area: report.area,
            })
        {
            // A result of another operation is not shown while the current connection waits for its own; it
            // would replace the pending result of the operation the card is actually waiting for.
            if self.operation.is_none() {
                self.set_outcome(Outcome { kind, code });
                self.publish(window);
            }
            return;
        }
        self.operation = None;
        self.busy = false;
        self.waiting = None;
        if report.generation == self.generation
            && let Some(state) = confirmed
            && report.snapshot_revision >= self.snapshot_revision
        {
            self.confirmed = Some(state);
        }
        self.set_outcome(Outcome { kind, code });
        self.publish(window);
    }

    /// Publishes every settings global from the last confirmed snapshot.
    fn publish(&self, window: &PilotWindow) {
        let global = window.global::<PilotSettings>();
        let state = self.confirmed;
        let writable = self.write_ready();
        global.set_writable(writable);
        global.set_busy(self.busy);
        global.set_blocked_code(self.blocked.map_or("", BlockedReason::code).into());
        let ldac = state.and_then(|state| state.ldac_enabled());
        global.set_ldac_available(self.ldac_available());
        global.set_ldac_writable(self.ldac_writable());
        let read_only = self.ldac_read_only_reason();
        global.set_ldac_read_only_reason(
            read_only
                .map_or_else(String::new, |reason| format!("{reason:?}"))
                .into(),
        );
        global.set_ldac_read_only_text(
            read_only
                .map_or_else(String::new, |reason| reason.translate())
                .into(),
        );
        global.set_ldac(ldac.unwrap_or(false));
        let features = state.and_then(|state| state.case_features);
        global.set_case_available(self.case_available());
        global.set_atmospheric(features.is_some_and(|features| features.atmospheric));
        global.set_remote_camera(features.is_some_and(|features| features.remote_camera));
        global.set_find_device(features.is_some_and(|features| features.find_device));
        global.set_case_spatial_audio(features.is_some_and(|features| features.case_spatial_audio));
        let language = self.case_language();
        global.set_case_language_available(language.is_some());
        global.set_case_language_writable(language.is_some() && self.write_ready());
        global.set_case_language(language.map_or(PilotCaseLanguage::Japanese, language_view));
        global.set_connections_available(self.connections_available());
        global.set_dual_connections(
            state
                .and_then(|state| state.dual_connections_enabled())
                .unwrap_or(false),
        );
        let buttons = self.button_rows();
        global.set_buttons_available(!buttons.is_empty());
        global.set_reset_available(self.reset_available());
        global.set_buttons(ModelRc::new(VecModel::from(buttons)));
        let sources = self.source_rows();
        global.set_sources_available(!sources.is_empty());
        global.set_sources(ModelRc::new(VecModel::from(sources)));
        global.set_outcome(self.outcome.kind);
        global.set_outcome_code(self.outcome.code.clone().into());
    }

    /// The reported button gestures and their confirmed actions, in canonical family order.
    ///
    /// The A3954 reports a per-button block; the A3062 reports one double-press configuration byte. Both are
    /// published through the same row model, so the window shows one section for either layout. The rows are
    /// published whenever the confirmed state reports them, so a lost link disables the change buttons instead
    /// of hiding the section.
    fn button_rows(&self) -> Vec<PilotButtonRow> {
        let Some(state) = self.confirmed else {
            return Vec::new();
        };
        let capabilities = state.model.capabilities();
        if !capabilities.button_configuration_write && !capabilities.button_double_press_write {
            return Vec::new();
        }
        if let (Some(buttons), Some(tws_connected)) = (state.family_buttons, state.tws_connected) {
            return A3954_BUTTONS
                .into_iter()
                .filter(|button| state.model.button_supported(*button))
                .filter_map(|button| {
                    let status = buttons.status(button)?;
                    let (side, gesture) = label_parts(button);
                    Some(PilotButtonRow {
                        id: i32::try_from(button.index()).ok()?,
                        side,
                        gesture,
                        action: i32::from(status.action(tws_connected)),
                        enabled: true,
                    })
                })
                .collect();
        }
        if state.model.capabilities().button_double_press_write
            && let Some(configuration) = state.settings.button_double_press
        {
            let action = match configuration {
                DoublePressConfiguration::Disabled => i32::from(DISABLED_ACTION),
                DoublePressConfiguration::Action(action) => i32::from(action.wire()),
            };
            return vec![PilotButtonRow {
                id: -1,
                side: -1,
                gesture: 1,
                action,
                enabled: true,
            }];
        }
        Vec::new()
    }

    /// The confirmed sources with the actions the model admits for their current flag.
    ///
    /// A remembered row stays visible while the current view has no list (a lost link or an action re-reading
    /// the list); only the actions are withheld until the session publishes the list again.
    fn source_rows(&self) -> Vec<PilotSourceRow> {
        let Some(state) = self.confirmed else {
            return Vec::new();
        };
        let capabilities = state.model.capabilities();
        let writable = self.write_ready() && self.peers_published;
        self.sources
            .iter()
            .map(|slot| PilotSourceRow {
                id: slot.handle,
                connected: slot.connected,
                connectable: writable
                    && capabilities.dual_connections_peer_connect
                    && !slot.connected,
                disconnectable: writable
                    && capabilities.dual_connections_peer_connect
                    && slot.connected,
                forgettable: writable && capabilities.dual_connections_peer_forget,
            })
            .collect()
    }

    /// Whether the shown connection has freshly synchronized and accepts writes at all.
    fn write_ready(&self) -> bool {
        self.blocked.is_none() && self.handle.is_some()
    }

    /// The shared client's availability of the LDAC flag, from the confirmed facts.
    ///
    /// The modular core reports the same measured facts as the legacy setting map, so the read-only reason
    /// and its wording come from the shared client rule (`lib/src/client/availability.rs`) instead of a
    /// pilot-local copy.
    fn ldac_availability(&self) -> SettingAvailability {
        let (reports_value, write_available) = self.confirmed.map_or((false, false), |state| {
            (
                state.model.capabilities().ldac_write && state.ldac_enabled().is_some(),
                state.ldac_write_available(),
            )
        });
        availability::ldac_availability(reports_value, write_available)
    }

    /// Whether the confirmed state reports the LDAC value.
    ///
    /// The value stays visible while a write is unavailable: with one earbud the shared client rule reports
    /// LDAC as read-only instead of hiding it.
    fn ldac_available(&self) -> bool {
        matches!(
            self.ldac_availability(),
            SettingAvailability::Available | SettingAvailability::ReadOnly { .. }
        )
    }

    /// Whether the confirmed state admits an LDAC write right now.
    fn ldac_writable(&self) -> bool {
        self.write_ready() && matches!(self.ldac_availability(), SettingAvailability::Available)
    }

    /// The shared read-only reason of the confirmed LDAC value, when it cannot be changed.
    ///
    /// A blocked card shows the typed blocked reason instead: the read-only reason describes a confirmed
    /// state, not a link that accepts no write at all.
    fn ldac_read_only_reason(&self) -> Option<AvailabilityReason> {
        if !self.write_ready() {
            return None;
        }
        match self.ldac_availability() {
            SettingAvailability::ReadOnly { reason } => Some(reason),
            _ => None,
        }
    }

    /// Whether the confirmed state reports the case-feature toggles.
    ///
    /// The availability is the reported value alone: a lost link keeps the section visible with its confirmed
    /// values and the inputs disabled, instead of emptying it.
    fn case_available(&self) -> bool {
        self.confirmed.is_some_and(|state| {
            state.model.capabilities().case_features_write && state.case_features.is_some()
        })
    }

    /// The confirmed charging case prompt language, when the model reports it and admits its write.
    fn case_language(&self) -> Option<CaseLanguage> {
        let state = self
            .confirmed
            .filter(|state| state.model.capabilities().case_language_write)?;
        state.case_language
    }

    /// Whether the confirmed state reports the multipoint flag.
    ///
    /// As with the case toggles, the availability follows the reported value; a lost link disables the toggle
    /// instead of hiding it.
    fn connections_available(&self) -> bool {
        self.confirmed.is_some_and(|state| {
            state.model.capabilities().dual_connections_write
                && state.dual_connections_enabled().is_some()
        })
    }

    /// Whether the confirmed model offers the accepted-acknowledgement button reset.
    fn reset_available(&self) -> bool {
        self.confirmed
            .is_some_and(|state| state.model.capabilities().button_reset)
    }

    /// Replaces the binding's one result.
    fn set_outcome(&mut self, outcome: Outcome) {
        self.outcome = outcome;
    }
}

/// One charging-case toggle the window can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CaseFeature {
    Atmospheric,
    RemoteCamera,
    FindDevice,
    CaseSpatialAudio,
}

impl CaseFeature {
    /// Writes this toggle into a copy of the confirmed features, keeping every other reported toggle.
    fn apply(self, features: &mut CaseFeatures, enabled: bool) {
        match self {
            Self::Atmospheric => features.atmospheric = enabled,
            Self::RemoteCamera => features.remote_camera = enabled,
            Self::FindDevice => features.find_device = enabled,
            Self::CaseSpatialAudio => features.case_spatial_audio = enabled,
        }
    }
}

/// The next confirmed prompt language of the measured order, one step in `direction`.
fn next_case_language(language: CaseLanguage, direction: i32) -> CaseLanguage {
    const ORDER: [CaseLanguage; 3] = [
        CaseLanguage::Japanese,
        CaseLanguage::English,
        CaseLanguage::Chinese,
    ];
    let position = ORDER
        .iter()
        .position(|candidate| *candidate == language)
        .unwrap_or(0);
    let length = i32::try_from(ORDER.len()).unwrap_or(1);
    ORDER[(position as i32 + direction).rem_euclid(length) as usize]
}

/// The window's variant of a confirmed prompt language.
const fn language_view(language: CaseLanguage) -> PilotCaseLanguage {
    match language {
        CaseLanguage::Japanese => PilotCaseLanguage::Japanese,
        CaseLanguage::English => PilotCaseLanguage::English,
        CaseLanguage::Chinese => PilotCaseLanguage::Chinese,
    }
}

/// The side and gesture ordinals the window translates into a readable gesture label. The side is -1 for a
/// layout without earbud sides; the gesture order is the window's own.
fn label_parts(button: FamilyButton) -> (i32, i32) {
    use FamilyButton::{
        LeftDoublePress, LeftLongPress, LeftSinglePress, LeftSlideDown, LeftSlideUp,
        LeftTriplePress, RightDoublePress, RightLongPress, RightSinglePress, RightSlideDown,
        RightSlideUp, RightTriplePress,
    };
    match button {
        LeftSinglePress => (0, 0),
        RightSinglePress => (1, 0),
        LeftDoublePress => (0, 1),
        RightDoublePress => (1, 1),
        LeftTriplePress => (0, 2),
        RightTriplePress => (1, 2),
        LeftLongPress => (0, 3),
        RightLongPress => (1, 3),
        LeftSlideUp => (0, 4),
        RightSlideUp => (1, 4),
        LeftSlideDown => (0, 5),
        RightSlideDown => (1, 5),
    }
}
