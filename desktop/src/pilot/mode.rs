//! The pilot's mode binding.
//!
//! It submits sound-mode writes to the pilot's open session and publishes the confirmed mode, the mode the
//! session started from and the typed result to the `PilotMode` Slint global. Only a fresh confirmed snapshot
//! updates the card: a timeout or a dropped link leaves the last confirmed mode and the batteries on screen,
//! together with the typed failure. While the session is recovering from a dropped link every write is
//! disabled, and the card offers writes again only after the recovered session has synchronized fresh state.
//! The binding never invents a mode the device did not report.

use openscl4_session::{
    CommandError, CommandOutcome, ConnectionState, DeviceState, DispatchError, SessionCommand,
    SessionError, SessionHandle, SessionView, SoundMode, SoundModeSetting,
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
        self.original = None;
        self.busy = false;
        self.pending = None;
    }

    /// Forgets the session before the worker closes it or a new one is opened. The next snapshot of a new
    /// session is the only thing that can make writes available again.
    pub(super) fn detach(&mut self, window: &PilotWindow) {
        self.handle = None;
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
        self.pending = Some(self.runtime.spawn(async move {
            let report = match handle.dispatch(command) {
                Ok(pending) => match pending.wait().await {
                    Ok(outcome) => Report::Outcome(Box::new(outcome)),
                    Err(error) => Report::Command(error),
                },
                Err(error) => Report::Dispatch(error),
            };
            dispatch(Event::ModeFinished { epoch, report });
        }));
    }

    /// Publishes the typed result of the last command. The confirmed state is not replaced by an unconfirmed one.
    pub(super) fn apply_report(&mut self, window: &PilotWindow, report: Report) {
        self.busy = false;
        self.pending = None;
        let global = window.global::<PilotMode>();
        global.set_busy(false);
        let (outcome, code) = match report {
            Report::Outcome(outcome) => match *outcome {
                CommandOutcome::Applied(state) => {
                    self.publish_confirmed(&global, &state);
                    (PilotOutcome::Applied, "Applied".to_string())
                }
                CommandOutcome::AlreadyInState(state) => {
                    self.publish_confirmed(&global, &state);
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

    /// Publishes the mode of a fresh confirmed snapshot the command returned.
    fn publish_confirmed(&mut self, global: &PilotMode<'_>, state: &DeviceState) {
        if let Some(mode) = state.sound_mode_setting() {
            global.set_current(kind(mode.mode));
        }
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
