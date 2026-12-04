//! Executes the CLI setting operations against one [`SessionHandle`].
//!
//! Reads come from the confirmed modular state; writes are dispatched as typed
//! [`SessionCommand`]s and reported from the outcome the device confirmed. An
//! operation the catalog does not expose and a write the device did not confirm
//! are different typed results: the first is refused before transmission, the
//! second carries the session's confirmation failure, including the
//! uncertainty of a write interrupted by a lost link.

use std::fmt;

use anyhow::anyhow;
use openscl4_session::{CommandError, CommandOutcome, DeviceState, DispatchError, SessionHandle};
use openscq30_lib::settings::{Setting, SettingId, Value};

use crate::{
    parse,
    session::catalog::{self},
};

/// One requested setting operation, in argument order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExecCommand {
    Get(SettingId),
    Set(SettingId, Option<String>),
}

/// The typed result of one requested write.
#[derive(Debug)]
pub enum WriteOutcome {
    /// The device confirmed the value from a fresh read-back or acknowledgement.
    Applied(Value),
    /// The catalog does not expose this setting for the connected model, so no
    /// frame was sent.
    Unsupported {
        /// The model code the setting was requested for.
        model: &'static str,
    },
    /// The session refused the command before transmission.
    Rejected(DispatchError),
    /// The write was accepted but its confirmation failed.
    Unconfirmed(CommandError),
    /// The session has no confirmed state to translate the value against.
    NotReady,
}

/// One write result, tied to the setting it was requested for.
#[derive(Debug)]
pub struct WriteReport {
    pub setting_id: SettingId,
    pub outcome: WriteOutcome,
}

impl WriteReport {
    fn failed(&self) -> bool {
        !matches!(self.outcome, WriteOutcome::Applied(_))
    }
}

impl fmt::Display for WriteReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let setting_id = self.setting_id;
        match &self.outcome {
            WriteOutcome::Applied(observed) => {
                write!(f, "{setting_id}: applied ({observed:?})")
            }
            WriteOutcome::Unsupported { model } => write!(
                f,
                "{setting_id}: unsupported setting for {model} (no session command exposes it)"
            ),
            WriteOutcome::Rejected(error) => {
                write!(f, "{setting_id}: rejected before transmission: {error}")
            }
            WriteOutcome::Unconfirmed(error) => {
                write!(f, "{setting_id}: unconfirmed: {error}")
            }
            WriteOutcome::NotReady => {
                write!(
                    f,
                    "{setting_id}: rejected: the session has no confirmed state"
                )
            }
        }
    }
}

/// The printed table and the typed write results of one invocation.
#[derive(Default)]
pub struct Execution {
    pub table_items: Vec<(SettingId, Setting)>,
    pub reports: Vec<WriteReport>,
    /// A read or parse failure that stops the remaining operations.
    pub error: Option<anyhow::Error>,
}

/// Runs the requested operations in argument order.
///
/// The first read or parse failure stops execution but keeps the results
/// already collected, like the former settings command. A failed write does not
/// stop the following operations.
pub async fn execute(
    handle: &SessionHandle,
    initial: DeviceState,
    commands: Vec<ExecCommand>,
) -> Execution {
    let mut execution = Execution::default();
    let mut state = initial;
    for command in commands {
        match command {
            ExecCommand::Get(setting_id) => {
                let Some(setting) = catalog::setting(&state, setting_id) else {
                    execution.error = Some(anyhow!(
                        "{} does not use setting id {setting_id}.",
                        state.model.code()
                    ));
                    break;
                };
                execution.table_items.push((setting_id, setting));
            }
            ExecCommand::Set(setting_id, unparsed_value) => {
                let Some(setting) = catalog::setting(&state, setting_id) else {
                    execution.reports.push(WriteReport {
                        setting_id,
                        outcome: WriteOutcome::Unsupported {
                            model: state.model.code(),
                        },
                    });
                    continue;
                };
                let value = match parse::setting_value(&setting, unparsed_value) {
                    Ok(value) => value,
                    Err(error) => {
                        execution.error = Some(error.context(setting_id));
                        break;
                    }
                };
                let Some(translated) = translate(&state, setting_id, &value) else {
                    execution.reports.push(WriteReport {
                        setting_id,
                        outcome: WriteOutcome::Unsupported {
                            model: state.model.code(),
                        },
                    });
                    continue;
                };
                let result = match handle.dispatch(translated) {
                    Ok(pending) => pending.wait().await,
                    Err(error) => {
                        execution.reports.push(WriteReport {
                            setting_id,
                            outcome: WriteOutcome::Rejected(error),
                        });
                        continue;
                    }
                };
                match result {
                    Ok(outcome) => {
                        let (confirmed, observed) = observed_value(&state, setting_id, outcome);
                        state = confirmed.unwrap_or(state);
                        execution.reports.push(WriteReport {
                            setting_id,
                            outcome: observed,
                        });
                    }
                    Err(error) => {
                        execution.reports.push(WriteReport {
                            setting_id,
                            outcome: WriteOutcome::Unconfirmed(error),
                        });
                    }
                }
            }
        }
    }
    execution
}

