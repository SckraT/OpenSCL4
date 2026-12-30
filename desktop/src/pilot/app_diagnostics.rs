//! The modular window's diagnostics page backend: three read-only probes, their review and the local archive.
//!
//! The page is a step flow (`device` → `capture` → `review` → `done`). Entering the page enables the session's opt-in
//! frame capture, so the page owns a capture while it is shown and the review can export the exchange the connection
//! produced. Start runs the fixed three-probe catalog through [`SessionHandle::run_diagnostics_in_generation`], so
//! every probe is an ordinary typed command stamped with the connection generation the page saw. The run's per-probe
//! progress comes from the session's own `CommandCompleted` events, so the page shows `N of 3 probes` while the
//! remaining probes are still in flight.
//!
//! The report is a value: it holds the typed probe results and the sanitized capture from the same connection. The
//! optional note is user text that reaches the local manifest through [`DiagnosticSession::with_note`] before
//! [`SessionHandle::export_diagnostics_report`]; it never enters the prefilled issue URL. An unidentified device
//! returns [`DiagnosticRunError::Unidentified`] before any probe frame, so the page says the probes are unavailable
//! and offers only the capture export ([`SessionHandle::export_diagnostics`]): the capture stays on from the page
//! entry, the archive carries the frames captured while the page was open (it may carry none), its manifest has no
//! probes, and the page offers no issue because there is no report to prefill it from.
//!
//! The destination is chosen through an injected seam: the production window opens the platform's save dialog on a
//! blocking thread, while the headless tests supply the temporary directory they inspect. The issue URL is built by
//! [`DiagnosticSession::issue_url`] and opened only by the page's own button; nothing is sent or opened automatically.
//! Every result belongs to the selection it was submitted for: a run or save that finishes after the window moved to
//! another device is dropped instead of changing the next device's page.

use std::{path::PathBuf, sync::Arc};

use openscl4_session::{
    CommandOutcome, DiagnosticExportError, DiagnosticRunError, DiagnosticSession, PROBES, ProbeId,
    ProbeResult, ProbeStatus, SessionEvent,
};
use slint::ComponentHandle;

use crate::{AppState, AppWindow, DiagnosticFailure, DiagnosticProbe, DiagnosticStep, ProbeState};

use super::{Dispatch, Event, app_session::SessionRef};

/// The file name the platform save dialog proposes. It carries no device identifier.
pub(super) const EXPORT_FILE_NAME: &str = "openscl4-diagnostics.zip";

/// What the page needs to start: the save-path chooser of the platform's save dialog.
pub(super) struct Setup {
    /// Asks the user where to write the archive. `None` means the dialog was cancelled.
    pub(super) chooser: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
}

/// One probe of the running capture reached its typed end.
pub(super) struct ProbeReport {
    /// The selection and session the run was submitted for.
    pub(super) selection: u64,
    pub(super) result: ProbeResult,
}

/// The run reached its typed end.
pub(super) struct RunReport {
    pub(super) selection: u64,
    pub(super) result: Result<DiagnosticSession, DiagnosticRunError>,
}

/// The typed end of the save action.
pub(super) enum SaveEnd {
    /// The archive was written; its file name and size are the page's result. The name carries no path or identifier.
    Saved { name: String, bytes: i32 },
    /// The user closed the save dialog; no file was written and nothing changes.
    Cancelled,
    /// The archive could not be written; the value is the stable error type, for the log only.
    Failed(String),
}

/// The save action reached its typed end.
pub(super) struct SaveReport {
    pub(super) selection: u64,
    pub(super) end: SaveEnd,
}

