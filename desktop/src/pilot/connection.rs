//! The pilot's connection binding.
//!
//! It owns the one modular session the pilot opens and publishes the session's confirmed snapshot to the
//! `PilotConnection` Slint global. The card only learns what the session confirms: the model and firmware, the
//! batteries, the connection stage and the typed result of a lost or timed-out connection. The last confirmed
//! snapshot is never cleared, so a timeout or a dropped link leaves it on screen. No device, case or peer
//! identifier is published, and closing the pilot closes this session.

use std::sync::Arc;

use openscl4_session::{ConnectionState, DeviceState, SessionError, SessionHandle, SessionView};
use openscl4_transport::TransportError;
use slint::ComponentHandle;

use super::{
    Dispatch, Event,
    ui::{PilotConnection, PilotConnectionState, PilotOutcome, PilotWindow},
};

/// One open session, its published snapshot and the task that forwards view changes.
pub(super) struct ConnectionBinding {
    handle: SessionHandle,
    subscription: Option<tokio::task::JoinHandle<()>>,
}

impl ConnectionBinding {
    pub(super) fn new(handle: SessionHandle) -> Self {
        Self {
            handle,
            subscription: None,
        }
    }

    pub(super) fn handle(&self) -> &SessionHandle {
        &self.handle
    }

    /// Forwards every published session snapshot to the pilot's UI dispatch.
    pub(super) fn subscribe(&mut self, runtime: &tokio::runtime::Handle, dispatch: Dispatch) {
        let mut view = self.handle.subscribe();
        self.subscription = Some(runtime.spawn(async move {
            while view.changed().await.is_ok() {
                let snapshot = Arc::clone(&view.borrow_and_update());
                dispatch(Event::ViewChanged(snapshot));
            }
        }));
    }

    /// Stops forwarding snapshots before the session is closed.
    pub(super) fn stop(&mut self) {
        if let Some(subscription) = self.subscription.take() {
            subscription.abort();
        }
    }

    /// Closes the session and waits until its link is released.
    pub(super) async fn close(&self) -> Result<(), SessionError> {
        self.handle.close().await
    }

    /// Publishes the session stage and the last confirmed snapshot to `PilotConnection`.
    pub(super) fn apply(&self, window: &PilotWindow, view: &SessionView) {
        let global = window.global::<PilotConnection>();
        let (stage, outcome) = stage(&view.connection);
        global.set_ready(matches!(view.connection, ConnectionState::Ready(_)));
        global.set_state(stage);
        global.set_outcome(outcome);
        global.set_outcome_code(code(&view.connection).into());
        if let Some(confirmed) = &view.last_confirmed {
            publish(&global, confirmed);
        }
    }
}

/// The card's stage and typed result for a session connection state.
fn stage(connection: &ConnectionState) -> (PilotConnectionState, PilotOutcome) {
    match connection {
        ConnectionState::Connecting
        | ConnectionState::ProbingIdentity
        | ConnectionState::ProbingState(_)
        | ConnectionState::SyncingLdac(_)
        | ConnectionState::SyncingState(_) => {
            (PilotConnectionState::Connecting, PilotOutcome::None)
        }
        ConnectionState::Ready(_) => (PilotConnectionState::Ready, PilotOutcome::None),
        ConnectionState::Unidentified(identity) => {
            tracing::debug!("the pilot session is read-only: {:?}", identity.reason);
            (PilotConnectionState::ReadOnly, PilotOutcome::Rejected)
        }
        ConnectionState::Reconnecting { .. } => {
            (PilotConnectionState::Recovering, PilotOutcome::None)
        }
        ConnectionState::PoweringOff | ConnectionState::PoweredOff | ConnectionState::Closed => {
            (PilotConnectionState::Closed, PilotOutcome::None)
        }
        ConnectionState::Failed(error) => {
            let outcome = match error {
                SessionError::Timeout(_) => PilotOutcome::TimedOut,
                SessionError::Transport {
                    error: TransportError::Disconnected | TransportError::Closed,
                    ..
                } => PilotOutcome::Disconnected,
                _ => PilotOutcome::Failed,
            };
            (PilotConnectionState::Disconnected, outcome)
        }
    }
}

/// The stable variant of a session failure, for the closed pilot's diagnostics. A stage that is not a failure has
/// no code, so the card shows only the state.
fn code(connection: &ConnectionState) -> String {
    match connection {
        ConnectionState::Unidentified(identity) => format!("Unidentified({:?})", identity.reason),
        ConnectionState::Failed(error) => format!("Failed({error:?})"),
        _ => String::new(),
    }
}

/// Publishes the confirmed model, firmware and batteries. Only these identity fields may appear.
fn publish(global: &PilotConnection<'_>, state: &DeviceState) {
    global.set_model(state.model.code().into());
    global.set_firmware(firmware(state).into());
    global.set_left_battery(percent(state.battery.left));
    global.set_right_battery(percent(state.battery.right));
    global.set_case_battery(percent(state.battery.case));
    global.set_device_battery(percent(state.battery.device));
}

/// The confirmed firmware versions in the card's order: earbud versions and the case, when the model reports them.
fn firmware(state: &DeviceState) -> String {
    [
        state.firmware_left,
        state.firmware_right,
        state.firmware_case,
    ]
    .into_iter()
    .flatten()
    .map(|version| version.to_string())
    .collect::<Vec<_>>()
    .join(" / ")
}

/// A confirmed percentage, or -1 when the model reports no such battery.
fn percent(value: Option<u8>) -> i32 {
    value.map_or(-1, i32::from)
}

#[cfg(test)]
mod tests {
    use openscl4_session::{IoStage, SessionError, UnidentifiedReason, UnidentifiedState};

    use super::{PilotConnectionState, PilotOutcome, code, stage};

    #[test]
    fn a_lost_link_is_a_disconnected_result_and_a_missed_deadline_is_a_timeout() {
        use openscl4_session::ConnectionState;
        use openscl4_transport::TransportError;

        let lost = stage(&ConnectionState::Failed(SessionError::Transport {
            stage: IoStage::Receive,
            error: TransportError::Disconnected,
        }));
        assert_eq!(
            lost,
            (
                PilotConnectionState::Disconnected,
                PilotOutcome::Disconnected
            )
        );

        let timed_out = stage(&ConnectionState::Failed(SessionError::Timeout(
            IoStage::Receive,
        )));
        assert_eq!(
            timed_out,
            (PilotConnectionState::Disconnected, PilotOutcome::TimedOut)
        );

        assert_eq!(
            code(&ConnectionState::Failed(SessionError::Timeout(
                IoStage::Receive
            ))),
            "Failed(Timeout(Receive))"
        );
    }

    #[test]
    fn an_unrecognized_device_is_read_only_with_a_typed_reason() {
        use openscl4_session::ConnectionState;

        let read_only = ConnectionState::Unidentified(UnidentifiedState {
            model: None,
            reason: UnidentifiedReason::UnknownIdentity,
        });
        assert_eq!(
            stage(&read_only),
            (PilotConnectionState::ReadOnly, PilotOutcome::Rejected)
        );
        assert_eq!(code(&read_only), "Unidentified(UnknownIdentity)");
    }
}