fn translate(
    state: &DeviceState,
    setting_id: SettingId,
    value: &Value,
) -> Option<openscl4_session::SessionCommand> {
    catalog::command(state, setting_id, value).ok()
}

fn observed_value(
    _state: &DeviceState,
    setting_id: SettingId,
    outcome: CommandOutcome,
) -> (Option<DeviceState>, WriteOutcome) {
    let confirmed = match outcome {
        CommandOutcome::Applied(confirmed)
        | CommandOutcome::AlreadyInState(confirmed)
        | CommandOutcome::Accepted(confirmed) => confirmed,
        // The catalog has no timer or alarm settings, so these read outcomes are
        // never requested through this path.
        CommandOutcome::AutoStopTimer(_) | CommandOutcome::Alarms(_) => {
            return (None, WriteOutcome::NotReady);
        }
    };
    let observed = applied_value(setting_id, confirmed);
    (Some(confirmed), WriteOutcome::Applied(observed))
}

/// The confirmed value of the written setting, in the CLI's JSON value form.
///
/// An action has no readable setting, so its acknowledgement is reported as the
/// legacy `Bool(true)` result. Every other write is read back through the same
/// catalog entry, so the printed value is the confirmed one.
fn applied_value(setting_id: SettingId, state: DeviceState) -> Value {
    match catalog::setting(&state, setting_id) {
        Some(setting) => setting.into(),
        None => Value::Bool(true),
    }
}

/// Fails the command when any requested write did not apply.
pub fn ensure_applied(execution: &Execution) -> anyhow::Result<()> {
    if let Some(error) = &execution.error {
        return Err(anyhow!("{error:#}"));
    }
    if let Some(report) = execution.reports.iter().find(|report| report.failed()) {
        return Err(anyhow!("{report}"));
    }
    Ok(())
}

