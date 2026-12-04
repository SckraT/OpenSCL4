//! The pilot's mode binding.
//!
//! It submits sound-mode writes to the pilot's session and publishes the confirmed mode, the mode the session
//! started from and the typed result to the `PilotMode` Slint global. Only a fresh confirmed snapshot updates the
//! card: a timeout or a dropped link leaves the last confirmed mode and the batteries on screen, together with the
//! typed failure. The binding never invents a mode the device did not report.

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
    handle: SessionHandle,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
    /// The mode the session confirmed when it opened; restore returns to it.
    original: Option<SoundModeSetting>,
    busy: bool,
}

impl ModeBinding {
    pub(super) fn new(
        handle: SessionHandle,
        runtime: tokio::runtime::Handle,
        dispatch: Dispatch,
    ) -> Self {
        Self {
            handle,
            runtime,
            dispatch,
            original: None,
            busy: false,
        }
    }

    /// Publishes the confirmed mode and availability, and remembers the mode to restore.
    pub(super) fn apply_view(&mut self, window: &PilotWindow, view: &SessionView) {
        let global = window.global::<PilotMode>();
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
        global.set_available(
            matches!(view.connection, ConnectionState::Ready(_))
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
        self.busy = true;
        let global = window.global::<PilotMode>();
        global.set_busy(true);
        global.set_outcome(PilotOutcome::Pending);
        global.set_outcome_code(String::new().into());
        let handle = self.handle.clone();
        let dispatch = self.dispatch.clone();
        self.runtime.spawn(async move {
            let report = match handle.dispatch(command) {
                Ok(pending) => match pending.wait().await {
                    Ok(outcome) => Report::Outcome(Box::new(outcome)),
                    Err(error) => Report::Command(error),
                },
                Err(error) => Report::Dispatch(error),
            };
            dispatch(Event::ModeFinished(report));
        });
    }

    /// Publishes the typed result of the last command. The confirmed state is not replaced by an unconfirmed one.
    pub(super) fn apply_report(&mut self, window: &PilotWindow, report: Report) {
        self.busy = false;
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