/// The diagnostics page of the open session.
pub(super) struct DiagnosticsBinding {
    session: SessionRef,
    /// Identifies the current selection and session, so a run or save of a replaced one is dropped.
    selection: u64,
    step: DiagnosticStep,
    /// A run or a save is in progress; the page's buttons wait for it.
    busy: bool,
    /// Whether the session currently records captured frames.
    capturing: bool,
    /// The typed end of each probe in catalog order; `None` is a probe that has not run yet.
    probes: [Option<ProbeResult>; PROBES.len()],
    /// How many probes have reached their typed end in the running capture.
    completed: usize,
    /// The completed run's report, safe to export and to build the issue URL from.
    report: Option<DiagnosticSession>,
    /// The completed run was refused for an unidentified device, so the page offers the capture export alone. It also
    /// stays set when that export fails, so the retry exports the capture instead of doing nothing.
    capture_only: bool,
    /// The diagnostics page is the shown page; the session's opt-in frame capture stays on while the user is on it,
    /// so the capture-only export of an unidentified device can carry the frames the connection produced. The capture
    /// is enabled by the page entry, not by every session start.
    page_open: bool,
    /// Why the last run or save has no usable result.
    failure: DiagnosticFailure,
    /// The optional user note of the review step; empty when the user wrote none.
    note: String,
    /// The file name and size of the written archive.
    saved: Option<(String, i32)>,
    /// The running probe task, so Cancel can drop it.
    run_task: Option<tokio::task::JoinHandle<()>>,
    chooser: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
}

impl DiagnosticsBinding {
    pub(super) fn new(
        session: SessionRef,
        runtime: tokio::runtime::Handle,
        dispatch: Dispatch,
        setup: Setup,
    ) -> Self {
        Self {
            session,
            selection: 0,
            step: DiagnosticStep::Device,
            busy: false,
            capturing: false,
            probes: [None, None, None],
            completed: 0,
            report: None,
            capture_only: false,
            page_open: false,
            failure: DiagnosticFailure::None,
            note: String::new(),
            saved: None,
            run_task: None,
            chooser: setup.chooser,
            runtime,
            dispatch,
        }
    }

    /// Takes the attempt the window now shows: a new session starts at the device step with no result. While the user
    /// stays on the diagnostics page, the new session's opt-in capture is enabled with it.
    pub(super) fn attach(&mut self) {
        self.forget_session();
        if self.page_open {
            self.hold_capture();
        }
    }

    /// Forgets the session before the worker closes it or a new one is opened.
    pub(super) fn detach(&mut self) {
        self.forget_session();
    }

    /// Drops the running probe task and the pending save before the runtime stops.
    pub(super) fn stop(&mut self) {
        self.forget_session();
    }

    /// The page the diagnostics surface belongs to became the shown page: capture the connection's frames from now
    /// on, so a run refused for an unidentified device still has an exchange to export. The user chose the page and
    /// the run inside it, so this is the page's own opt-in, not a capture every session start would make.
    pub(super) fn enter_page(&mut self) {
        self.page_open = true;
        self.hold_capture();
    }

    /// Another page is shown: stop the capture the page enabled. A run or save in flight keeps its capture until it
    /// publishes its result, because the export must contain the exchange it recorded.
    pub(super) fn leave_page(&mut self) {
        self.page_open = false;
        if !self.busy {
            self.stop_capture();
        }
    }

    /// Enables the session's opt-in capture, if a session exists, without starting a run.
    fn hold_capture(&mut self) {
        let Some(handle) = self.session.handle() else {
            return;
        };
        if !self.capturing {
            handle.set_frame_capture_enabled(true);
            self.capturing = true;
        }
    }

    /// Disables the session's opt-in capture. The frames captured so far stay exportable from the session.
    fn stop_capture(&mut self) {
        if self.capturing
            && let Some(handle) = self.session.handle()
        {
            handle.set_frame_capture_enabled(false);
        }
        self.capturing = false;
    }

    fn forget_session(&mut self) {
        // The next selection and session invalidate a run or save still in flight: its result must not change the
        // page of what the user selected instead.
        self.stop_capture();
        self.selection = self.selection.wrapping_add(1);
        if let Some(task) = self.run_task.take() {
            task.abort();
        }
        self.busy = false;
        self.step = DiagnosticStep::Device;
        self.note.clear();
        self.reset_run();
    }

