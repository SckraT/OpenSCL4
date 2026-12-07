//! The pilot's local diagnostics binding.
//!
//! Frame capture is opt-in: the window toggles it explicitly and the session records sanitized frames only
//! while it is enabled. The export writes the session's own capture to a ZIP the user chooses, so the archive
//! and the export never leave the machine. Both actions go through [`SessionHandle`], the same session the
//! rest of the pilot uses; the archive keeps its safe metadata after a link loss, so a tester can export the
//! exchange that ended in a disconnect.
//!
//! The destination is chosen through an injected seam: the production window opens the platform's save dialog
//! on a blocking thread, while the headless tests supply the temporary directory they inspect. Neither the
//! published result nor the archive carries a device address, a serial number or a peer name; the export
//! errors are published by their stable type only.
//!
//! Every export belongs to the selection and session it was submitted for. The binding bumps its selection
//! token whenever it is attached or detached, so an export that finishes after a device switch — while the next
//! profile is opening or after its open failed — is dropped instead of publishing its path or result into the
//! next selection. A lost link alone keeps the same token, so the export of that same connection still works.

use std::{path::PathBuf, sync::Arc};

use openscl4_session::{DiagnosticExportError, SessionHandle};
use slint::ComponentHandle;

use super::{
    Dispatch, Event,
    ui::{PilotDiagnostics, PilotOutcome, PilotWindow},
};

/// The file name the platform save dialog proposes. It carries no device identifier.
pub(super) const EXPORT_FILE_NAME: &str = "openscl4-diagnostics.zip";

/// What the window needs to start the binding: the save-path chooser.
pub(super) struct Setup {
    /// Asks the user where to write the archive. `None` means the dialog was cancelled.
    pub(super) chooser: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
}

/// The typed end of one export.
pub(super) enum End {
    /// The archive was written to the selected path.
    Saved(PathBuf),
    /// The user closed the save dialog; no file was written.
    Cancelled,
    /// The archive could not be written.
    Failed(String),
}

/// One finished export.
pub(super) struct Report {
    /// The selection and session the export was submitted for. A report of a replaced one changes nothing.
    pub(super) selection: u64,
    pub(super) end: End,
}

/// The local diagnostics of the open session.
pub(super) struct DiagnosticsBinding {
    /// The open session, while the lifecycle worker has one.
    handle: Option<SessionHandle>,
    /// Identifies the current selection and session, so an export of a replaced one is dropped.
    selection: u64,
    /// Whether the session records captured frames. It starts disabled for every new session.
    capturing: bool,
    busy: bool,
    /// The stable code of the last failure.
    code: String,
    /// The path of the last written archive, as the user chose it. It names no device identifier.
    saved_path: String,
    chooser: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
    runtime: tokio::runtime::Handle,
    dispatch: Dispatch,
}

impl DiagnosticsBinding {
    pub(super) fn new(runtime: tokio::runtime::Handle, dispatch: Dispatch, setup: Setup) -> Self {
        let Setup { chooser } = setup;
        Self {
            handle: None,
            selection: 0,
            capturing: false,
            busy: false,
            code: String::new(),
            saved_path: String::new(),
            chooser,
            runtime,
            dispatch,
        }
    }

    /// Takes the handle of the session the lifecycle worker just opened. Capture starts disabled for it, and an
    /// export of the previous selection can no longer publish its result.
    pub(super) fn attach(&mut self, handle: SessionHandle) {
        self.forget_session();
        self.handle = Some(handle);
    }

    /// Forgets the session before the worker closes it or a new one is opened.
    pub(super) fn detach(&mut self, window: &PilotWindow) {
        self.forget_session();
        self.clear_published(window);
    }

    /// Drops the handle and the pending export before the runtime stops.
    pub(super) fn stop(&mut self) {
        self.forget_session();
    }

    fn forget_session(&mut self) {
        // The next selection and session invalidate an export still in flight: its result must not change the
        // panel of what the user selected instead.
        self.selection = self.selection.wrapping_add(1);
        self.handle = None;
        self.capturing = false;
        self.busy = false;
        self.code = String::new();
        self.saved_path = String::new();
    }

