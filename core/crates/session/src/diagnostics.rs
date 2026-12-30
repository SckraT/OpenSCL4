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

/// A separately consented diagnostic capture could not return a snapshot.
#[derive(Debug, thiserror::Error)]
pub enum DiagnosticCaptureError {
    /// The connection or probe command failed.
    #[error(transparent)]
    Run(#[from] DiagnosticRunError),
    /// A more recent capture replaced this one.
    #[error("the diagnostic capture was replaced")]
    Superseded,
}

// Use identity rather than a reusable boolean: a late task (or its Drop)
// cannot stop a later capture, even on the same connection generation.
#[derive(Clone)]
pub struct CaptureOwner(Arc<()>);

impl CaptureOwner {
    fn matches(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

struct ScopedCapture {
    owner: CaptureOwner,
    generation: u64,
    tap: WireTap,
}

struct CaptureState {
    // Desktop's explicitly enabled/paused tap retains its previous records.
    legacy: WireTap,
    scoped: Option<ScopedCapture>,
}

#[derive(Clone)]
pub struct Capture {
    state: Arc<Mutex<CaptureState>>,
    started: Instant,
}

/// The sole owner of a fresh scoped capture. Aborting its future or dropping
/// it discards this run only; the legacy pause buffer remains untouched.
pub struct CaptureLease {
    capture: Capture,
    owner: CaptureOwner,
}

impl CaptureLease {
    /// Stamps a probe at admission, while the lease is still the active run.
    pub(super) fn owner(&self) -> CaptureOwner {
        self.owner.clone()
    }

    pub(super) fn with_active<T>(
        &self,
        operation: impl FnOnce() -> Result<T, DiagnosticRunError>,
    ) -> Result<T, DiagnosticCaptureError> {
        let state = self.capture.state.lock().expect("diagnostic capture lock");
        if state
            .scoped
            .as_ref()
            .is_some_and(|run| run.owner.matches(&self.owner))
        {
            Ok(operation()?)
        } else {
            Err(DiagnosticCaptureError::Superseded)
        }
    }

    pub(super) fn finish(
        &self,
        validate: impl FnOnce() -> Result<(), DiagnosticRunError>,
    ) -> Result<Vec<CaptureRecord>, DiagnosticCaptureError> {
        let mut state = self.capture.state.lock().expect("diagnostic capture lock");
        if !state
            .scoped
            .as_ref()
            .is_some_and(|run| run.owner.matches(&self.owner))
        {
            return Err(DiagnosticCaptureError::Superseded);
        }
        validate()?;
        let completed = state.scoped.take().expect("validated capture owner");
        Ok(completed.tap.records().cloned().collect())
    }
}

impl Drop for CaptureLease {
    fn drop(&mut self) {
        let mut state = self.capture.state.lock().expect("diagnostic capture lock");
        if state
            .scoped
            .as_ref()
            .is_some_and(|run| run.owner.matches(&self.owner))
        {
            state.scoped = None;
        }
    }
}

impl Capture {
    fn new_tap() -> WireTap {
        WireTap::new(NonZeroUsize::new(256).expect("nonzero diagnostic capacity"))
    }

    pub(super) fn new(started: Instant) -> Self {
        Self {
            state: Arc::new(Mutex::new(CaptureState {
                legacy: Self::new_tap(),
                scoped: None,
            })),
            started,
        }
    }

    pub(super) fn set_enabled(&self, enabled: bool) {
        self.state
            .lock()
            .expect("diagnostic capture lock")
            .legacy
            .set_enabled(enabled);
    }

    pub(super) fn begin<T>(
        &self,
        generation: u64,
        validate: impl FnOnce() -> Result<T, DiagnosticRunError>,
    ) -> Result<(CaptureLease, T), DiagnosticRunError> {
        let mut state = self.state.lock().expect("diagnostic capture lock");
        // Validate while holding ownership so a stale start cannot replace a
        // newer generation's valid capture.
        let value = validate()?;
        let owner = CaptureOwner(Arc::new(()));
        let mut tap = Self::new_tap();
        tap.set_enabled(true);
        state.scoped = Some(ScopedCapture {
            owner: owner.clone(),
            generation,
            tap,
        });
        Ok((
            CaptureLease {
                capture: self.clone(),
                owner,
            },
            value,
        ))
    }

    pub(super) fn owner_at(&self, generation: u64) -> Option<CaptureOwner> {
        self.state
            .lock()
            .expect("diagnostic capture lock")
            .scoped
            .as_ref()
            .filter(|run| run.generation == generation)
            .map(|run| run.owner.clone())
    }

    pub(super) fn record_frame(
        &self,
        state: ConnectionState,
        framing: ChecksumKind,
        frame: &Frame,
        owner: Option<&CaptureOwner>,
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
        let mut state = self.state.lock().expect("diagnostic capture lock");
        let elapsed = self.started.elapsed();
        state.legacy.record_frame(elapsed, model, framing, frame);
        if let Some(run) = state.scoped.as_mut()
            && owner.is_some_and(|owner| owner.matches(&run.owner))
        {
            run.tap.record_frame(elapsed, model, framing, frame);
        }
    }

    fn record_undecoded(
        &self,
        length: usize,
        outcome: UndecodedFrame,
        owner: Option<&CaptureOwner>,
    ) {
        let mut state = self.state.lock().expect("diagnostic capture lock");
        let elapsed = self.started.elapsed();
        state
            .legacy
            .record_undecoded(elapsed, Direction::Inbound, length, outcome);
        if let Some(run) = state.scoped.as_mut()
            && owner.is_some_and(|owner| owner.matches(&run.owner))
        {
            run.tap
                .record_undecoded(elapsed, Direction::Inbound, length, outcome);
        }
    }

    /// The legacy sanitized capture records in capture order.
    pub(super) fn records(&self) -> Vec<CaptureRecord> {
        self.state
            .lock()
            .expect("diagnostic capture lock")
            .legacy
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
    generation: u64,
    // Attributed when the bytes are read, not when the decoder finally emits
    // a frame. A partial frame from before consent cannot enter a fresh run.
    chunk_owner: Option<CaptureOwner>,
    first_owner: Option<CaptureOwner>,
}

impl CaptureDecoder {
    pub(super) fn new(
        capture: Capture,
        view: watch::Receiver<Arc<SessionView>>,
        checksum_kind: ChecksumKind,
        generation: u64,
    ) -> Self {
        Self {
            capture,
            view,
            decoder: FrameDecoder::new(checksum_kind),
            generation,
            chunk_owner: None,
            first_owner: None,
        }
    }

    pub(super) fn push(&mut self, bytes: &[u8]) {
        self.chunk_owner = self.capture.owner_at(self.generation);
        if !self.decoder.has_pending_bytes() {
            self.first_owner.clone_from(&self.chunk_owner);
        }
        self.decoder.push(bytes);
    }

    pub(super) fn has_pending_bytes(&self) -> bool {
        self.decoder.has_pending_bytes()
    }

    pub(super) fn next_frame(&mut self) -> Result<Option<Frame>, DecodeError> {
        let pending = self.decoder.pending_bytes();
        let result = self.decoder.next_frame();
        match &result {
            Ok(Some(frame)) => {
                // Release the watch borrow before taking the capture mutex;
                // start/finish validates the view while holding that mutex.
                let connection = self.view.borrow().connection;
                self.capture.record_frame(
                    connection,
                    self.decoder.checksum_kind(),
                    frame,
                    self.first_owner.as_ref(),
                );
            }
            Err(error) => self.capture.record_undecoded(
                pending - self.decoder.pending_bytes(),
                UndecodedFrame::Rejected(*error),
                self.first_owner.as_ref(),
            ),
            Ok(None) => return result,
        }
        // Like read_link's receive-order stamp, the next frame begins in
        // this chunk, once the previously pending bytes have been consumed.
        self.first_owner.clone_from(&self.chunk_owner);
        result
    }
}

impl Drop for CaptureDecoder {
    fn drop(&mut self) {
        let pending = self.decoder.pending_bytes();
        if pending > 0 {
            self.capture.record_undecoded(
                pending,
                UndecodedFrame::Incomplete,
                self.first_owner.as_ref(),
            );
        }
    }
}