    /// Clears the run's rows and result; the step and the busy flag stay as the caller sets them.
    fn reset_run(&mut self) {
        self.probes = [None, None, None];
        self.completed = 0;
        self.report = None;
        self.capture_only = false;
        self.failure = DiagnosticFailure::None;
        self.saved = None;
    }

    /// Publishes the page's step, its probe rows and the result words into the window state.
    pub(super) fn publish(&self, window: &AppWindow) {
        let state = window.global::<AppState>();
        state.set_diagnostic_step(self.step);
        state.set_diagnostic_busy(self.busy);
        state.set_diagnostic_available(self.session.handle().is_some());
        state.set_diagnostic_completed(i32::try_from(self.completed).unwrap_or(3));
        state.set_diagnostic_probes(slint::ModelRc::new(slint::VecModel::from(
            self.probe_views(),
        )));
        state.set_diagnostic_failure(self.failure);
        state.set_diagnostic_report(self.report.is_some());
        state.set_diagnostic_capture_only(self.capture_only);
        state.set_diagnostic_frame_count(self.report.as_ref().map_or(-1, |report| {
            i32::try_from(report.frame_count()).unwrap_or(i32::MAX)
        }));
        state.set_diagnostic_note(self.note.clone().into());
        match &self.saved {
            Some((name, bytes)) => {
                state.set_diagnostic_saved_name(name.clone().into());
                state.set_diagnostic_saved_bytes(*bytes);
            }
            None => {
                state.set_diagnostic_saved_name("".into());
                state.set_diagnostic_saved_bytes(-1);
            }
        }
    }

    /// The three rows of the fixed catalog, in catalog order.
    fn probe_views(&self) -> Vec<DiagnosticProbe> {
        PROBES
            .iter()
            .enumerate()
            .map(|(index, _probe)| match &self.probes[index] {
                Some(result) => DiagnosticProbe {
                    name: i32::try_from(index).unwrap_or_default(),
                    state: probe_state(result.status()),
                    status: status_message(result.status()),
                },
                None => DiagnosticProbe {
                    name: i32::try_from(index).unwrap_or_default(),
                    state: ProbeState::Waiting,
                    status: crate::messages::probe_status(
                        crate::messages::DIAGNOSTICS_PROBE_WAITING,
                    ),
                },
            })
            .collect()
    }