    fn clear_published(&self, window: &PilotWindow) {
        let global = window.global::<PilotDiagnostics>();
        global.set_available(false);
        global.set_capturing(false);
        global.set_busy(false);
        global.set_outcome(PilotOutcome::None);
        global.set_outcome_code(String::new().into());
        global.set_saved_path(String::new().into());
    }

    /// Publishes the capture flag and the last result.
    pub(super) fn publish(&self, window: &PilotWindow) {
        let global = window.global::<PilotDiagnostics>();
        global.set_available(self.handle.is_some());
        global.set_capturing(self.capturing);
        global.set_busy(self.busy);
        global.set_outcome(self.outcome());
        global.set_outcome_code(self.code.clone().into());
        global.set_saved_path(self.saved_path.clone().into());
    }

    /// Enables or pauses frame capture for the open session.
    pub(super) fn set_capturing(&mut self, window: &PilotWindow, enabled: bool) {
        let Some(handle) = self.handle.as_ref() else {
            return;
        };
        handle.set_frame_capture_enabled(enabled);
        self.capturing = enabled;
        self.publish(window);
    }

    /// Writes the session's captured frames to the archive the user chooses.
    ///
    /// The dialog runs on a blocking thread so the window keeps drawing. The export itself goes through the
    /// session handle, so an export after the link was lost still contains the frames captured up to the loss.
    pub(super) fn export(&mut self, window: &PilotWindow) {
        if self.busy {
            return;
        }
        let Some(handle) = self.handle.clone() else {
            self.code = "Rejected(NoSession)".to_string();
            self.publish(window);
            return;
        };
        self.busy = true;
        self.code = String::new();
        self.saved_path.clear();
        self.publish(window);
        let dispatch = self.dispatch.clone();
        let selection = self.selection;
        let chooser = Arc::clone(&self.chooser);
        self.runtime.spawn(async move {
            let chosen = tokio::task::spawn_blocking(move || chooser()).await;
            let end = match chosen {
                Ok(Some(path)) => match handle.export_diagnostics(path.clone()).await {
                    Ok(()) => End::Saved(path),
                    Err(error) => End::Failed(code(&error)),
                },
                // A dialog error and a cancelled dialog both leave no file; the cancellation is not shown as a
                // failed export.
                Ok(None) | Err(_) => End::Cancelled,
            };
            dispatch(Event::DiagnosticsFinished {
                report: Report { selection, end },
            });
        });
    }

    /// Publishes the typed end of the export of the current selection; a result of a replaced one changes nothing.
    pub(super) fn apply_report(&mut self, window: &PilotWindow, report: Report) {
        if report.selection != self.selection {
            return;
        }
        self.busy = false;
        match report.end {
            End::Saved(path) => {
                self.code = "Saved".to_string();
                self.saved_path = path.display().to_string();
            }
            End::Cancelled => {
                self.code.clear();
                self.saved_path.clear();
            }
            End::Failed(code) => {
                self.code = code;
                self.saved_path.clear();
            }
        }
        self.publish(window);
    }

    /// The window's result kind: a local file result, not a device result.
    fn outcome(&self) -> PilotOutcome {
        if self.busy {
            return PilotOutcome::Pending;
        }
        if self.code == "Saved" {
            return PilotOutcome::Saved;
        }
        if self.code.is_empty() {
            return PilotOutcome::None;
        }
        PilotOutcome::Failed
    }
}

/// The stable type of a failed export, without any path or platform message.
fn code(error: &DiagnosticExportError) -> String {
    match error {
        DiagnosticExportError::Archive(_) => "DiagnosticExportError::Archive".to_string(),
        DiagnosticExportError::Task(_) => "DiagnosticExportError::Task".to_string(),
    }
}

/// The production path chooser: the platform's save dialog.
pub(super) fn choose_path() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_file_name(EXPORT_FILE_NAME)
        .add_filter("ZIP", &["zip"])
        .save_file()
}
