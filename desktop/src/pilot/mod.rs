//! The Desktop window and tray share one session. [`app_wiring`] owns the UI, [`lifecycle`] serializes
//! connections and [`commands`] delivers results independently of snapshot updates.

mod app_catalog;
mod app_diagnostics;
mod app_eq;
mod app_library;
mod app_modes;
mod app_preferences;
mod app_session;
mod app_settings;
mod app_transfer;
mod app_wiring;
mod banner;
mod catalog_source;
mod commands;
mod devices;
#[path = "../bindings/dialog_rows.rs"]
mod dialog_rows;
mod lifecycle;
mod migration;
mod profiles;
#[cfg(test)]
mod test_fixtures;

use std::{path::Path, sync::Arc, time::Duration};

use openscl4_profiles::ProfileStore;
use openscl4_session::{SessionHandle, SessionView};

use crate::app::tray::TrayStatus;
pub use app_wiring::run;

/// Delivers worker events on the UI thread, or to a channel in headless tests.
type Dispatch = Arc<dyn Fn(Event) + Send + Sync>;

/// What the background session worker and the bindings tell the window. Every session event carries the open
/// attempt (`epoch`) that produced it, so an event from a session that was already closed is ignored.
enum Event {
    /// A transport open started; the previous session is gone and the selected profile is being opened.
    Opening {
        epoch: u64,
        entry: Arc<devices::DeviceEntry>,
    },
    /// The new session exists. Its snapshots follow, and a new profile's views may change the card.
    Opened {
        epoch: u64,
        entry: Arc<devices::DeviceEntry>,
        handle: SessionHandle,
    },
    /// The transport could not be resolved or opened, so no session exists for the profile.
    OpenFailed {
        epoch: u64,
        entry: Arc<devices::DeviceEntry>,
        error: lifecycle::OpenError,
    },
    /// The session published a new snapshot; it may retain its last confirmed state through a loss.
    ViewChanged { epoch: u64, view: Arc<SessionView> },
    /// A sound-mode command reached its typed end: the backend resolves its main-window banner on the
    /// event-loop thread. The token carries the attempt epoch and connection generation it was admitted for.
    ModeFinished {
        epoch: u64,
        token: banner::CommandToken,
        tone: Option<banner::FailureTone>,
        /// The confirmed state revision the command completed on; a watcher snapshot older
        /// than this revision is stale and must not roll back the confirmed display.
        snapshot_revision: u64,
    },
    /// A factory chip finished. Its token identifies which edits can now use the confirmed curve.
    FactoryPresetFinished {
        token: banner::CommandToken,
        tone: Option<banner::FailureTone>,
        snapshot_revision: u64,
    },
    /// A tray-panel sound-mode command reached its typed end: the session confirmed it, refused it or did not
    /// confirm it. An unconfirmed write can leave the connection `Ready` without publishing a new snapshot, so
    /// this event is what tells W7 to re-read `tray_panel_view()` and republish the panel.
    TrayModeFinished {
        epoch: u64,
        generation: u64,
        key: String,
        /// The confirmed state revision the command completed on; see [`Self::ModeFinished`].
        snapshot_revision: u64,
    },
    /// Applying a saved profile or a quick preset finished. Only a preset can receive an applied mark.
    AudioFinished {
        epoch: u64,
        preset: Option<String>,
        report: commands::Finished,
    },
    SettingsFinished {
        epoch: u64,
        report: commands::Finished,
    },
    /// The targeted reports the device pages read through their own commands (the D1301 alarm list and auto-stop
    /// timer) arrived for the shown connection.
    ReadoutFinished {
        epoch: u64,
        report: app_settings::ReadoutReport,
    },
    /// One probe of the modular diagnostics page's run reached its typed end.
    DiagnosticsProbe {
        report: app_diagnostics::ProbeReport,
    },
    /// The modular diagnostics page's run reached its typed end.
    DiagnosticsRun { report: app_diagnostics::RunReport },
    /// The modular diagnostics page's save reached its typed end.
    DiagnosticsSaved { report: app_diagnostics::SaveReport },
    /// A local profile import or export reached its typed end. The result belongs to the open attempt that
    /// submitted it, so a file read or write that finishes after a device switch changes nothing.
    ProfileTransferFinished {
        epoch: u64,
        report: app_transfer::Report,
    },
    /// The Add device dialog's discovery listed the platform's paired devices of the chosen model. A result of a
    /// request the dialog abandoned (closed, another model, a refresh) changes nothing.
    DiscoveryFinished {
        token: u64,
        result: Result<openscq30_lib::DiscoverySnapshot, app_catalog::CatalogFailure>,
    },
    /// The Add device dialog's catalog write finished: the selected record is saved, or the typed cause is shown.
    Paired {
        token: u64,
        result: Result<openscq30_lib::storage::PairedDevice, app_catalog::CatalogFailure>,
    },
    /// The session worker abandoned the attempt the window cancelled: a running discovery was dropped and an open
    /// session (if any) was closed and released. The window has stopped showing the attempt, so this only makes the
    /// release observable.
    Cancelled,
    /// The session worker closed and released the session of a record the user is forgetting; the record may be
    /// removed from the catalog now that nothing holds its device any more.
    ForgottenForCatalog,
    /// The catalog path removed (or failed to remove) one saved record. A failure leaves its card in place.
    RecordRemoved {
        mac: openscl4_transport::RedactedMac,
        error: Option<app_catalog::CatalogFailure>,
    },
    /// The platform reports whether a notification-area host shows the app's icon, so a hidden window is not left
    /// unreachable. Windows has no host to ask and reports nothing.
    TrayStatus(TrayStatus),
}

/// Bound the wait for the background runtime to stop after the window closes.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// The first start imports the 1.x profiles and quick presets first, before the catalog opens their database;
/// a later start opens the already active store. The tests pass a temporary directory instead of the
/// application one, so no test reads or writes the user's data. A failed import opens an empty, read-only
/// library instead of activating anything: the reason becomes the library's stable code and the next start
/// retries from the kept source or its retained snapshot.
#[cfg(test)]
fn open_library(config_dir: &Path) -> profiles::Store {
    open_library_with(config_dir, migration::run)
}

/// Accepts the import step as a parameter, so a test can exercise the library path of an import
/// whose completion marker could not be written or reuse the result of the startup import.
fn open_library_with(
    config_dir: &Path,
    import: impl FnOnce(&Path) -> Result<migration::Outcome, migration::Error>,
) -> profiles::Store {
    let store = ProfileStore::new(migration::destination(config_dir));
    match import(config_dir) {
        Ok(outcome) => {
            tracing::debug!(?outcome, "checked the 1.x profile and preset import");
            profiles::Store::open(store)
        }
        Err(error) => profiles::Store::unavailable(store, error.code()),
    }
}

/// The background runtime the session worker and the session itself run on. Two worker threads because the UI
/// thread blocks once, when leaving, on the worker's final close.
pub(super) fn build_runtime() -> anyhow::Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?)
}