    /// Starts the read-only run on the generation the page saw, after enabling the opt-in capture.
    pub(super) fn start(&mut self) {
        if self.busy {
            return;
        }
        let Some(handle) = self.session.handle() else {
            self.step = DiagnosticStep::Review;
            self.failure = DiagnosticFailure::NotReady;
            return;
        };
        let generation = handle.subscribe().borrow().generation;
        // A new run is a new selection: a late result of the previous one cannot change these rows.
        self.selection = self.selection.wrapping_add(1);
        let selection = self.selection;
        self.reset_run();
        self.step = DiagnosticStep::Capture;
        self.busy = true;
        // The page enabled the capture on entry; this keeps it on for a run started from the same page state.
        self.hold_capture();
        let mut events = handle.events();
        let dispatch = self.dispatch.clone();
        let task = self.runtime.spawn(async move {
            let run = handle.run_diagnostics_in_generation(generation);
            tokio::pin!(run);
            let mut events_closed = false;
            loop {
                if events_closed {
                    let result = run.await;
                    dispatch(Event::DiagnosticsRun {
                        report: RunReport { selection, result },
                    });
                    return;
                }
                tokio::select! {
                    result = &mut run => {
                        dispatch(Event::DiagnosticsRun {
                            report: RunReport { selection, result },
                        });
                        return;
                    }
                    event = events.recv() => {
                        match event {
                            Ok(SessionEvent::CommandCompleted {
                                result: Ok(CommandOutcome::Probe(result)),
                                ..
                            }) => {
                                dispatch(Event::DiagnosticsProbe {
                                    report: ProbeReport { selection, result },
                                });
                            }
                            Ok(_) => {}
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                events_closed = true;
                            }
                        }
                    }
                }
            }
        });
        self.run_task = Some(task);
    }

    /// Drops the running capture and returns to the device step with no result. The frames the session already
    /// captured stay available to a later run of the same connection; the capture the page enabled is stopped because
    /// nothing will be exported from it.
    pub(super) fn cancel(&mut self) {
        if let Some(task) = self.run_task.take() {
            task.abort();
        }
        // A run still in flight must not publish its rows or report after the user cancelled it.
        self.selection = self.selection.wrapping_add(1);
        self.stop_capture();
        self.busy = false;
        self.reset_run();
        self.step = DiagnosticStep::Device;
    }

    /// Publishes one probe's typed end into its row while the remaining probes still run.
    pub(super) fn apply_probe(&mut self, report: ProbeReport) {
        if report.selection != self.selection || self.step != DiagnosticStep::Capture {
            return;
        }
        let Some(index) = probe_index(report.result.id()) else {
            return;
        };
        if self.probes[index].is_none() {
            self.probes[index] = Some(report.result);
            self.completed += 1;
        }
    }

    /// Publishes the typed end of the run: a reviewable report, the unidentified-device answer, or the typed reason
    /// the run stopped. The page never claims a result the run did not return.
    pub(super) fn apply_run(&mut self, report: RunReport) {
        if report.selection != self.selection || self.step != DiagnosticStep::Capture {
            return;
        }
        self.run_task = None;
        self.busy = false;
        self.step = DiagnosticStep::Review;
        match report.result {
            Ok(report) => {
                // The report carries the capture at the run's end, so a later capture is not needed for its export.
                self.stop_capture();
                self.completed = report.probes().len();
                for result in report.probes() {
                    if let Some(index) = probe_index(result.id()) {
                        self.probes[index] = Some(result.clone());
                    }
                }
                self.report = Some(report);
                self.failure = DiagnosticFailure::None;
            }
            Err(DiagnosticRunError::Unidentified) => {
                // The run was refused before any probe frame, so no report exists; the page offers only the capture
                // export. The capture stays on (while the page is open) so frames the connection produces until the
                // export are part of the archive, and the archive says it may carry none.
                self.capture_only = true;
                self.failure = DiagnosticFailure::Unidentified;
                if !self.page_open {
                    self.stop_capture();
                }
            }
            Err(DiagnosticRunError::GenerationChanged | DiagnosticRunError::Command(_)) => {
                self.stop_capture();
                // The run may have published rows of the connection that was replaced: no result of it belongs to
                // the connection the page now shows, so the rows return to waiting instead of presenting it.
                self.probes = [None, None, None];
                self.completed = 0;
                self.failure = DiagnosticFailure::ConnectionChanged;
            }
            Err(DiagnosticRunError::Dispatch(_) | DiagnosticRunError::UnexpectedOutcome) => {
                self.stop_capture();
                self.probes = [None, None, None];
                self.completed = 0;
                self.failure = DiagnosticFailure::NotReady;
            }
        }
    }

    /// Writes the review's archive to the file the user chooses.
    ///
    /// The dialog runs on a blocking thread so the window keeps drawing. A completed run's report is exported with
    /// the review's note; an unidentified device exports the session's capture, whose manifest has no probes. The
    /// export itself goes through the session handle, so a save after the link was lost still contains the frames
    /// captured up to the loss.
    pub(super) fn save(&mut self) {
        if self.busy {
            return;
        }
        let capture_only = self.capture_only;
        if self.report.is_none() && !capture_only {
            return;
        }
        let Some(handle) = self.session.handle() else {
            self.failure = DiagnosticFailure::NotReady;
            return;
        };
        self.busy = true;
        let dispatch = self.dispatch.clone();
        let selection = self.selection;
        let report = self.report.clone();
        let note = self.note.clone();
        let chooser = Arc::clone(&self.chooser);
        self.runtime.spawn(async move {
            let end = match tokio::task::spawn_blocking(move || chooser()).await {
                Ok(Some(path)) => {
                    let outcome = match report {
                        Some(report) => {
                            handle
                                .export_diagnostics_report(&path, report.with_note(note))
                                .await
                        }
                        None => handle.export_diagnostics(&path).await,
                    };
                    match outcome {
                        Ok(()) => {
                            let bytes = tokio::fs::metadata(&path)
                                .await
                                .map(|metadata| metadata.len())
                                .unwrap_or_default();
                            let name = path
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            SaveEnd::Saved {
                                name,
                                bytes: i32::try_from(bytes).unwrap_or(i32::MAX),
                            }
                        }
                        Err(error) => SaveEnd::Failed(code(&error)),
                    }
                }
                // A dialog error and a cancelled dialog both leave no file; the cancellation is not a failed save.
                Ok(None) | Err(_) => SaveEnd::Cancelled,
            };
            dispatch(Event::DiagnosticsSaved {
                report: SaveReport { selection, end },
            });
        });
    }

    /// Publishes the typed end of the save of the current selection; a result of a replaced one changes nothing.
    pub(super) fn apply_save(&mut self, report: SaveReport) {
        if report.selection != self.selection {
            return;
        }
        self.busy = false;
        match report.end {
            SaveEnd::Saved { name, bytes } => {
                // The archive holds every frame captured up to this export; the page no longer needs the capture.
                self.stop_capture();
                self.saved = Some((name, bytes));
                self.failure = DiagnosticFailure::None;
                self.step = DiagnosticStep::Done;
            }
            SaveEnd::Cancelled => {}
            SaveEnd::Failed(error) => {
                tracing::debug!("the diagnostics page could not write its archive: {error}");
                self.failure = DiagnosticFailure::SaveFailed;
            }
        }
    }

    /// Writes the optional review note for the next save.
    pub(super) fn set_note(&mut self, note: &str) {
        self.note = note.to_string();
    }

    /// Returns to the device step with no result: the page's Back, Done and Start over action.
    pub(super) fn restart(&mut self) {
        if self.busy {
            return;
        }
        self.stop_capture();
        self.reset_run();
        self.note.clear();
        self.step = DiagnosticStep::Device;
    }

    /// The prefilled issue URL of the reviewed run, built by the core from the public model code and the typed probe
    /// statuses. `None` until a run produced a report.
    fn issue_url(&self) -> Option<String> {
        self.report.as_ref().map(DiagnosticSession::issue_url)
    }

    /// Opens the reviewed run's prefilled issue. Only the page's own button calls this.
    pub(super) fn open_issue(&self) {
        if let Some(url) = self.issue_url() {
            open_url(&url);
        }
    }
}

