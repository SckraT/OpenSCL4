//! Executes the CLI setting operations against one [`SessionHandle`].
//!
//! Reads come from the confirmed modular state and from the targeted reports
//! the catalog caches in [`Readout`]; writes are dispatched as typed
//! [`SessionCommand`]s and reported from the outcome the device confirmed. An
//! operation the catalog does not expose and a write the device did not confirm
//! are different typed results: the first is refused before transmission and
//! stops the remaining operations, the second carries the session's
//! confirmation failure, including the uncertainty of a write interrupted by a
//! lost link.

use std::fmt;

use anyhow::anyhow;
use openscl4_models::{Alarm, AutoStopTimer, PostSleepAudio, SleepAudio};
use openscl4_session::{
    CommandError, CommandOutcome, DeviceState, DispatchError, SessionCommand, SessionHandle,
};
use openscq30_lib::client::catalog::{
    self, CatalogWriteFailure, Command, LocalWrite, Readout, SleepAudioWriteError,
};
use openscq30_lib::settings::{Setting, SettingId, Value};

use crate::{parse, session::profiles::LocalProfiles};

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
    /// The device acknowledged a write that has no readable state.
    ///
    /// The acknowledgement is the only evidence, so the result never echoes a
    /// value the read-back did not report.
    Accepted,
    /// The catalog does not expose this setting for the connected model, so no
    /// frame was sent.
    Unsupported {
        /// The model code the setting was requested for.
        model: &'static str,
    },
    /// The session refused the command before transmission.
    Rejected(DispatchError),
    /// The accepted command was refused before its write frame was sent.
    RejectedBeforeWrite(CommandError),
    /// The write was accepted but its confirmation failed.
    Unconfirmed(CommandError),
    /// The enable flag was confirmed before the action command failed.
    SleepAudioPartial {
        observed: Option<SleepAudio>,
        cause: WriteFailure,
    },
    /// The two confirmed device fields no longer describe the requested choice.
    SleepAudioMismatch {
        requested: Option<PostSleepAudio>,
        observed: Option<SleepAudio>,
    },
}

/// A command failed at submission or after the session accepted it.
pub type WriteFailure = CatalogWriteFailure;

impl From<WriteFailure> for WriteOutcome {
    fn from(failure: WriteFailure) -> Self {
        match failure {
            WriteFailure::Dispatch(error) => Self::Rejected(error),
            WriteFailure::Command(
                error @ (CommandError::RejectedBeforeWrite(_)
                | CommandError::AcknowledgementAmbiguous { .. }),
            ) => Self::RejectedBeforeWrite(error),
            WriteFailure::Command(error) => Self::Unconfirmed(error),
        }
    }
}

/// One write result, tied to the setting it was requested for.
#[derive(Debug)]
pub struct WriteReport {
    pub setting_id: SettingId,
    pub outcome: WriteOutcome,
}

impl WriteReport {
    fn failed(&self) -> bool {
        !matches!(
            self.outcome,
            WriteOutcome::Applied(_) | WriteOutcome::Accepted
        )
    }
}

impl fmt::Display for WriteReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let setting_id = self.setting_id;
        match &self.outcome {
            WriteOutcome::Applied(observed) => {
                write!(f, "{setting_id}: applied ({observed:?})")
            }
            WriteOutcome::Accepted => write!(f, "{setting_id}: accepted (acknowledged)"),
            WriteOutcome::Unsupported { model } => write!(
                f,
                "{setting_id}: unsupported setting for {model} (no session command exposes it)"
            ),
            WriteOutcome::Rejected(error) => {
                write!(f, "{setting_id}: rejected before transmission: {error}")
            }
            WriteOutcome::RejectedBeforeWrite(error @ CommandError::RejectedBeforeWrite(_)) => {
                write!(f, "{setting_id}: {error}")
            }
            WriteOutcome::RejectedBeforeWrite(error) => {
                write!(f, "{setting_id}: rejected before transmission: {error}")
            }
            WriteOutcome::Unconfirmed(error) => {
                write!(f, "{setting_id}: unconfirmed: {error}")
            }
            WriteOutcome::SleepAudioPartial { observed, cause } => write!(
                f,
                "{setting_id}: partially applied (enable confirmed, reported {}): action failed: {cause}",
                observed
                    .and_then(catalog::sleep_audio_code)
                    .unwrap_or("unknown"),
            ),
            WriteOutcome::SleepAudioMismatch {
                requested,
                observed,
            } => write!(
                f,
                "{setting_id}: unconfirmed: requested {requested:?}, observed {observed:?}"
            ),
        }
    }
}

/// The printed table, the typed write results and the refreshed read-out.
#[derive(Debug)]
pub struct Execution {
    pub table_items: Vec<(SettingId, Setting)>,
    pub reports: Vec<WriteReport>,
    /// A refusal or read failure that stops the remaining operations.
    pub error: Option<anyhow::Error>,
    /// The latest confirmed state the session published, refreshed after every
    /// command, including a failed write.
    ///
    /// The CLI reports the outcome itself; the field keeps the executor
    /// observable at its test boundary.
    #[allow(dead_code)]
    pub state: DeviceState,
    /// The latest targeted report values after the writes that applied.
    ///
    /// See [`Self::state`]: the CLI reports the outcome itself.
    #[allow(dead_code)]
    pub readout: Readout,
}

/// Runs the requested operations in argument order.
///
/// The first read or parse failure stops execution but keeps the results
/// already collected, like the former settings command. A setting the catalog
/// does not expose stops the following operations as well: the legacy command
/// layer refused an unavailable setting before it sent anything, and no later
/// write may be transmitted after such a refusal. A failed write that reached
/// the session keeps its typed result and does not stop the next operation.
pub async fn execute(
    handle: &SessionHandle,
    initial: DeviceState,
    mut readout: Readout,
    commands: Vec<ExecCommand>,
    local_profiles: Option<&LocalProfiles>,
) -> Execution {
    let mut state = initial;
    // Only the current connection's confirmed snapshot may feed the run: a
    // caller-supplied state is replaced by what the session publishes now.
    refresh_state(handle, &mut state);
    // The legacy handler remembers the sound-mode strengths of the states it
    // reads and restores them when the mode is selected again. The run keeps the
    // same memory across its operations, seeded from the first confirmed state;
    // every command refreshes the snapshot from the session, so the memory and
    // the later translations follow what the device actually reports, not the
    // value a write requested.
    let mut strengths = catalog::RememberedStrengths::from_state(&state);
    let mut table_items = Vec::new();
    let mut reports = Vec::new();
    let mut error = None;
    for command in commands {
        match command {
            ExecCommand::Get(setting_id) => {
                if let Some(setting) = catalog::setting(&state, &readout, setting_id) {
                    table_items.push((setting_id, setting));
                    continue;
                }
                error = Some(anyhow!(
                    "{}",
                    unavailable_read_message(&state, &readout, setting_id)
                ));
                break;
            }
            ExecCommand::Set(setting_id, unparsed_value) => {
                let Some(setting) = catalog::setting(&state, &readout, setting_id) else {
                    let message = unavailable_write_message(&state, setting_id);
                    reports.push(WriteReport {
                        setting_id,
                        outcome: WriteOutcome::Unsupported {
                            model: state.model.code(),
                        },
                    });
                    error = Some(anyhow!("{message}"));
                    break;
                };
                let value = match parse::setting_value(&setting, unparsed_value) {
                    Ok(value) => value,
                    Err(parse_error) => {
                        error = Some(parse_error.context(setting_id));
                        break;
                    }
                };
                let command =
                    match catalog::command(&state, &readout, setting_id, &value, &strengths) {
                        Ok(command) => command,
                        Err(_) => {
                            let message = unavailable_write_message(&state, setting_id);
                            reports.push(WriteReport {
                                setting_id,
                                outcome: WriteOutcome::Unsupported {
                                    model: state.model.code(),
                                },
                            });
                            error = Some(anyhow!("{message}"));
                            break;
                        }
                    };
                let outcome = match command {
                    Command::Session(command) => {
                        dispatch(handle, command).await.map_err(WriteOutcome::from)
                    }
                    Command::SleepAudio(action) => {
                        write_sleep_audio(handle, &mut state, action).await
                    }
                    Command::Local(local) => {
                        let Some(profiles) = local_profiles else {
                            reports.push(WriteReport {
                                setting_id,
                                outcome: WriteOutcome::Unsupported {
                                    model: state.model.code(),
                                },
                            });
                            error = Some(anyhow!(
                                "{}: the saved equalizer profiles are unavailable",
                                setting_id
                            ));
                            break;
                        };
                        match run_local(&state, &mut readout, profiles, local).await {
                            Ok(outcome) => {
                                reports.push(WriteReport {
                                    setting_id,
                                    outcome,
                                });
                                refresh_state(handle, &mut state);
                                strengths.remember_state(&state);
                            }
                            Err(local_error) => {
                                error = Some(local_error.context(setting_id));
                                break;
                            }
                        }
                        continue;
                    }
                };
                reports.push(match outcome {
                    Ok(outcome) => apply_outcome(&mut state, &mut readout, setting_id, outcome),
                    Err(outcome) => WriteReport {
                        setting_id,
                        outcome,
                    },
                });
                refresh_state(handle, &mut state);
                strengths.remember_state(&state);
            }
        }
    }
    Execution {
        table_items,
        reports,
        error,
        state,
        readout,
    }
}
/// Replaces the run's snapshot with the current connection's confirmed one.
///
/// CLI opens one connection per handle. Its last confirmed snapshot survives
/// link loss, including a fresh pre-read published before an interrupted write.
fn refresh_state(handle: &SessionHandle, state: &mut DeviceState) {
    let view = handle.subscribe();
    let view = view.borrow();
    if let Some(confirmed) = view.last_confirmed {
        *state = confirmed;
    }
}