/// Formats one report for the human-readable output.
pub fn report_lines(execution: &Execution) -> Vec<String> {
    execution
        .reports
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, atomic::AtomicUsize};

    use super::*;
    use openscl4_session::{ConnectionState, SessionRunner};
    use openscl4_transport::{ConnectTarget, RedactedMac, TransportError, TransportProvider};
    use openscl4_transport_mock::VirtualSoundcoreDevice;

    async fn run(commands: Vec<ExecCommand>) -> (Execution, DeviceState) {
        let handle = SessionRunner::start(
            VirtualSoundcoreDevice,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        );
        let view = handle.confirmed_view().await.expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a ready A3954");
        };
        let execution = execute(&handle, state, commands).await;
        let final_state = handle.subscribe().borrow().last_confirmed.unwrap_or(state);
        handle.close().await.expect("close session");
        (execution, final_state)
    }

    #[tokio::test]
    async fn an_applied_toggle_is_confirmed_by_the_fresh_state() {
        let initial = {
            let handle = SessionRunner::start(
                VirtualSoundcoreDevice,
                ConnectTarget {
                    mac: RedactedMac::from_octets([0; 6]),
                    service: None,
                },
            );
            let view = handle.confirmed_view().await.expect("confirmed state");
            handle.close().await.expect("close");
            let ConnectionState::Ready(state) = view.connection else {
                panic!("ready");
            };
            state
        };
        let target = !initial.wearing_detection.expect("wearing detection");
        let (execution, state) = run(vec![ExecCommand::Set(
            SettingId::WearingDetection,
            Some(target.to_string()),
        )])
        .await;
        assert!(execution.error.is_none());
        assert_eq!(execution.reports.len(), 1);
        assert!(
            matches!(execution.reports[0].outcome, WriteOutcome::Applied(_)),
            "{:?}",
            execution.reports[0]
        );
        assert_eq!(state.wearing_detection, Some(target));
        ensure_applied(&execution).expect("applied");
    }

    #[tokio::test]
    async fn an_unsupported_setting_is_refused_before_transmission() {
        let (execution, _) = run(vec![ExecCommand::Set(
            SettingId::SerialNumber,
            Some("0123456789ABCDEF".to_owned()),
        )])
        .await;
        assert!(matches!(
            execution.reports[0].outcome,
            WriteOutcome::Unsupported { .. }
        ));
        let error = ensure_applied(&execution).expect_err("unsupported setting must fail");
        assert!(error.to_string().contains("unsupported setting"));
        assert!(!error.to_string().contains("unconfirmed"));
    }

    #[tokio::test]
    async fn a_get_after_set_reports_the_confirmed_value() {
        let (execution, _) = run(vec![
            ExecCommand::Set(SettingId::WearingDetection, Some("true".to_owned())),
            ExecCommand::Get(SettingId::WearingDetection),
        ])
        .await;
        assert!(execution.error.is_none());
        assert_eq!(execution.table_items.len(), 1);
        assert!(matches!(
            &execution.table_items[0].1,
            Setting::Toggle { value: true }
        ));
    }

    #[tokio::test]
    async fn a_lost_link_after_a_write_reports_the_uncertain_outcome() {
        let armed = Arc::new(AtomicUsize::new(0));
        let device = ArmingDevice {
            radio: VirtualSoundcoreDevice::with_shared_state(),
            arm: Arc::clone(&armed),
        };
        let handle = SessionRunner::start(
            device,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        );
        let view = handle.confirmed_view().await.expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a ready state");
        };
        // The virtual responder applies the write and then the link is lost
        // before the confirmation arrives.
        armed.store(1, std::sync::atomic::Ordering::SeqCst);
        let execution = execute(
            &handle,
            state,
            vec![ExecCommand::Set(
                SettingId::WearingDetection,
                Some("true".to_owned()),
            )],
        )
        .await;
        let report = execution.reports.first().expect("one write result");
        assert!(
            matches!(report.outcome, WriteOutcome::Unconfirmed(_)),
            "a write interrupted before confirmation must report uncertainty: {report}"
        );
        let error = ensure_applied(&execution).expect_err("the uncertain write must fail");
        assert!(error.to_string().contains("unconfirmed"), "{error}");
        assert!(
            !error.to_string().contains("unsupported setting"),
            "an unconfirmed write is not an unsupported setting: {error}"
        );
        // The CLI releases the session even after the failure.
        let _ = handle.close().await;
    }

    #[tokio::test]
    async fn the_cli_close_leaves_the_session_terminal() {
        let handle = SessionRunner::start(
            VirtualSoundcoreDevice,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        );
        handle.confirmed_view().await.expect("confirmed state");
        handle.close().await.expect("close the session");
        assert!(handle.subscribe().borrow().connection.is_terminal());
    }

    /// A virtual device whose next send loses the link after the write reaches
    /// the responder.
    struct ArmingDevice {
        radio: openscl4_transport_mock::SharedVirtualSoundcoreDevice,
        arm: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl TransportProvider for ArmingDevice {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn openscl4_transport::TransportLink>, TransportError> {
            let (link, disconnect) = self.radio.connect_with_fault_injection();
            Ok(Box::new(ArmLink {
                inner: link,
                disconnect,
                arm: Arc::clone(&self.arm),
            }))
        }
    }

    struct ArmLink {
        inner: Box<dyn openscl4_transport::TransportLink>,
        disconnect: openscl4_transport_mock::MockDisconnect,
        arm: Arc<AtomicUsize>,
    }

    impl openscl4_transport::TransportLink for ArmLink {
        fn split(
            self: Box<Self>,
        ) -> (
            Box<dyn openscl4_transport::LinkTx>,
            Box<dyn openscl4_transport::LinkRx>,
        ) {
            let (tx, rx) = self.inner.split();
            (
                Box::new(ArmTx {
                    inner: tx,
                    disconnect: self.disconnect,
                    arm: self.arm,
                }),
                rx,
            )
        }
    }

    struct ArmTx {
        inner: Box<dyn openscl4_transport::LinkTx>,
        disconnect: openscl4_transport_mock::MockDisconnect,
        arm: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl openscl4_transport::LinkTx for ArmTx {
        async fn send(&mut self, data: bytes::Bytes) -> Result<(), TransportError> {
            self.inner.send(data).await?;
            if self.arm.load(std::sync::atomic::Ordering::SeqCst) > 0 {
                self.arm.store(0, std::sync::atomic::Ordering::SeqCst);
                self.disconnect.disconnect();
            }
            Ok(())
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }
}
