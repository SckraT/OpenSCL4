//! The pilot's mode binding.
//!
//! It submits sound-mode writes to the pilot's open session and publishes the confirmed mode, the mode the
//! session started from and the typed result to the `PilotMode` Slint global. The current mode follows the
//! session's own snapshot, which is the only authority for the device state: the command result is shown
//! separately as its typed outcome and never replaces the current mode. A result belongs to the connection
//! generation it was submitted in, so a result that arrives after the session reconnected is ignored: it
//! describes a connection the card no longer shows. Only a fresh confirmed snapshot updates the card: a timeout
//! or a dropped link leaves the last confirmed mode and the batteries on screen, together with the typed
//! failure. While the session is recovering from a dropped link every write is disabled, and the card offers
//! writes again only after the recovered session has synchronized fresh state. The binding never invents a
//! mode the device did not report.

use openscl4_session::{
    CommandError, CommandOutcome, ConnectionState, DispatchError, SessionCommand, SessionError,
    SessionHandle, SessionView, SoundMode, SoundModeSetting,
};
use slint::ComponentHandle;

use super::{
    Dispatch, Event,
    ui::{PilotMode, PilotModeKind, PilotOutcome, PilotWindow},
};

/// The typed end of one submitted command.
pub(super) enum Report {
    /// The session accepted the command and returned its eventual outcome.
    // The outcome carries the confirmed snapshot every caller needs; a box keeps the event channel small.
    Outcome(Box<CommandOutcome>),
    /// The accepted command could not be confirmed.
    Command(CommandError),
    /// The session refused the command before a frame was sent.
    Dispatch(DispatchError),
}

/// The one mode command the pilot submits at a time, its original mode and the typed result.
pub(super) struct ModeBinding {
    /// The open session, while the lifecycle worker has one. Writes are disabled without it.
    handle: Option<SessionHandle>,
    /// The attempt the handle belongs to, so a report of a closed session is ignored.
    epoch: u64,
    /// The connection generation of the newest session snapshot. A report submitted in an older
    /// generation describes a connection the card no longer shows.
    generation: u64,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
    /// The mode the session confirmed when it opened; restore returns to it.
    original: Option<SoundModeSetting>,
    busy: bool,
    pending: Option<tokio::task::JoinHandle<()>>,
}

impl ModeBinding {
    pub(super) fn new(runtime: tokio::runtime::Handle, dispatch: Dispatch) -> Self {
        Self {
            handle: None,
            epoch: 0,
            generation: 0,
            runtime,
            dispatch,
            original: None,
            busy: false,
            pending: None,
        }
    }

    /// Takes the handle of the session the lifecycle worker just opened. The view that follows contains the
    /// confirmed mode; attaching does not touch the published state.
    pub(super) fn attach(&mut self, epoch: u64, handle: SessionHandle) {
        self.handle = Some(handle);
        self.epoch = epoch;
        // The first snapshot of the new session sets the generation its commands belong to.
        self.generation = 0;
        self.original = None;
        self.busy = false;
        self.pending = None;
    }

    /// Forgets the session before the worker closes it or a new one is opened. The next snapshot of a new
    /// session is the only thing that can make writes available again.
    pub(super) fn detach(&mut self, window: &PilotWindow) {
        self.handle = None;
        self.generation = 0;
        self.busy = false;
        self.original = None;
        if let Some(pending) = self.pending.take() {
            pending.abort();
        }
        let global = window.global::<PilotMode>();
        global.set_available(false);
        global.set_busy(false);
        global.set_current(PilotModeKind::None);
        global.set_original(PilotModeKind::None);
        global.set_outcome(PilotOutcome::None);
        global.set_outcome_code(String::new().into());
    }

    /// Drops the handle and the pending wait before the runtime stops. The session itself belongs to the
    /// lifecycle worker, which closes it first.
    pub(super) fn stop(&mut self) {
        self.handle = None;
        self.busy = false;
        if let Some(pending) = self.pending.take() {
            pending.abort();
        }
    }

    /// Publishes the confirmed mode and availability, and remembers the mode to restore.
    pub(super) fn apply_view(&mut self, window: &PilotWindow, view: &SessionView) {
        let global = window.global::<PilotMode>();
        // A recovery reconnects inside the same open attempt, so the attempt epoch cannot tell the
        // binding that a command belongs to a connection the card no longer shows. The session's
        // connection generation can: when it moves, the in-flight command's confirmation from the
        // previous connection must not become the current result.
        if self.generation != 0 && view.generation != self.generation && self.busy {
            self.interrupt(&global);
        }
        self.generation = view.generation;
        let ready = matches!(view.connection, ConnectionState::Ready(_));
        let Some(confirmed) = &view.last_confirmed else {
            global.set_available(false);
            return;
        };
        let Some(mode) = confirmed.sound_mode_setting() else {
            global.set_available(false);
            return;
        };
        if self.original.is_none() {
            self.original = Some(mode);
        }
        global.set_current(kind(mode.mode));
        global.set_original(
            self.original
                .map_or(PilotModeKind::None, |mode| kind(mode.mode)),
        );
        // A recovering or lost session keeps the confirmed mode on screen, but only a ready session with a
        // fresh confirmed snapshot accepts writes.
        global.set_available(
            ready
                && self.handle.is_some()
                && confirmed.model.capabilities().positioned_sound_mode_write,
        );
    }