async fn dispatch(
    handle: &SessionHandle,
    command: SessionCommand,
) -> Result<CommandOutcome, WriteFailure> {
    Ok(handle.dispatch(command)?.wait_with_admission().await?)
}

async fn write_sleep_audio(
    handle: &SessionHandle,
    state: &mut DeviceState,
    action: Option<PostSleepAudio>,
) -> Result<CommandOutcome, WriteOutcome> {
    match catalog::write_sleep_audio(handle, state, action).await {
        Ok(outcome) => Ok(outcome),
        Err(SleepAudioWriteError::Failed(cause)) => Err(WriteOutcome::from(cause)),
        Err(SleepAudioWriteError::Partial { observed, cause }) => {
            Err(WriteOutcome::SleepAudioPartial { observed, cause })
        }
        Err(SleepAudioWriteError::Mismatch {
            requested,
            observed,
        }) => Err(WriteOutcome::SleepAudioMismatch {
            requested,
            observed,
        }),
    }
}

fn unavailable_read_message(
    state: &DeviceState,
    readout: &Readout,
    setting_id: SettingId,
) -> String {
    match readout.error_for(setting_id) {
        Some(reason) => format!(
            "{}: the targeted device report is unavailable ({reason})",
            setting_id
        ),
        None => format!(
            "{} does not use setting id {setting_id}.",
            state.model.code()
        ),
    }
}

fn unavailable_write_message(state: &DeviceState, setting_id: SettingId) -> String {
    format!(
        "{setting_id}: unsupported setting for {} (no session command exposes it)",
        state.model.code()
    )
}

fn apply_outcome(
    state: &mut DeviceState,
    readout: &mut Readout,
    setting_id: SettingId,
    outcome: CommandOutcome,
) -> WriteReport {
    match outcome {
        CommandOutcome::Applied(confirmed) | CommandOutcome::AlreadyInState(confirmed) => {
            *state = confirmed;
            let observed = applied_value(setting_id, state, readout);
            WriteReport {
                setting_id,
                outcome: WriteOutcome::Applied(observed),
            }
        }
        // The device acknowledged an action or a write whose value the state
        // does not report; the acknowledgement is not a read-back, so no value
        // is echoed.
        CommandOutcome::Accepted(confirmed) => {
            *state = confirmed;
            WriteReport {
                setting_id,
                outcome: WriteOutcome::Accepted,
            }
        }
        CommandOutcome::AutoStopTimer(timer) => {
            readout.auto_stop_timer = Some(timer);
            let observed = applied_value(setting_id, state, readout);
            WriteReport {
                setting_id,
                outcome: WriteOutcome::Applied(observed),
            }
        }
        CommandOutcome::Alarms(alarms) => {
            readout.alarms = Some(alarms);
            let observed = applied_value(setting_id, state, readout);
            WriteReport {
                setting_id,
                outcome: WriteOutcome::Applied(observed),
            }
        }
        // A diagnostic probe is not a device setting, so the CLI's setting
        // writer never submits one. An unexpected probe outcome names the
        // setting unsupported instead of guessing a value.
        CommandOutcome::Probe(_) => WriteReport {
            setting_id,
            outcome: WriteOutcome::Unsupported {
                model: state.model.code(),
            },
        },
    }
}

