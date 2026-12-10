use std::{
    num::NonZeroUsize,
    path::PathBuf,
    sync::{Arc, Mutex},
};

use openscl4_diagnostics::{
    CaptureRecord, DiagnosticSession, ExportError, UndecodedFrame, WireTap, export_zip,
};
use openscl4_models::{STATE_COMMAND, registry};
use openscl4_protocol::{ChecksumKind, DecodeError, Direction, Frame, FrameDecoder};
use tokio::{sync::watch, time::Instant};

use crate::{CommandError, ConnectionState, DispatchError, SessionView};

/// A local diagnostic export could not be produced.
#[derive(Debug, thiserror::Error)]
pub enum DiagnosticExportError {
    /// The archive could not be written.
    #[error(transparent)]
    Archive(#[from] ExportError),
    /// The background export task did not finish.
    #[error("diagnostic export task failed")]
    Task(#[from] tokio::task::JoinError),
}

/// A read-only diagnostic run could not produce its report.
#[derive(Debug, thiserror::Error)]
pub enum DiagnosticRunError {
    /// The run was refused before any probe frame was transmitted.
    #[error(transparent)]
    Dispatch(#[from] DispatchError),
    /// A probe command failed before it produced a result; the link was lost or
    /// the session ended.
    #[error(transparent)]
    Command(#[from] CommandError),
    /// The connection generation was replaced during the run, so no result of
    /// the replaced connection may be shown.
    #[error("the connection generation was replaced during the diagnostic run")]
    GenerationChanged,
    /// The device identity or state is not recognized, so no probe reply has a
    /// reviewable layout and the run is refused before any probe frame.
    ///
    /// #320 shows its own "diagnostics unavailable" result for this variant and
    /// offers only the sanitized capture export; frames captured before the
    /// page opened are still available through
    /// [`SessionHandle::export_diagnostics`](crate::SessionHandle::export_diagnostics).
    #[error("diagnostics require a confirmed device model; the device is unidentified")]
    Unidentified,
    /// The session returned an outcome that is not a diagnostic probe result.
    #[error("the session returned an unexpected outcome for a diagnostic probe")]
    UnexpectedOutcome,
}

#[derive(Clone)]
pub struct Capture {
    tap: Arc<Mutex<WireTap>>,
    started: Instant,
}

impl Capture {
    pub(super) fn new(started: Instant) -> Self {
        let capacity = NonZeroUsize::new(256).expect("nonzero diagnostic capacity");
        Self {
            tap: Arc::new(Mutex::new(WireTap::new(capacity))),
            started,
        }
    }

    pub(super) fn set_enabled(&self, enabled: bool) {
        self.tap
            .lock()
            .expect("diagnostic capture lock")
            .set_enabled(enabled);
    }

    pub(super) fn record_frame(
        &self,
        state: ConnectionState,
        framing: ChecksumKind,
        frame: &Frame,
    ) {
        let model = match state {
            ConnectionState::Ready(device)
            | ConnectionState::Reconnecting {
                last_confirmed: device,
                ..
            } => Some(device.model),
            ConnectionState::SyncingState(model) => Some(model),
            // The tap classifies independently of the machine: redaction runs
            // before the machine resolves this frame, which it may never read.
            ConnectionState::ProbingState(_)
                if frame.direction == Direction::Inbound && frame.command == STATE_COMMAND =>
            {
                registry::identify_state(&frame.body).ok()
            }
            _ => None,
        };
        self.tap
            .lock()
            .expect("diagnostic capture lock")
            .record_frame(self.started.elapsed(), model, framing, frame);
    }

    fn record_undecoded(&self, length: usize, outcome: UndecodedFrame) {
        self.tap
            .lock()
            .expect("diagnostic capture lock")
            .record_undecoded(self.started.elapsed(), Direction::Inbound, length, outcome);
    }

    /// The sanitized capture records in capture order.
    pub(super) fn records(&self) -> Vec<CaptureRecord> {
        self.tap
            .lock()
            .expect("diagnostic capture lock")
            .records()
            .cloned()
            .collect()
    }

    pub(super) async fn export(
        &self,
        path: PathBuf,
        report: DiagnosticSession,
    ) -> Result<(), DiagnosticExportError> {
        tokio::task::spawn_blocking(move || export_zip(&path, &report)).await??;
        Ok(())
    }
}

pub struct CaptureDecoder {
    capture: Capture,
    view: watch::Receiver<Arc<SessionView>>,
    decoder: FrameDecoder,
}

impl CaptureDecoder {
    pub(super) fn new(
        capture: Capture,
        view: watch::Receiver<Arc<SessionView>>,
        checksum_kind: ChecksumKind,
    ) -> Self {
        Self {
            capture,
            view,
            decoder: FrameDecoder::new(checksum_kind),
        }
    }

    pub(super) fn push(&mut self, bytes: &[u8]) {
        self.decoder.push(bytes);
    }

    pub(super) fn has_pending_bytes(&self) -> bool {
        self.decoder.has_pending_bytes()
    }

    pub(super) fn next_frame(&mut self) -> Result<Option<Frame>, DecodeError> {
        let pending = self.decoder.pending_bytes();
        let result = self.decoder.next_frame();
        match &result {
            Ok(Some(frame)) => self.capture.record_frame(
                self.view.borrow().connection,
                self.decoder.checksum_kind(),
                frame,
            ),
            Err(error) => self.capture.record_undecoded(
                pending - self.decoder.pending_bytes(),
                UndecodedFrame::Rejected(*error),
            ),
            Ok(None) => {}
        }
        result
    }
}

impl Drop for CaptureDecoder {
    fn drop(&mut self) {
        let pending = self.decoder.pending_bytes();
        if pending > 0 {
            self.capture
                .record_undecoded(pending, UndecodedFrame::Incomplete);
        }
    }
}