/// The index of a probe in the fixed catalog.
fn probe_index(id: ProbeId) -> Option<usize> {
    PROBES.iter().position(|probe| probe.id == id)
}

/// The page's typed state of a probe result.
fn probe_state(status: ProbeStatus) -> ProbeState {
    match status {
        ProbeStatus::Ok => ProbeState::Done,
        ProbeStatus::Timeout => ProbeState::NoAnswer,
        ProbeStatus::Empty => ProbeState::EmptyReply,
        ProbeStatus::Unexpected => ProbeState::Unexpected,
        ProbeStatus::ChecksumError => ProbeState::BadChecksum,
    }
}

/// The device-model catalog message of a probe result; the page resolves the key into its translated words.
fn status_message(status: ProbeStatus) -> crate::UiMessage {
    crate::messages::probe_status(match status {
        ProbeStatus::Ok => crate::messages::DIAGNOSTICS_PROBE_DONE,
        ProbeStatus::Timeout => crate::messages::DIAGNOSTICS_PROBE_NO_ANSWER,
        ProbeStatus::Empty => crate::messages::DIAGNOSTICS_PROBE_EMPTY_REPLY,
        ProbeStatus::Unexpected => crate::messages::DIAGNOSTICS_PROBE_UNEXPECTED,
        ProbeStatus::ChecksumError => crate::messages::DIAGNOSTICS_PROBE_BAD_CHECKSUM,
    })
}