async fn run_local(
    state: &DeviceState,
    readout: &mut Readout,
    profiles: &LocalProfiles,
    local: LocalWrite,
) -> anyhow::Result<WriteOutcome> {
    match local {
        LocalWrite::SaveProfile(name) => {
            let curve = catalog::visible_curve(state)
                .ok_or_else(|| anyhow!("the device reports no equalizer curve to save"))?;
            profiles.upsert(name, curve).await?;
            refresh_profiles(readout, profiles).await?;
            Ok(WriteOutcome::Applied(Value::OptionalString(None)))
        }
        LocalWrite::DeleteProfile(name) => {
            profiles.delete(name).await?;
            refresh_profiles(readout, profiles).await?;
            Ok(WriteOutcome::Applied(Value::OptionalString(None)))
        }
        LocalWrite::ImportProfiles(document) => {
            let (band_count, fraction_digits, min, max) =
                catalog::profile_constraints(state).ok_or_else(|| anyhow!("no equalizer"))?;
            let parsed = openscq30_lib::equalizer_profiles::parse_profiles(&document)
                .map_err(|error| anyhow!("the profiles document is not valid JSON: {error}"))?;
            let profile_constraints = openscq30_lib::equalizer_profiles::ProfileConstraints {
                band_count,
                fraction_digits,
                min,
                max,
            };
            let mut validated = Vec::with_capacity(parsed.len());
            for profile in &parsed {
                let values = openscq30_lib::equalizer_profiles::validate_profile(
                    profile,
                    &profile_constraints,
                )
                .map_err(|error| anyhow!("{error}"))?;
                validated.push((profile.name.clone(), values));
            }
            profiles.bulk_upsert(validated).await?;
            refresh_profiles(readout, profiles).await?;
            Ok(WriteOutcome::Applied(Value::OptionalString(None)))
        }
        LocalWrite::SelectExportProfiles(names) => {
            let available = readout
                .profiles
                .as_ref()
                .map(|profiles| {
                    profiles
                        .iter()
                        .map(|(name, _)| name.as_str())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            if let Some(unknown) = names
                .iter()
                .find(|name| !available.contains(&name.as_str()))
            {
                return Err(anyhow!("the profile {unknown} is not saved"));
            }
            readout.export_selection = names.clone();
            Ok(WriteOutcome::Applied(Value::StringVec(
                names.into_iter().map(|name| name.into()).collect(),
            )))
        }
    }
}

async fn refresh_profiles(readout: &mut Readout, profiles: &LocalProfiles) -> anyhow::Result<()> {
    readout.profiles = Some(profiles.load().await?);
    Ok(())
}

/// The confirmed value of the written setting, in the CLI's JSON value form.
///
/// An action has no readable setting, so its result is reported as the legacy
/// `Bool(true)` value. Every other write is read back through the same catalog
/// entry, so the printed value is the confirmed one.
fn applied_value(setting_id: SettingId, state: &DeviceState, readout: &Readout) -> Value {
    match catalog::setting(state, readout, setting_id) {
        // An action is acknowledged by the operation's own confirmation, so the
        // legacy `Bool(true)` result is the only value it can report.
        Some(Setting::Action) | None => Value::Bool(true),
        Some(setting) => setting.into(),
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
    execution.reports.iter().map(ToString::to_string).collect()
}

/// Reads the auto-stop timer report of a D1301.
pub async fn read_auto_stop_timer(handle: &SessionHandle) -> Result<AutoStopTimer, String> {
    match handle
        .dispatch(openscl4_session::SessionCommand::ReadAutoStopTimer)
        .map_err(|error| error.to_string())?
        .wait()
        .await
    {
        Ok(CommandOutcome::AutoStopTimer(timer)) => Ok(timer),
        Ok(other) => Err(format!("unexpected auto-stop timer outcome: {other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

/// Reads the alarm list of a D1301.
pub async fn read_alarms(handle: &SessionHandle) -> Result<Vec<Alarm>, String> {
    match handle
        .dispatch(openscl4_session::SessionCommand::ReadAlarms)
        .map_err(|error| error.to_string())?
        .wait()
        .await
    {
        Ok(CommandOutcome::Alarms(alarms)) => Ok(alarms),
        Ok(other) => Err(format!("unexpected alarm list outcome: {other:?}")),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, atomic::AtomicUsize};

    use super::*;
    use bytes::Bytes;
    use openscl4_models::{
        A3116_AUTO_POWER_OFF_COMMAND, A3116_EQUALIZER_BANDS_COMMAND,
        A3116_EQUALIZER_PRESET_COMMAND, AutoPowerOff, EqualizerSetting, ModelDriver,
        SOUND_MODE_COMMAND, SoundMode, SoundModeSetting,
    };
    use openscl4_session::{
        CommandError, ConnectionState, IoStage, SessionCommand, SessionError, SessionRunner,
    };
    use openscl4_transport::{
        ConnectTarget, LinkRx, LinkTx, RedactedMac, TransportError, TransportLink,
        TransportProvider,
    };
    use openscl4_transport_mock::{
        VirtualA3116, VirtualA3909, VirtualA3947, VirtualA3949, VirtualA3955, VirtualA3959,
        VirtualD1301, VirtualSoundcoreDevice,
    };

    async fn run(commands: Vec<ExecCommand>) -> Execution {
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
        let execution = execute(&handle, state, Readout::default(), commands, None).await;
        handle.close().await.expect("close session");
        execution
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
        let execution = run(vec![ExecCommand::Set(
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
        assert_eq!(execution.state.wearing_detection, Some(target));
        ensure_applied(&execution).expect("applied");
    }

    #[tokio::test]
    async fn a3954_spatial_profile_change_while_disabled_is_confirmed_by_the_cli() {
        let (provider, frames) = recording(VirtualSoundcoreDevice);
        let (handle, state) = ready_state(provider).await;
        let current_mode = state
            .spatial_audio
            .expect("the A3954 reports spatial audio")
            .mode
            .code();
        let target = if current_mode == "Movie" {
            "Gaming"
        } else {
            "Movie"
        };
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::SpatialAudio, Some("false".to_owned())),
                ExecCommand::Set(SettingId::SpatialAudioMode, Some(target.to_owned())),
            ],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert_eq!(execution.reports.len(), 2);
        assert!(
            execution
                .reports
                .iter()
                .all(|report| matches!(report.outcome, WriteOutcome::Applied(_))),
            "both the disable and the profile change are confirmed: {:?}",
            execution.reports
        );
        let spatial = execution
            .state
            .spatial_audio
            .expect("the fresh state reports spatial audio");
        assert!(
            !spatial.enabled,
            "the profile change keeps spatial audio off"
        );
        assert_eq!(spatial.mode.code(), target);
        let commands = sent_commands(&frames, ModelDriver::A3954);
        let enable = commands
            .iter()
            .position(|(command, _)| *command == [0x10, 0x81])
            .expect("the composite profile change enables spatial audio first");
        assert!(
            commands[enable + 1..]
                .iter()
                .any(|(command, _)| *command == [0x03, 0x87]),
            "the follow-up equalizer write disables spatial audio after the fresh read: {commands:x?}"
        );
        handle.close().await.expect("close session");
    }

    #[tokio::test]
    async fn an_unsupported_setting_stops_the_following_write() {
        let (provider, frames) = recording(VirtualSoundcoreDevice);
        let (handle, state) = ready_state(provider).await;
        let before = frames.lock().expect("frame log").len();
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::SerialNumber, Some("0123456789ABCDEF".to_owned())),
                ExecCommand::Set(SettingId::WearingDetection, Some("true".to_owned())),
            ],
            None,
        )
        .await;
        assert_eq!(execution.reports.len(), 1);
        assert!(matches!(
            execution.reports[0].outcome,
            WriteOutcome::Unsupported { .. }
        ));
        let error = ensure_applied(&execution).expect_err("unsupported setting must fail");
        assert!(error.to_string().contains("unsupported setting"));
        assert!(!error.to_string().contains("unconfirmed"));
        // The refused command stops the run before the following write frame.
        assert_eq!(
            frames.lock().expect("frame log").len(),
            before,
            "no frame may follow an unavailable setting refusal"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3116_auto_power_off_sends_the_legacy_interval_index_and_reads_it_back() {
        // The legacy identifiers select the one-based wire index: FiveMinutes
        // is one and SixtyMinutes is four, so `120m` can never mean 120 minutes.
        for (identifier, wire_index, duration) in
            [("FiveMinutes", 1u8, 0u8), ("SixtyMinutes", 4, 3)]
        {
            let (provider, frames) = recording(VirtualA3116);
            let (handle, state) = ready_state(provider).await;
            let execution = execute(
                &handle,
                state,
                Readout::default(),
                vec![ExecCommand::Set(
                    SettingId::AutoPowerOff,
                    Some(identifier.to_owned()),
                )],
                None,
            )
            .await;
            assert!(
                matches!(
                    &execution.reports[0].outcome,
                    WriteOutcome::Applied(Value::String(value)) if value == identifier
                ),
                "{identifier}: {:?}",
                execution.reports[0]
            );
            assert_eq!(
                execution.state.auto_power_off,
                Some(AutoPowerOff {
                    enabled: true,
                    duration,
                }),
                "{identifier} must be confirmed by a fresh state read"
            );
            let commands = sent_commands(&frames, ModelDriver::A3116);
            assert!(
                commands.iter().any(|(command, body)| {
                    *command == A3116_AUTO_POWER_OFF_COMMAND && body == &[wire_index]
                }),
                "{identifier}: the outgoing index is {wire_index}: {commands:x?}"
            );
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test]
    async fn a3116_auto_power_off_has_no_disabled_value() {
        let (provider, frames) = recording(VirtualA3116);
        let (handle, state) = ready_state(provider).await;
        let before = frames.lock().expect("frame log").len();
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::AutoPowerOff,
                Some("disabled".to_owned()),
            )],
            None,
        )
        .await;
        let error = ensure_applied(&execution).expect_err("A3116 has no disabled value");
        assert!(error.to_string().contains("not a valid option"), "{error}");
        assert_eq!(
            frames.lock().expect("frame log").len(),
            before,
            "a refused value must not send a frame"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3116_factory_preset_sends_the_one_byte_id_and_flat_curve() {
        let (provider, frames) = recording(VirtualA3116);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::PresetEqualizerProfile,
                Some("BassUp".to_owned()),
            )],
            None,
        )
        .await;
        assert!(
            matches!(
                &execution.reports[0].outcome,
                WriteOutcome::Applied(Value::OptionalString(Some(value))) if value == "BassUp"
            ),
            "{:?}",
            execution.reports[0]
        );
        assert_eq!(
            execution
                .state
                .equalizer
                .map(|equalizer| equalizer.preset_id),
            Some(0),
            "the fresh state reports the BassUp preset id"
        );
        let commands = sent_commands(&frames, ModelDriver::A3116);
        assert!(
            commands.contains(&(A3116_EQUALIZER_PRESET_COMMAND, vec![0])),
            "the preset id is one byte: {commands:x?}"
        );
        assert!(
            commands.contains(&(A3116_EQUALIZER_BANDS_COMMAND, vec![6; 9])),
            "the legacy presets also write their flat nine-band curve: {commands:x?}"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3116_custom_curve_is_written_under_the_legacy_custom_marker() {
        let (provider, frames) = recording(VirtualA3116);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::VolumeAdjustments,
                Some("-6,-5,-4,-3,-2,-1,0,1,2".to_owned()),
            )],
            None,
        )
        .await;
        assert!(
            matches!(
                &execution.reports[0].outcome,
                WriteOutcome::Applied(Value::I16Vec(values))
                    if values == &[-6, -5, -4, -3, -2, -1, 0, 1, 2]
            ),
            "{:?}",
            execution.reports[0]
        );
        assert_eq!(
            execution.state.equalizer,
            Some(EqualizerSetting {
                preset_id: 15,
                volume_adjustments: [-60, -50, -40, -30, -20, -10, 0, 10, 20, 0],
            }),
            "the shared curve keeps tenths and the custom marker is 0x0f"
        );
        let commands = sent_commands(&frames, ModelDriver::A3116);
        assert!(
            commands.contains(&(A3116_EQUALIZER_PRESET_COMMAND, vec![0x0f])),
            "the custom preset id is one byte: {commands:x?}"
        );
        assert!(
            commands.contains(&(
                A3116_EQUALIZER_BANDS_COMMAND,
                vec![0, 1, 2, 3, 4, 5, 6, 7, 8]
            )),
            "the whole-decibel curve is sent as the legacy band bytes: {commands:x?}"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3959_anc_subfields_are_written_as_sound_mode_blocks() {
        let (provider, frames) = recording(VirtualA3959);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::ManualNoiseCanceling, Some("3".to_owned())),
                ExecCommand::Set(
                    SettingId::AdaptiveNoiseCancelingSensitivityLevel,
                    Some("7".to_owned()),
                ),
                ExecCommand::Set(SettingId::WindNoiseSuppression, Some("false".to_owned())),
            ],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert_eq!(execution.reports.len(), 3);
        for report in &execution.reports {
            assert!(
                matches!(report.outcome, WriteOutcome::Applied(_)),
                "{report}"
            );
        }
        let modes = execution
            .state
            .a3959_sound_modes()
            .expect("the fresh A3959 state reports its sound modes");
        assert_eq!(modes.manual_noise_canceling, 3);
        assert_eq!(modes.adaptive_sensitivity, 7);
        assert!(!modes.wind_noise_suppression);
        let commands = sent_commands(&frames, ModelDriver::A3959);
        let writes = commands
            .iter()
            .filter(|(command, _)| *command == SOUND_MODE_COMMAND)
            .map(|(_, body)| body)
            .collect::<Vec<_>>();
        assert_eq!(writes.len(), 3, "one sound-mode block per sub-field");
        assert_eq!(writes[0][1], 0x35, "manual level 3 is the high nibble");
        assert_eq!(writes[1][5], 7, "the sensitivity byte carries the level");
        assert_eq!(writes[2][4] & 1, 0, "wind-noise suppression is disabled");
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3959_noise_canceling_mode_and_multi_scene_are_written_and_read_back() {
        let (provider, frames) = recording(VirtualA3959);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::NoiseCancelingMode, Some("Adaptive".to_owned())),
                ExecCommand::Set(
                    SettingId::MultiSceneNoiseCanceling,
                    Some("Indoor".to_owned()),
                ),
            ],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert_eq!(execution.reports.len(), 2);
        for report in &execution.reports {
            assert!(
                matches!(report.outcome, WriteOutcome::Applied(_)),
                "{report}"
            );
        }
        let modes = execution
            .state
            .a3959_sound_modes()
            .expect("the fresh A3959 state reports its sound modes");
        assert_eq!(
            modes.noise_canceling_mode,
            openscl4_models::A3959NoiseCancelingMode::Adaptive
        );
        assert_eq!(
            modes.multi_scene,
            Some(openscl4_models::A3959MultiScene::Indoor)
        );
        let writes = sound_mode_writes(&frames, ModelDriver::A3959);
        assert_eq!(
            writes[0][3],
            openscl4_models::A3959NoiseCancelingMode::Adaptive.wire(),
            "the automation-mode byte is the second sound-mode field: {writes:x?}"
        );
        assert_eq!(
            writes.last().map(|body| body[6]),
            Some(openscl4_models::A3959MultiScene::Indoor.wire()),
            "the last block carries the multi-scene scenario: {writes:x?}"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3959_adaptive_noise_canceling_is_refused_before_any_frame() {
        let (provider, frames) = recording(VirtualA3959);
        let (handle, state) = ready_state(provider).await;
        let before = frames.lock().expect("frame log").len();
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::AdaptiveNoiseCanceling, Some("3".to_owned())),
                ExecCommand::Set(SettingId::TouchTone, Some("false".to_owned())),
            ],
            None,
        )
        .await;
        let error = ensure_applied(&execution).expect_err("the information entry is read-only");
        assert!(error.to_string().contains("read only"), "{error}");
        assert_eq!(
            frames.lock().expect("frame log").len(),
            before,
            "the read-only refusal and the following write must send no frame"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3949_custom_curve_is_unavailable_before_any_frame() {
        let (provider, frames) = recording(VirtualA3949);
        let (handle, state) = ready_state(provider).await;
        let before = frames.lock().expect("frame log").len();
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(
                    SettingId::VolumeAdjustments,
                    Some("10,10,10,10,10,10,10,10".to_owned()),
                ),
                ExecCommand::Set(SettingId::TouchTone, Some("false".to_owned())),
            ],
            None,
        )
        .await;
        assert_eq!(execution.reports.len(), 1);
        assert!(matches!(
            execution.reports[0].outcome,
            WriteOutcome::Unsupported { .. }
        ));
        let error = ensure_applied(&execution).expect_err("the custom curve must be refused");
        assert!(error.to_string().contains("unsupported setting for A3949"));
        assert_eq!(
            frames.lock().expect("frame log").len(),
            before,
            "the refused curve and the following touch-tone write must send no frame"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3909_custom_curve_is_reported_as_an_acknowledgement_only() {
        let (provider, _frames) = recording(VirtualA3909);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::VolumeAdjustments,
                Some("6,3,0,-3,-6,1,-1,-2".to_owned()),
            )],
            None,
        )
        .await;
        assert!(
            matches!(execution.reports[0].outcome, WriteOutcome::Accepted),
            "a custom A3909 curve is confirmed by its acknowledgement only: {:?}",
            execution.reports[0]
        );
        let line = execution.reports[0].to_string();
        assert!(line.contains("accepted (acknowledged)"), "{line}");
        assert!(!line.contains("applied"), "{line}");
        // The old curve is not echoed as the result of the acknowledgement.
        assert!(!line.contains("I16Vec"), "{line}");
        handle.close().await.expect("close the session");
    }

    #[test]
    fn ambiguous_a3909_acknowledgement_is_reported_as_a_pre_write_refusal() {
        let cause = CommandError::AcknowledgementAmbiguous {
            command: openscl4_models::A3909_EQUALIZER_COMMAND,
        };
        let report = WriteReport {
            setting_id: SettingId::VolumeAdjustments,
            outcome: WriteFailure::Command(cause.clone()).into(),
        };

        assert!(matches!(
            &report.outcome,
            WriteOutcome::RejectedBeforeWrite(error) if error == &cause
        ));
        assert_eq!(
            report.to_string(),
            format!("volumeAdjustments: rejected before transmission: {cause}")
        );
    }

    #[tokio::test]
    async fn a3909_factory_preset_is_confirmed_by_a_fresh_read() {
        let (provider, _frames) = recording(VirtualA3909);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::PresetEqualizerProfile,
                Some("Piano".to_owned()),
            )],
            None,
        )
        .await;
        assert!(
            matches!(
                &execution.reports[0].outcome,
                WriteOutcome::Applied(Value::OptionalString(Some(value))) if value == "Piano"
            ),
            "{:?}",
            execution.reports[0]
        );
        assert_eq!(
            execution
                .state
                .equalizer
                .map(|equalizer| equalizer.preset_id),
            Some(14),
            "the fresh state reports the Piano preset id"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a_get_after_set_reports_the_confirmed_value() {
        let execution = run(vec![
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
    async fn a3954_reselecting_the_reported_mode_keeps_the_intensity_position() {
        let (provider, frames) = recording(VirtualSoundcoreDevice);
        let (handle, _) = ready_state(provider).await;
        // Put the virtual Liberty 4 Pro at noise canceling position 8 first.
        let outcome = handle
            .dispatch(SessionCommand::SetSoundMode(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 8,
            }))
            .expect("queue the position write")
            .wait()
            .await
            .expect("confirm the position write");
        let CommandOutcome::Applied(state) = outcome else {
            panic!("the position write was not applied");
        };
        assert_eq!(
            state.sound_mode_setting().map(|setting| setting.position),
            Some(8)
        );

        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::AmbientSoundMode,
                Some("NoiseCanceling".to_owned()),
            )],
            None,
        )
        .await;
        assert!(
            matches!(execution.reports[0].outcome, WriteOutcome::Applied(_)),
            "{:?}",
            execution.reports[0]
        );
        assert_eq!(
            execution
                .state
                .sound_mode_setting()
                .map(|setting| setting.position),
            Some(8),
            "re-selecting the reported mode must keep the intensity position"
        );
        let commands = sent_commands(&frames, ModelDriver::A3954);
        let last_mode = commands
            .iter()
            .rev()
            .find(|(command, _)| *command == SOUND_MODE_COMMAND)
            .expect("the mode write frame");
        assert_eq!(last_mode.1[0], SoundMode::NoiseCanceling.wire());
        assert_eq!(last_mode.1[1], 8, "position 8 is kept, not reset to 11");

        // A real mode change still uses the legacy default position.
        let execution = execute(
            &handle,
            execution.state,
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::AmbientSoundMode,
                Some("Normal".to_owned()),
            )],
            None,
        )
        .await;
        assert_eq!(
            execution
                .state
                .sound_mode_setting()
                .map(|setting| setting.position),
            Some(6),
            "a mode change keeps the legacy default position"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a_lost_link_after_a_write_reports_the_uncertain_outcome() {
        let armed = Arc::new(AtomicUsize::new(0));
        let device = ArmingDevice {
            radio: Arc::new(VirtualSoundcoreDevice::with_shared_state()),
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
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::WearingDetection,
                Some("true".to_owned()),
            )],
            None,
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

    #[tokio::test]
    async fn a3954_anc_strength_is_restored_after_a_normal_mode_cycle() {
        let (provider, frames) = recording(VirtualSoundcoreDevice);
        let (handle, _) = ready_state(provider).await;
        // The run starts from a confirmed noise-canceling position of 10.
        let initial = confirmed_sound_mode(
            &handle,
            SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 10,
            },
        )
        .await;

        let execution = execute(
            &handle,
            initial,
            Readout::default(),
            vec![ambient_mode("Normal"), ambient_mode("NoiseCanceling")],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        for report in &execution.reports {
            assert!(
                matches!(report.outcome, WriteOutcome::Applied(_)),
                "{report}"
            );
        }
        // The setup write then the cycle: normal is the centre and noise
        // canceling returns to the remembered position instead of the default 11.
        assert_eq!(
            sound_mode_positions(&frames, ModelDriver::A3954),
            vec![10, 6, 10],
            "the full cycle keeps the noise-canceling strength"
        );
        assert_eq!(
            execution.state.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 10,
            }),
            "the fresh read-back confirms the restored strength"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3954_first_transition_to_a_mode_uses_the_legacy_default_position() {
        let (provider, frames) = recording(VirtualSoundcoreDevice);
        let (handle, _) = ready_state(provider).await;
        let normal = confirmed_sound_mode(&handle, SoundModeSetting::NORMAL).await;

        // Nothing was remembered for either strength in this run.
        let execution = execute(
            &handle,
            normal,
            Readout::default(),
            vec![ambient_mode("NoiseCanceling")],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert_eq!(
            sound_mode_positions(&frames, ModelDriver::A3954),
            vec![6, 7],
            "an unknown noise-canceling strength starts at the legacy minimum"
        );

        // A fresh run from normal again: transparency also starts at its
        // legacy minimum.
        let normal = confirmed_sound_mode(&handle, SoundModeSetting::NORMAL).await;
        let execution = execute(
            &handle,
            normal,
            Readout::default(),
            vec![ambient_mode("Transparency")],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert_eq!(
            sound_mode_positions(&frames, ModelDriver::A3954),
            vec![6, 7, 6, 5],
            "an unknown transparency strength starts at the legacy minimum"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3954_anc_and_transparency_strengths_are_remembered_independently() {
        let (provider, frames) = recording(VirtualSoundcoreDevice);
        let (handle, _) = ready_state(provider).await;
        // The device reports transparency at strength 4 (slider position 2), so
        // the run remembers it while noise canceling stays at its default.
        let initial = confirmed_sound_mode(
            &handle,
            SoundModeSetting {
                mode: SoundMode::Transparency,
                position: 2,
            },
        )
        .await;

        let execution = execute(
            &handle,
            initial,
            Readout::default(),
            vec![
                ambient_mode("NoiseCanceling"),
                ambient_mode("Transparency"),
                ambient_mode("NoiseCanceling"),
            ],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert_eq!(
            sound_mode_positions(&frames, ModelDriver::A3954),
            vec![2, 7, 2, 7],
            "each mode restores its own remembered strength"
        );
        assert_eq!(
            execution.state.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 7,
            })
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn a_mode_write_acknowledged_without_application_publishes_the_fresh_read_back() {
        // One connection: the device reports noise canceling at position 10 and
        // answers the first sound-mode write with a device acknowledgement while
        // its state response reports noise canceling at position 8 instead of
        // applying the requested normal mode.
        let (provider, frames) = recording(VirtualSoundcoreDevice::with_first_sound_mode_mismatch(
            SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 10,
            },
            SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 8,
            },
        ));
        let (handle, initial) = ready_state(provider).await;
        assert_eq!(
            initial.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 10,
            }),
            "the setup link starts from the device's confirmed mode"
        );

        let execution = execute(
            &handle,
            initial,
            Readout::default(),
            vec![
                ambient_mode("Normal"),
                ExecCommand::Get(SettingId::ManualNoiseCanceling),
                ambient_mode("Normal"),
                ambient_mode("NoiseCanceling"),
            ],
            None,
        )
        .await;
        // The device sent its acknowledgement: the write reached the wire, so
        // the typed failure below is the read-back mismatch, not a missed ACK.
        assert!(
            received_commands(&frames, ModelDriver::A3954)
                .iter()
                .filter(|(command, body)| *command == SOUND_MODE_COMMAND && body.is_empty())
                .count()
                == 3,
            "the virtual device must acknowledge the sound-mode write: {:x?}",
            received_commands(&frames, ModelDriver::A3954)
        );
        match &execution.reports[0].outcome {
            WriteOutcome::Unconfirmed(CommandError::ModeMismatch {
                requested,
                observed,
            }) => {
                assert_eq!(
                    *requested,
                    SoundModeSetting {
                        mode: SoundMode::Normal,
                        position: 6,
                    }
                );
                assert_eq!(
                    *observed,
                    SoundModeSetting {
                        mode: SoundMode::NoiseCanceling,
                        position: 8,
                    },
                    "the mismatch carries the device's fresh confirmed mode"
                );
            }
            other => {
                panic!("a write the device reported differently is a confirmed mismatch: {other:?}")
            }
        }
        let [(SettingId::ManualNoiseCanceling, Setting::I32Range { value: 2, .. })] =
            execution.table_items.as_slice()
        else {
            panic!(
                "the next read must report the fresh intensity: {:?}",
                execution.table_items
            );
        };
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert!(
            execution.reports[1..]
                .iter()
                .all(|report| matches!(report.outcome, WriteOutcome::Applied(_))),
            "{:?}",
            execution.reports
        );
        assert_eq!(
            sound_mode_positions(&frames, ModelDriver::A3954),
            vec![6, 6, 8],
            "the failed write sends the requested 6, then the real mode change \
             restores the remembered 8 instead of the stale 10"
        );
        assert_eq!(
            execution.state.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::NoiseCanceling,
                position: 8,
            })
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn a_manual_strength_does_not_restore_a_mode_changed_after_initial_read() {
        let radio = Arc::new(VirtualSoundcoreDevice::with_shared_state());
        let (provider, frames) = recording(ArmingDevice {
            radio: Arc::clone(&radio),
            arm: Arc::new(AtomicUsize::new(0)),
        });
        let (handle, state) = ready_state(provider).await;
        change_sound_mode_on_device(&radio, [2, 6, 0, 0]).await;

        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::ManualNoiseCanceling, Some("2".to_owned())),
                ExecCommand::Get(SettingId::AmbientSoundMode),
            ],
            None,
        )
        .await;
        assert!(sound_mode_positions(&frames, ModelDriver::A3954).is_empty());
        assert_eq!(execution.state.sound_mode, Some(SoundMode::Normal));
        assert!(matches!(
            execution.reports[0].outcome,
            WriteOutcome::RejectedBeforeWrite(CommandError::RejectedBeforeWrite(
                openscl4_models::ModelError::SoundModeChanged {
                    expected: SoundMode::NoiseCanceling,
                    observed: Some(SoundMode::Normal),
                },
            ))
        ));
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_link_keeps_the_fresh_pre_read_for_the_following_get() {
        let radio = Arc::new(VirtualSoundcoreDevice::with_shared_state());
        let armed = Arc::new(AtomicUsize::new(0));
        let (handle, state) = ready_state(ArmingDevice {
            radio: Arc::clone(&radio),
            arm: Arc::clone(&armed),
        })
        .await;
        change_sound_mode_on_device(&radio, [0, 8, 0, 0]).await;
        armed.store(2, std::sync::atomic::Ordering::SeqCst);

        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ambient_mode("Normal"),
                ExecCommand::Get(SettingId::ManualNoiseCanceling),
            ],
            None,
        )
        .await;
        assert!(matches!(
            execution.reports[0].outcome,
            WriteOutcome::Unconfirmed(_)
        ));
        assert_eq!(
            handle
                .subscribe()
                .borrow()
                .last_confirmed
                .and_then(DeviceState::sound_mode_setting)
                .map(|setting| setting.position),
            Some(8),
        );
        assert!(matches!(
            execution.table_items.as_slice(),
            [(
                SettingId::ManualNoiseCanceling,
                Setting::I32Range { value: 2, .. }
            )]
        ));
    }

    async fn change_sound_mode_on_device(
        radio: &openscl4_transport_mock::SharedVirtualSoundcoreDevice,
        body: [u8; 4],
    ) {
        let (link, _) = radio.connect_with_fault_injection();
        let (mut tx, _) = link.split();
        let frame = openscl4_protocol::encode_frame(
            openscl4_protocol::Direction::Outbound,
            SOUND_MODE_COMMAND,
            &body,
        )
        .expect("virtual device mode frame");
        tx.send(frame).await.expect("change the device mode");
        tx.close().await;
    }

    #[tokio::test]
    async fn a3954_manual_strengths_are_written_as_slider_positions() {
        let (provider, frames) = recording(VirtualSoundcoreDevice);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::ManualNoiseCanceling, Some("2".to_owned())),
                ExecCommand::Get(SettingId::ManualNoiseCanceling),
                ExecCommand::Set(SettingId::AmbientSoundMode, Some("Transparency".to_owned())),
                ExecCommand::Set(SettingId::ManualTransparency, Some("4".to_owned())),
                ExecCommand::Get(SettingId::ManualTransparency),
                ExecCommand::Set(SettingId::AmbientSoundMode, Some("Normal".to_owned())),
            ],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert_eq!(execution.reports.len(), 4);
        for report in &execution.reports {
            assert!(
                matches!(report.outcome, WriteOutcome::Applied(_)),
                "{report}"
            );
        }
        // The confirmed reads report the legacy strengths: the noise-canceling
        // write moves the slider to 8 (strength 2) and the transparency write to
        // 2 (strength 4), each confirmed by a fresh read.
        let values = execution
            .table_items
            .iter()
            .map(|(setting_id, setting)| (*setting_id, setting.clone().into()))
            .collect::<Vec<_>>();
        assert!(
            matches!(
                values.as_slice(),
                [
                    (SettingId::ManualNoiseCanceling, Value::I32(2)),
                    (SettingId::ManualTransparency, Value::I32(4)),
                ]
            ),
            "{values:?}"
        );
        assert_eq!(
            sound_mode_positions(&frames, ModelDriver::A3954),
            vec![8, 5, 2, 6],
            "each manual strength is the legacy slider position of its mode"
        );
        assert_eq!(
            execution.state.sound_mode_setting(),
            Some(SoundModeSetting {
                mode: SoundMode::Normal,
                position: 6,
            })
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn d1301_sleep_audio_keeps_one_legacy_setting_and_writes_in_order() {
        let (provider, frames) = recording(VirtualD1301);
        let (handle, state) = ready_state(provider).await;
        let setting = SettingId::AutoSwitchOnceAsleep;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(setting, Some("KeepAudio".to_owned())),
                ExecCommand::Get(setting),
                ExecCommand::Set(setting, Some("PlayLocalAudio".to_owned())),
                ExecCommand::Get(setting),
                ExecCommand::Set(setting, Some("PauseAudio".to_owned())),
                ExecCommand::Get(setting),
                ExecCommand::Set(setting, Some("PauseAudio".to_owned())),
            ],
            None,
        )
        .await;
        ensure_applied(&execution).expect("all legacy sleep-audio choices apply");
        let observed: Vec<_> = execution
            .table_items
            .iter()
            .map(|(_, setting)| Value::from(setting.clone()))
            .collect();
        assert_eq!(
            observed,
            ["KeepAudio", "PlayLocalAudio", "PauseAudio"].map(Value::from)
        );
        assert_eq!(execution.reports.len(), 4, "one report per user command");
        let writes: Vec<_> = sent_commands(&frames, ModelDriver::D1301)
            .into_iter()
            .filter(|(command, _)| matches!(*command, [0x15, 0x85] | [0x15, 0x8f]))
            .collect();
        assert_eq!(
            writes,
            [
                (
                    openscl4_models::d1301::AUTO_SWITCH_ONCE_ASLEEP_COMMAND,
                    vec![0]
                ),
                (
                    openscl4_models::d1301::AUTO_SWITCH_ONCE_ASLEEP_COMMAND,
                    vec![1]
                ),
                ([0x15, 0x85], vec![0xff, 0xff, 0xff, 1]),
                ([0x15, 0x85], vec![0xff, 0xff, 0xff, 0]),
            ],
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test(start_paused = true)]
    async fn d1301_reports_the_confirmed_choice_when_the_action_write_is_interrupted() {
        let (mut provider, frames) = recording(VirtualD1301);
        provider.interrupt_on = Some(
            openscl4_protocol::encode_frame(
                openscl4_protocol::Direction::Outbound,
                [0x15, 0x85],
                &[0xff, 0xff, 0xff, 1],
            )
            .expect("post-sleep action frame"),
        );
        let (handle, state) = ready_state(provider).await;
        let setting = SettingId::AutoSwitchOnceAsleep;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(setting, Some("KeepAudio".to_owned())),
                ExecCommand::Set(setting, Some("PlayLocalAudio".to_owned())),
                ExecCommand::Get(setting),
                ExecCommand::Set(setting, Some("PauseAudio".to_owned())),
            ],
            None,
        )
        .await;
        assert!(matches!(
            execution.reports[0].outcome,
            WriteOutcome::Applied(_)
        ));
        // The post-sleep action frame reached the transport before the link
        // reported Disconnected. Its confirmation is therefore Unconfirmed
        // with that cause; the enable flag confirmed before it stays partial.
        assert!(matches!(
            execution.reports[1].outcome,
            WriteOutcome::SleepAudioPartial {
                observed: Some(SleepAudio {
                    enabled: Some(true),
                    action: PostSleepAudio::Pause,
                }),
                cause: WriteFailure::Command(CommandError::Unconfirmed(SessionError::Transport {
                    stage: IoStage::Send,
                    error: TransportError::Disconnected,
                },)),
            }
        ));
        assert_eq!(
            execution.state.sleep_audio,
            Some(SleepAudio {
                enabled: Some(true),
                action: PostSleepAudio::Pause,
            })
        );
        assert!(
            matches!(&execution.table_items[0].1, Setting::Select { value, .. } if value == "PauseAudio")
        );
        assert!(
            matches!(execution.reports[2].outcome, WriteOutcome::Rejected(_)),
            "a write attempted after disconnect cannot be reported applied: {}",
            execution.reports[2]
        );
        let report = execution.reports[1].to_string();
        assert!(
            report.contains("partially applied") && report.contains("PauseAudio"),
            "{report}"
        );
        let writes: Vec<_> = sent_commands(&frames, ModelDriver::D1301)
            .into_iter()
            .filter(|(command, _)| matches!(*command, [0x15, 0x85] | [0x15, 0x8f]))
            .collect();
        assert_eq!(
            writes,
            [
                ([0x15, 0x8f], vec![0]),
                ([0x15, 0x8f], vec![1]),
                ([0x15, 0x85], vec![0xff, 0xff, 0xff, 1]),
            ]
        );
    }

    #[test]
    fn liberty_5_reports_adaptive_as_current_even_when_it_is_not_selectable() {
        let model = ModelDriver::A3957;
        let mut decoder = openscl4_protocol::FrameDecoder::new(model.framing());
        decoder.push(include_bytes!("../../../core/data/a3957-pilot-state.bin"));
        let mut body = decoder
            .next_frame()
            .expect("valid fixture")
            .expect("state frame")
            .body
            .to_vec();
        // The masked legacy fixture reports Manual. The legacy enum also
        // recognizes 1 as an observed, non-selectable Adaptive mode.
        body[122] = 1;
        let state = model
            .decode_confirmed_state(&body)
            .expect("known state layout");
        let readout = Readout::default();
        let setting = catalog::setting(&state, &readout, SettingId::NoiseCancelingMode);
        assert!(
            matches!(setting, Some(Setting::Select { ref value, ref setting })
            if value == "Adaptive" && setting.options == ["Manual", "Transportation"]),
            "{setting:?}"
        );
        let setting = setting.expect("available ANC mode");
        parse::setting_value(&setting, Some("Adaptive".to_owned()))
            .expect_err("Adaptive is not selectable");
        parse::setting_value(&setting, Some("Manual".to_owned())).expect("Manual is selectable");
    }

    #[tokio::test(start_paused = true)]
    async fn liberty_5_and_dual_battery_keep_the_legacy_sound_mode_controls() {
        let (handle, state) = ready_state(openscl4_transport_mock::VirtualA3957).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(
                    SettingId::NoiseCancelingMode,
                    Some("Transportation".to_owned()),
                ),
                ExecCommand::Set(SettingId::TransportationMode, Some("Car".to_owned())),
                ExecCommand::Set(
                    SettingId::TransparencyMode,
                    Some("FullyTransparent".to_owned()),
                ),
                ExecCommand::Set(SettingId::WindNoiseSuppression, Some("true".to_owned())),
                ExecCommand::Get(SettingId::WindNoiseDetected),
            ],
            None,
        )
        .await;
        ensure_applied(&execution).expect("Liberty 5 submodes apply through the session");
        assert!(matches!(
            execution.table_items.as_slice(),
            [(SettingId::WindNoiseDetected, Setting::Information { .. })]
        ));
        handle.close().await.expect("close the session");

        for (handle, state) in [
            ready_state(openscl4_transport_mock::VirtualA3936).await,
            ready_state(openscl4_transport_mock::VirtualA3952).await,
            ready_state(openscl4_transport_mock::VirtualA3968).await,
        ] {
            let execution = execute(
                &handle,
                state,
                Readout::default(),
                vec![
                    ExecCommand::Set(SettingId::NoiseCancelingMode, Some("Manual".to_owned())),
                    ExecCommand::Set(SettingId::ManualNoiseCanceling, Some("Strong".to_owned())),
                    ExecCommand::Get(SettingId::ManualNoiseCanceling),
                    ExecCommand::Set(
                        SettingId::TransparencyMode,
                        Some("FullyTransparent".to_owned()),
                    ),
                    ExecCommand::Set(SettingId::WindNoiseSuppression, Some("true".to_owned())),
                    ExecCommand::Get(SettingId::AdaptiveNoiseCanceling),
                ],
                None,
            )
            .await;
            ensure_applied(&execution).expect("dual-battery submodes apply through the session");
            assert!(
                matches!(&execution.table_items[0].1, Setting::Select { value, .. } if value == "Strong")
            );
            assert!(
                matches!(&execution.table_items[1].1, Setting::Information { value, .. }
                if ["LowNoise", "MediumNoise", "HighNoise"].contains(&value.as_str()))
            );
            handle.close().await.expect("close the session");
        }
    }

    #[tokio::test]
    async fn d1301_prompt_flags_are_written_and_read_back() {
        let (provider, _frames) = recording(VirtualD1301);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::AutoPowerOffPrompt, Some("true".to_owned())),
                ExecCommand::Set(SettingId::ListeningModePrompt, Some("false".to_owned())),
                ExecCommand::Set(SettingId::NoiseCancelingPrompt, Some("false".to_owned())),
                ExecCommand::Set(
                    SettingId::IncomingCallsDuringBluetoothMode,
                    Some("true".to_owned()),
                ),
            ],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert_eq!(execution.reports.len(), 4);
        for report in &execution.reports {
            assert!(
                matches!(report.outcome, WriteOutcome::Applied(_)),
                "{report}"
            );
        }
        assert_eq!(
            (
                execution.state.settings.auto_power_off_prompt,
                execution.state.settings.listening_mode_prompt,
                execution.state.settings.noise_canceling_prompt,
                execution
                    .state
                    .settings
                    .incoming_calls_during_bluetooth_mode,
            ),
            (Some(true), Some(false), Some(false), Some(true)),
            "each prompt flag is confirmed by a fresh state read"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3955_adaptive_noise_canceling_is_read_only_before_any_frame() {
        let (provider, frames) = recording(VirtualA3955);
        let (handle, state) = ready_state(provider).await;
        let information = catalog::setting(
            &state,
            &Readout::default(),
            SettingId::AdaptiveNoiseCanceling,
        )
        .expect("the P40i reports its adaptive level");
        assert!(
            matches!(
                information,
                Setting::Information {
                    ref value,
                    ref translated_value,
                } if value == "Weak" && translated_value == "Weak"
            ),
            "{information:?}"
        );
        let before = frames.lock().expect("frame log").len();
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(SettingId::AdaptiveNoiseCanceling, Some("3".to_owned())),
                ExecCommand::Set(SettingId::TouchTone, Some("false".to_owned())),
            ],
            None,
        )
        .await;
        let error = ensure_applied(&execution).expect_err("the information entry is read-only");
        assert!(error.to_string().contains("read only"), "{error}");
        assert_eq!(
            frames.lock().expect("frame log").len(),
            before,
            "the read-only refusal and the following write must send no frame"
        );
        handle.close().await.expect("close the session");
    }

    #[tokio::test]
    async fn a3947_and_a3955_extended_submodes_are_written_and_read_back() {
        // Liberty 4 NC: the noise-canceling automation mode is a single ordered
        // step while the ambient mode already reports noise canceling.
        let (provider, frames) = recording(VirtualA3947);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![ExecCommand::Set(
                SettingId::NoiseCancelingMode,
                Some("Adaptive".to_owned()),
            )],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        assert!(matches!(
            execution.reports[0].outcome,
            WriteOutcome::Applied(_)
        ));
        assert_eq!(
            execution
                .state
                .extended_sound_modes
                .and_then(|modes| modes.noise_canceling_mode),
            Some(openscl4_models::NoiseCancelingMode::Adaptive)
        );
        assert!(
            !sound_mode_writes(&frames, ModelDriver::A3947).is_empty(),
            "the sub-mode change sends its sound-mode block"
        );
        handle.close().await.expect("close the session");

        // P40i: the multi-scene scenario and the noise-canceling automation mode
        // are reported by the extended block and written through the session.
        let (provider, frames) = recording(VirtualA3955);
        let (handle, state) = ready_state(provider).await;
        let execution = execute(
            &handle,
            state,
            Readout::default(),
            vec![
                ExecCommand::Set(
                    SettingId::MultiSceneNoiseCanceling,
                    Some("Indoor".to_owned()),
                ),
                ExecCommand::Set(SettingId::NoiseCancelingMode, Some("Adaptive".to_owned())),
            ],
            None,
        )
        .await;
        assert!(execution.error.is_none(), "{:?}", execution.error);
        for report in &execution.reports {
            assert!(
                matches!(report.outcome, WriteOutcome::Applied(_)),
                "{report}"
            );
        }
        let extended = execution
            .state
            .extended_sound_modes
            .expect("the fresh P40i state reports the extended block");
        assert_eq!(
            extended.multi_scene_noise_canceling,
            Some(openscl4_models::MultiSceneNoiseCanceling::Indoor)
        );
        assert_eq!(
            extended.noise_canceling_mode,
            Some(openscl4_models::NoiseCancelingMode::Adaptive)
        );
        assert!(
            !sound_mode_writes(&frames, ModelDriver::A3955).is_empty(),
            "the sub-mode changes send their sound-mode blocks"
        );
        handle.close().await.expect("close the session");
    }

    /// A provider that records every frame the session sends.
    struct RecordingProvider<P> {
        inner: P,
        frames: FrameLog,
        interrupt_on: Option<Bytes>,
    }

    type FrameLog = Arc<Mutex<Vec<Vec<u8>>>>;

    fn recording<P: TransportProvider>(inner: P) -> (RecordingProvider<P>, FrameLog) {
        let frames: FrameLog = Arc::new(Mutex::new(Vec::new()));
        (
            RecordingProvider {
                inner,
                frames: Arc::clone(&frames),
                interrupt_on: None,
            },
            frames,
        )
    }

    #[async_trait::async_trait]
    impl<P> TransportProvider for RecordingProvider<P>
    where
        P: TransportProvider,
    {
        async fn connect(
            &self,
            target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let link = self.inner.connect(target).await?;
            Ok(Box::new(RecordingLink {
                inner: link,
                frames: Arc::clone(&self.frames),
                interrupt_on: self.interrupt_on.clone(),
            }))
        }
    }

    struct RecordingLink {
        inner: Box<dyn TransportLink>,
        frames: FrameLog,
        interrupt_on: Option<Bytes>,
    }

    impl TransportLink for RecordingLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
            let (tx, rx) = self.inner.split();
            (
                Box::new(RecordingTx {
                    inner: tx,
                    frames: Arc::clone(&self.frames),
                    interrupt_on: self.interrupt_on,
                }),
                Box::new(RecordingRx {
                    inner: rx,
                    frames: self.frames,
                }),
            )
        }
    }

    struct RecordingRx {
        inner: Box<dyn LinkRx>,
        frames: FrameLog,
    }

    #[async_trait::async_trait]
    impl LinkRx for RecordingRx {
        async fn recv(&mut self) -> Result<Bytes, TransportError> {
            let data = self.inner.recv().await?;
            self.frames.lock().expect("frame log").push(data.to_vec());
            Ok(data)
        }
    }

    struct RecordingTx {
        inner: Box<dyn LinkTx>,
        frames: FrameLog,
        interrupt_on: Option<Bytes>,
    }

    #[async_trait::async_trait]
    impl LinkTx for RecordingTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            self.frames.lock().expect("frame log").push(data.to_vec());
            if self.interrupt_on.as_ref() == Some(&data) {
                return Err(TransportError::Disconnected);
            }
            self.inner.send(data).await
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }

    /// Opens a session on a provider and waits for its first confirmed state.
    async fn ready_state<P: TransportProvider>(provider: P) -> (SessionHandle, DeviceState) {
        let handle = SessionRunner::start(
            provider,
            ConnectTarget {
                mac: RedactedMac::from_octets([0; 6]),
                service: None,
            },
        );
        let view = handle.confirmed_view().await.expect("confirmed state");
        let ConnectionState::Ready(state) = view.connection else {
            panic!("expected a ready state");
        };
        (handle, state)
    }

    /// Decodes the commands and bodies of the frames the session sent.
    fn sent_commands(frames: &FrameLog, model: ModelDriver) -> Vec<([u8; 2], Vec<u8>)> {
        commands_in_direction(frames, model, openscl4_protocol::Direction::Outbound)
    }

    /// Decodes the commands and bodies of the frames the session received.
    fn received_commands(frames: &FrameLog, model: ModelDriver) -> Vec<([u8; 2], Vec<u8>)> {
        commands_in_direction(frames, model, openscl4_protocol::Direction::Inbound)
    }

    fn commands_in_direction(
        frames: &FrameLog,
        model: ModelDriver,
        direction: openscl4_protocol::Direction,
    ) -> Vec<([u8; 2], Vec<u8>)> {
        let mut decoder = openscl4_protocol::FrameDecoder::new(model.framing());
        for frame in frames.lock().expect("frame log").iter() {
            decoder.push(frame);
        }
        let mut commands = Vec::new();
        while let Some(frame) = decoder.next_frame().expect("valid recorded frame") {
            if frame.direction == direction {
                commands.push((frame.command, frame.body.to_vec()));
            }
        }
        commands
    }

    /// The `06 81` bodies the session sent, in order.
    fn sound_mode_writes(frames: &FrameLog, model: ModelDriver) -> Vec<Vec<u8>> {
        sent_commands(frames, model)
            .into_iter()
            .filter(|(command, _)| *command == SOUND_MODE_COMMAND)
            .map(|(_, body)| body)
            .collect()
    }

    /// The sound-mode positions carried by the `06 81` writes, in order.
    fn sound_mode_positions(frames: &FrameLog, model: ModelDriver) -> Vec<u8> {
        sound_mode_writes(frames, model)
            .iter()
            .map(|body| body[1])
            .collect()
    }

    /// One `--set ambientSoundMode=<mode>` operation.
    fn ambient_mode(mode: &str) -> ExecCommand {
        ExecCommand::Set(SettingId::AmbientSoundMode, Some(mode.to_owned()))
    }

    /// Applies a sound-mode write on the virtual device and returns its
    /// confirmed state.
    async fn confirmed_sound_mode(
        handle: &SessionHandle,
        setting: SoundModeSetting,
    ) -> DeviceState {
        let outcome = handle
            .dispatch(SessionCommand::SetSoundMode(setting))
            .expect("queue the sound-mode write")
            .wait()
            .await
            .expect("confirm the sound-mode write");
        match outcome {
            CommandOutcome::Applied(state) => state,
            other => panic!("expected an applied sound-mode write, got {other:?}"),
        }
    }

    /// A virtual device whose next send loses the link after the write reaches
    /// the responder.
    struct ArmingDevice {
        radio: Arc<openscl4_transport_mock::SharedVirtualSoundcoreDevice>,
        arm: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl TransportProvider for ArmingDevice {
        async fn connect(
            &self,
            _target: &ConnectTarget,
        ) -> Result<Box<dyn TransportLink>, TransportError> {
            let (link, disconnect) = self.radio.connect_with_fault_injection();
            Ok(Box::new(ArmLink {
                inner: link,
                disconnect,
                arm: Arc::clone(&self.arm),
            }))
        }
    }

    struct ArmLink {
        inner: Box<dyn TransportLink>,
        disconnect: openscl4_transport_mock::MockDisconnect,
        arm: Arc<AtomicUsize>,
    }

    impl TransportLink for ArmLink {
        fn split(self: Box<Self>) -> (Box<dyn LinkTx>, Box<dyn LinkRx>) {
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
        inner: Box<dyn LinkTx>,
        disconnect: openscl4_transport_mock::MockDisconnect,
        arm: Arc<AtomicUsize>,
    }

    #[async_trait::async_trait]
    impl LinkTx for ArmTx {
        async fn send(&mut self, data: Bytes) -> Result<(), TransportError> {
            self.inner.send(data).await?;
            let remaining = self.arm.load(std::sync::atomic::Ordering::SeqCst);
            if remaining > 0 {
                self.arm
                    .store(remaining - 1, std::sync::atomic::Ordering::SeqCst);
                if remaining == 1 {
                    self.disconnect.disconnect();
                }
            }
            Ok(())
        }

        async fn close(&mut self) {
            self.inner.close().await;
        }
    }
}
