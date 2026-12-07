//! The AppWindow backend's local diagnostics panel, on the About page.
//!
//! Frame capture is opt-in: the row toggles it explicitly and the session records sanitized frames only while it is
//! enabled. The export writes the session's own capture to a ZIP the user chooses, so the archive and the export
//! never leave the machine. Both actions go through the same [`SessionRef`] session the rest of the window uses; the
//! archive keeps its safe metadata after a link loss, so a tester can export the exchange that ended in a disconnect.
//!
//! The destination is chosen through an injected seam: the production window opens the platform's save dialog on a
//! blocking thread, while the headless tests supply the temporary directory they inspect. Neither the published
//! result nor the archive carries a device address, a serial number or a peer name; every export belongs to the
//! selection and session it was submitted for, so an export that finishes after a device switch is dropped instead of
//! changing the next device's panel. A lost link alone keeps the same selection, so the export of that connection
//! still works.

use std::{path::PathBuf, sync::Arc};

use openscl4_session::DiagnosticExportError;
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::{AppWindow, PanelKind, PilotText, RowKind, SettingRow, SettingsPanel};

use super::{
    Dispatch, Event,
    app_session::SessionRef,
    diagnostics::{self, End, Report},
};

/// What the panel needs to start: the save-path chooser of the platform's save dialog.
pub(super) struct Setup {
    /// Asks the user where to write the archive. `None` means the dialog was cancelled.
    pub(super) chooser: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
}

/// The local diagnostics of the open session, shown as rows of the About page.
pub(super) struct DiagnosticsBinding {
    session: SessionRef,
    /// Identifies the current selection and session, so an export of a replaced one is dropped.
    selection: u64,
    /// Whether the session records captured frames. It starts disabled for every new session.
    capturing: bool,
    busy: bool,
    /// The stable code of the last failure, or `Saved` after a written archive.
    code: String,
    /// The path of the last written archive, as the user chose it. It names no device identifier.
    saved_path: String,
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
            capturing: false,
            busy: false,
            code: String::new(),
            saved_path: String::new(),
            chooser: setup.chooser,
            runtime,
            dispatch,
        }
    }

    /// Takes the attempt the window now shows: capture starts disabled and an export of the previous selection can
    /// no longer publish its result.
    pub(super) fn attach(&mut self) {
        self.forget_session();
    }

    /// Forgets the session before the worker closes it or a new one is opened.
    pub(super) fn detach(&mut self) {
        self.forget_session();
    }

    /// Drops the pending export before the runtime stops.
    pub(super) fn stop(&mut self) {
        self.forget_session();
    }

    fn forget_session(&mut self) {
        self.selection = self.selection.wrapping_add(1);
        self.capturing = false;
        self.busy = false;
        self.code.clear();
        self.saved_path.clear();
    }

    /// Whether the panel can act on an open session at all.
    fn available(&self) -> bool {
        self.session.handle().is_some()
    }

    /// The panel row as the About page draws it.
    pub(super) fn panel(&self, window: &AppWindow) -> SettingsPanel {
        let texts = window.global::<PilotText>();
        let available = self.available();
        let result = if self.busy {
            "".to_string()
        } else if !self.saved_path.is_empty() {
            self.saved_path.clone()
        } else {
            self.code.clone()
        };
        SettingsPanel {
            kind: PanelKind::Plain,
            rows: ModelRc::new(VecModel::from(vec![
                SettingRow {
                    id: "pilotCaptureFrames".into(),
                    kind: RowKind::Toggle,
                    label: texts.invoke_text("capture-frames".into()),
                    enabled: available,
                    reason: if available {
                        "".into()
                    } else {
                        "no session".into()
                    },
                    checked: self.capturing,
                    options: ModelRc::new(VecModel::default()),
                    index: 0,
                    minimum: 0,
                    maximum: 0,
                    step: 0,
                    value: 0,
                    text: slint::SharedString::default(),
                },
                SettingRow {
                    id: "pilotExportDiagnostics".into(),
                    kind: RowKind::Action,
                    label: texts.invoke_text("export".into()),
                    enabled: available && !self.busy,
                    reason: if available {
                        "".into()
                    } else {
                        "no session".into()
                    },
                    checked: false,
                    options: ModelRc::new(VecModel::default()),
                    index: 0,
                    minimum: 0,
                    maximum: 0,
                    step: 0,
                    value: 0,
                    text: slint::SharedString::default(),
                },
                SettingRow {
                    id: "pilotDiagnosticsResult".into(),
                    kind: RowKind::Info,
                    label: texts.invoke_text("diagnostics".into()),
                    enabled: true,
                    reason: slint::SharedString::default(),
                    checked: false,
                    options: ModelRc::new(VecModel::default()),
                    index: 0,
                    minimum: 0,
                    maximum: 0,
                    step: 0,
                    value: 0,
                    text: result.into(),
                },
            ])),
        }
    }

    /// Enables or pauses frame capture for the open session.
    pub(super) fn set_capturing(&mut self, enabled: bool) {
        let Some(handle) = self.session.handle() else {
            return;
        };
        handle.set_frame_capture_enabled(enabled);
        self.capturing = enabled;
    }

    /// Writes the session's captured frames to the archive the user chooses.
    ///
    /// The dialog runs on a blocking thread so the window keeps drawing. The export itself goes through the session
    /// handle, so an export after the link was lost still contains the frames captured up to the loss.
    pub(super) fn export(&mut self) {
        if self.busy {
            return;
        }
        let Some(handle) = self.session.handle() else {
            self.code = "Rejected(NoSession)".to_string();
            return;
        };
        self.busy = true;
        self.code.clear();
        self.saved_path.clear();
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
    pub(super) fn apply_report(&mut self, report: Report) {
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
///
/// A debug build lets the UI Automation scenario name the destination through OPENSCL4_PILOT_TEST_EXPORT_PATH
/// instead of a save dialog it cannot drive; a release build always asks the user.
pub(super) fn choose_path() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("OPENSCL4_PILOT_TEST_EXPORT_PATH") {
        return Some(PathBuf::from(path));
    }
    diagnostics::choose_path()
}