/// The stable type of a failed export, without any path or platform message.
fn code(error: &DiagnosticExportError) -> String {
    match error {
        DiagnosticExportError::Archive(_) => "DiagnosticExportError::Archive".to_string(),
        DiagnosticExportError::Task(_) => "DiagnosticExportError::Task".to_string(),
    }
}

/// Opens the page's prefilled issue URL through the platform's browser.
///
/// A debug build lets the UI Automation scenario record the URL through `OPENSCL4_PILOT_TEST_OPEN_URI_PATH` instead
/// of opening a browser it cannot inspect; a release build always opens the page.
fn open_url(url: &str) {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("OPENSCL4_PILOT_TEST_OPEN_URI_PATH") {
        use std::io::Write;

        let appended = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| writeln!(file, "{url}"));
        if let Err(error) = appended {
            tracing::warn!("could not record the diagnostics issue URL: {error}");
        }
        return;
    }
    super::app_preferences::Preferences::open_uri(url);
}

/// The production path chooser: the platform's save dialog.
///
/// A debug build lets the UI Automation scenario name the destination through `OPENSCL4_PILOT_TEST_EXPORT_PATH`
/// instead of a save dialog it cannot drive; a release build always asks the user.
pub(super) fn choose_path() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("OPENSCL4_PILOT_TEST_EXPORT_PATH") {
        return Some(PathBuf::from(path));
    }
    rfd::FileDialog::new()
        .set_file_name(EXPORT_FILE_NAME)
        .add_filter("ZIP", &["zip"])
        .save_file()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::pilot::app_session::SessionRef;

    /// A binding without a session: the late-completion guards below run before anything reaches a transport.
    fn detached_binding() -> DiagnosticsBinding {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("the test runtime starts");
        DiagnosticsBinding::new(
            SessionRef::new(),
            runtime.handle().clone(),
            Arc::new(|_| {}),
            Setup {
                chooser: Arc::new(|| None),
            },
        )
    }

    #[test]
    fn a_late_run_or_save_never_changes_the_page_after_cancel() {
        let mut binding = detached_binding();
        // A run is in flight; the cancel returns the page to the device step and advances its selection.
        binding.step = DiagnosticStep::Capture;
        binding.busy = true;
        binding.selection = 7;
        binding.cancel();
        assert_eq!(DiagnosticStep::Device, binding.step);
        assert!(!binding.busy);
        // A completion that already belongs to the new selection is still dropped, because the page is no longer
        // capturing: it cannot reopen the review or turn the page capture-only.
        binding.apply_run(RunReport {
            selection: 8,
            result: Err(DiagnosticRunError::Unidentified),
        });
        assert_eq!(DiagnosticStep::Device, binding.step);
        assert_eq!(DiagnosticFailure::None, binding.failure);
        assert!(!binding.capture_only);
        // A save of a replaced selection cannot move the page to Done or name an archive.
        binding.selection = 3;
        binding.apply_save(SaveReport {
            selection: 2,
            end: SaveEnd::Saved {
                name: "diagnostics.zip".into(),
                bytes: 10,
            },
        });
        assert_eq!(DiagnosticStep::Device, binding.step);
        assert!(binding.saved.is_none());
        // Restart clears a capture-only review and the result that made it.
        binding.step = DiagnosticStep::Review;
        binding.capture_only = true;
        binding.failure = DiagnosticFailure::Unidentified;
        binding.restart();
        assert_eq!(DiagnosticStep::Device, binding.step);
        assert!(!binding.capture_only);
        assert_eq!(DiagnosticFailure::None, binding.failure);
    }

    #[test]
    fn the_prefilled_issue_exists_only_after_a_report() {
        let mut binding = detached_binding();
        binding.capture_only = true;
        assert!(
            binding.issue_url().is_none(),
            "a capture-only answer has no report for the issue"
        );
        binding.capture_only = false;
        binding.report = Some(DiagnosticSession::without_model());
        assert!(
            binding.issue_url().is_some(),
            "a reviewed run builds the prefilled issue from its report"
        );
    }
}