    /// Ends the in-flight command when the card moves to another connection. The session reports a
    /// write interrupted by a lost link as disconnected, so the card says the same instead of leaving
    /// the command marked as waiting for a confirmation that cannot describe the current connection.
    fn interrupt(&mut self, global: &PilotMode<'_>) {
        self.busy = false;
        if let Some(pending) = self.pending.take() {
            pending.abort();
        }
        global.set_busy(false);
        global.set_outcome(PilotOutcome::Disconnected);
        global.set_outcome_code("CommandError::Disconnected".into());
    }

    /// Submits a measured mode position. Only the two positions the card offers are accepted.
    pub(super) fn choose(&mut self, window: &PilotWindow, choice: PilotModeKind) {
        let setting = match choice {
            PilotModeKind::Normal => SoundModeSetting::NORMAL,
            PilotModeKind::NoiseCanceling => SoundModeSetting::NOISE_CANCELING,
            _ => return,
        };
        self.submit(window, SessionCommand::SetSoundMode(setting));
    }

    /// Submits the confirmed mode the session opened with.
    pub(super) fn restore(&mut self, window: &PilotWindow) {
        let Some(original) = self.original else {
            return;
        };
        self.submit(window, SessionCommand::SetSoundMode(original));
    }

    fn submit(&mut self, window: &PilotWindow, command: SessionCommand) {
        if self.busy {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            return;
        };
        if !window.global::<PilotMode>().get_available() {
            // A recovering session keeps the confirmed mode on screen but accepts no new write until it has
            // synchronized; the card disables the buttons for the same reason.
            return;
        }
        self.busy = true;
        let global = window.global::<PilotMode>();
        global.set_busy(true);
        global.set_outcome(PilotOutcome::Pending);
        global.set_outcome_code(String::new().into());
        let dispatch = self.dispatch.clone();
        let epoch = self.epoch;
        let generation = self.generation;
        self.pending = Some(self.runtime.spawn(async move {
            let report = match handle.dispatch(command) {
                Ok(pending) => match pending.wait().await {
                    Ok(outcome) => Report::Outcome(Box::new(outcome)),
                    Err(error) => Report::Command(error),
                },
                Err(error) => Report::Dispatch(error),
            };
            dispatch(Event::ModeFinished {
                epoch,
                generation,
                report,
            });
        }));
    }

    /// Publishes the typed result of the last command. The confirmed state is not replaced by an unconfirmed one,
    /// and a current mode is never taken from a command result: only the session's snapshot says what the
    /// device reports now.
    pub(super) fn apply_report(&mut self, window: &PilotWindow, generation: u64, report: Report) {
        if generation != self.generation {
            // The result was submitted on a connection the card has already left. The session's
            // interrupted-write result was already published when the generation moved.
            tracing::debug!("ignored a command result from a previous session connection");
            return;
        }
        self.busy = false;
        self.pending = None;
        let global = window.global::<PilotMode>();
        global.set_busy(false);
        let (outcome, code) = match report {
            Report::Outcome(outcome) => match *outcome {
                CommandOutcome::Applied(_) => (PilotOutcome::Applied, "Applied".to_string()),
                CommandOutcome::AlreadyInState(_) => {
                    (PilotOutcome::AlreadyInState, "AlreadyInState".to_string())
                }
                other => (PilotOutcome::Failed, format!("Outcome({other:?})")),
            },
            Report::Command(CommandError::Disconnected) => (
                PilotOutcome::Disconnected,
                "CommandError::Disconnected".to_string(),
            ),
            Report::Command(CommandError::Unconfirmed(SessionError::Timeout(stage))) => (
                PilotOutcome::TimedOut,
                format!("CommandError::Unconfirmed(Timeout({stage:?}))"),
            ),
            Report::Command(CommandError::Unconfirmed(error)) => (
                PilotOutcome::Unconfirmed,
                format!("CommandError::Unconfirmed({error:?})"),
            ),
            Report::Command(CommandError::ReadTimeout(error)) => (
                PilotOutcome::TimedOut,
                format!("CommandError::ReadTimeout({error:?})"),
            ),
            Report::Command(error) => (PilotOutcome::Failed, format!("CommandError::{error:?}")),
            Report::Dispatch(error) => {
                (PilotOutcome::Rejected, format!("DispatchError::{error:?}"))
            }
        };
        global.set_outcome(outcome);
        global.set_outcome_code(code.into());
    }
}

/// The card's name for a confirmed sound mode. The airplane position is not a selectable mode here.
fn kind(mode: SoundMode) -> PilotModeKind {
    match mode {
        SoundMode::Normal => PilotModeKind::Normal,
        SoundMode::Transparency => PilotModeKind::Transparency,
        SoundMode::NoiseCanceling => PilotModeKind::NoiseCanceling,
        SoundMode::AirplaneMode => PilotModeKind::None,
    }
}
