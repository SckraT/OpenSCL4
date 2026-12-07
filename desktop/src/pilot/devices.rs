//! The pilot's device selector.
//!
//! It offers the virtual Liberty 4 Pro used by the reproducible contract tests and the saved Liberty 4 Pro
//! records from the app's own device list. A saved device is selected by the address kept with the record,
//! exactly as `cli/src/session.rs` selects a saved device; the record's model is a selection, not a connection
//! hint. The platform transport discovers the RFCOMM service UUID and the session identifies the device from
//! the link itself, so a UUID that names another public code wins over the saved record. This pilot's release
//! gate is the Liberty 4 Pro, so only saved A3954 records are offered; expanding the list is a separate
//! acceptance step ([#142]).
//!
//! The metadata of the selected profile and the result of its open attempt are one linked pair: the result is
//! in progress while the transport and the session open the profile, failed when the opener refuses or the
//! session ends before confirming it, and started only once the session's own snapshot confirms the device.
//! A later link loss of a confirmed session belongs to the connection binding, not to this result.
//!
//! The address is kept only to resolve the platform transport. No address, serial, Bluetooth name or log line
//! reaches the window, the published open result or the trace output: entries are labelled with the model name
//! (and a ordinal digit when two records would otherwise look alike), while [`RedactedMac`] hides the address
//! in every formatting context.
//!
//! [#142]: https://github.com/SckraT/OpenSCL4/issues/142

use std::path::Path;

use openscl4_session::{ConnectionState, ModelDriver, SessionError, SessionView, registry};
use openscl4_transport::RedactedMac;
use openscq30_lib::{
    DeviceModel,
    storage::{OpenSCQ30Database, PairedDevice},
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::lifecycle::OpenError;
use super::ui::{PilotDevice, PilotDevices, PilotWindow};

/// The public code the pilot opens through a real transport. Other models keep using the release client
/// until their own pilot acceptance ([#142]).
///
/// [#142]: https://github.com/SckraT/OpenSCL4/issues/142
const PILOT_MODEL: ModelDriver = ModelDriver::A3954;

/// The saved model records that belong to [`PILOT_MODEL`].
const PILOT_STORAGE_MODEL: DeviceModel = DeviceModel::SoundcoreA3954;

/// The database file the release client and the CLI keep their saved devices in, under the config directory.
const DATABASE_FILE: &str = "database.sqlite";

/// One selectable device: the virtual test device, or one saved record.
#[derive(Clone)]
pub(super) struct DeviceEntry {
    /// The position in the selector and the value the window passes back.
    pub(super) id: usize,
    /// The model name, with an ordinal digit when two records share it. Never an identifier.
    pub(super) label: String,
    /// The modular driver the entry opens; the profile's model in the published open result.
    pub(super) model: ModelDriver,
    /// Whether this is the virtual test device, which the selector marks as a demo entry.
    pub(super) demo: bool,
    /// What the opener needs. It is not published.
    pub(super) source: DeviceSource,
}

/// How an entry's transport is opened. Published nowhere: [`RedactedMac`] would hide the address anyway, but
/// the window has no need for it.
#[derive(Clone, Copy)]
pub(super) enum DeviceSource {
    /// The virtual Liberty 4 Pro responder, which needs no transport or Bluetooth.
    Virtual,
    /// A saved record, resolved and opened through the platform's RFCOMM transport by its address.
    Saved(RedactedMac),
}

impl DeviceEntry {
    /// The virtual Liberty 4 Pro. The session reads its identity from the state response.
    pub(super) fn virtual_a3954() -> Self {
        Self {
            id: 0,
            label: crate::view::model_name(PILOT_STORAGE_MODEL),
            model: PILOT_MODEL,
            demo: true,
            source: DeviceSource::Virtual,
        }
    }

    /// One saved Liberty 4 Pro record.
    pub(super) fn saved_a3954(label: String, mac: RedactedMac) -> Self {
        Self {
            id: 0,
            label,
            model: PILOT_MODEL,
            demo: false,
            source: DeviceSource::Saved(mac),
        }
    }

    /// The metadata the window shows next to the result of opening this entry: the model name and the public
    /// code, never the address.
    pub(super) fn profile(&self) -> String {
        format!("{} ({})", self.label, self.model.code())
    }
}

impl std::fmt::Debug for DeviceEntry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The address stays out of logs; RedactedMac formats itself safely, and this keeps the rest minimal.
        f.debug_struct("DeviceEntry")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("model", &self.model.code())
            .field("demo", &self.demo)
            .finish_non_exhaustive()
    }
}

/// Why the saved list could not be read. The virtual entry is still offered, so a tester can run the
/// contract scenario without the release database.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CatalogError {
    /// The release database could not be opened or read.
    Database,
}

impl CatalogError {
    /// The stable variant of the failure, for the closed pilot's diagnostics.
    pub(super) fn code(self) -> &'static str {
        match self {
            Self::Database => "SavedDevices(Database)",
        }
    }
}

impl std::fmt::Debug for CatalogError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}

/// What the selector offers and why the saved part may be missing.
pub(super) struct Catalog {
    entries: Vec<DeviceEntry>,
    error: Option<CatalogError>,
}

impl Catalog {
    /// Puts the virtual entry first and gives every entry its selector id.
    pub(super) fn new(saved: Vec<DeviceEntry>, error: Option<CatalogError>) -> Self {
        let mut entries = Vec::with_capacity(saved.len() + 1);
        entries.push(DeviceEntry::virtual_a3954());
        entries.extend(saved);
        for (id, entry) in entries.iter_mut().enumerate() {
            entry.id = id;
        }
        Self { entries, error }
    }

    pub(super) fn entries(&self) -> &[DeviceEntry] {
        &self.entries
    }

    /// The stable code of a saved-list failure, or an empty string when the list was read.
    pub(super) fn error_code(&self) -> &'static str {
        self.error.map_or("", CatalogError::code)
    }

    /// Appends one saved entry and renumbers the selector.
    ///
    /// This is the debug-only test seam the UI Automation scenario uses to reach the saved-record path in a fresh
    /// configuration directory; the production catalog is exactly the virtual entry plus the release database's
    /// saved Liberty 4 Pro records.
    pub(super) fn with_saved(mut self, entry: DeviceEntry) -> Self {
        self.entries.push(entry);
        for (id, entry) in self.entries.iter_mut().enumerate() {
            entry.id = id;
        }
        self
    }
}

/// Reads the release client's saved devices and keeps the Liberty 4 Pro records.
///
/// A missing database means the release client has never saved a device yet; the pilot then offers only the
/// virtual device and creates no file of its own.
pub(super) async fn load(config_dir: &Path) -> Catalog {
    let path = config_dir.join(DATABASE_FILE);
    if !path.exists() {
        return Catalog::new(Vec::new(), None);
    }
    let database = match OpenSCQ30Database::new_file(path).await {
        Ok(database) => database,
        Err(error) => {
            // The storage error formats itself without the database path or device identifiers.
            tracing::warn!("the pilot could not open the saved device list: {error}");
            return Catalog::new(Vec::new(), Some(CatalogError::Database));
        }
    };
    match database.fetch_all_paired_devices().await {
        Ok(records) => Catalog::new(saved_entries(&records), None),
        Err(error) => {
            tracing::warn!("the pilot could not read the saved device list: {error}");
            Catalog::new(Vec::new(), Some(CatalogError::Database))
        }
    }
}

/// Selects the saved records that open through the pilot's modular driver.
///
/// The saved model only has to name the pilot model through its modular driver; the record is opened by its
/// address and the session identifies the public code from the link. Demonstration records are not offered
/// again: the virtual entry of the same model is always available. Duplicate labels get an ordinal so the
/// selector stays unambiguous without publishing an address.
fn saved_entries(records: &[PairedDevice]) -> Vec<DeviceEntry> {
    let selected: Vec<&PairedDevice> = records
        .iter()
        .filter(|record| !record.is_demo && driver(record.model) == Some(PILOT_MODEL))
        .collect();
    let mut labels = selected
        .iter()
        .map(|record| crate::view::model_name(record.model))
        .collect::<Vec<_>>();
    let total = labels.len();
    for (position, label) in labels.iter_mut().enumerate() {
        if total > 1 {
            *label = format!("{label} · {}", position + 1);
        }
    }
    selected
        .into_iter()
        .zip(labels)
        .map(|(record, label)| {
            DeviceEntry::saved_a3954(
                label,
                RedactedMac::from_octets(record.mac_address.into_array()),
            )
        })
        .collect()
}

/// Maps a saved storage model to its modular driver, as the CLI does before opening a saved device.
fn driver(model: DeviceModel) -> Option<ModelDriver> {
    let code: &'static str = model.into();
    registry::by_code(code.strip_prefix("Soundcore")?)
}

/// The result of opening the selected profile, as the card shows it.
///
/// The profile metadata and this result are one linked pair: every result names the profile it belongs
/// to. The open is in progress until the session itself confirms the selected profile, so a transport
/// that resolves the device but then fails to open a session cannot leave a stale success on the card.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OpenResult {
    /// No open attempt has been started since the window appeared.
    Idle,
    /// The transport or the session is still opening the selected profile.
    Opening,
    /// The session confirmed the selected profile, so the open succeeded.
    Started,
    /// The attempt ended without a confirmed session for the selected profile.
    Failed(OpenError),
}

/// The selector's published state and the device list behind it. Lives on the UI thread.
pub(super) struct DeviceBinding {
    entries: Vec<DeviceEntry>,
    error_code: &'static str,
    selected: Option<usize>,
    opening: bool,
    profile: String,
    open_result: OpenResult,
}

impl DeviceBinding {
    pub(super) fn new(catalog: Catalog) -> Self {
        Self {
            entries: catalog.entries().to_vec(),
            error_code: catalog.error_code(),
            selected: None,
            opening: false,
            profile: String::new(),
            open_result: OpenResult::Idle,
        }
    }

    /// The entry the pilot opens first when the window appears.
    pub(super) fn first(&self) -> Option<DeviceEntry> {
        self.entries.first().cloned()
    }

    /// The selected entry, or the first one when nothing is selected.
    pub(super) fn selected_entry(&self) -> Option<DeviceEntry> {
        self.selected
            .and_then(|id| self.entries.get(id))
            .cloned()
            .or_else(|| self.first())
    }

    /// Marks the selection, so the window shows it before the open attempt begins.
    pub(super) fn select(&mut self, window: &PilotWindow, id: usize) -> Option<DeviceEntry> {
        let entry = self.entries.get(id)?.clone();
        self.selected = Some(id);
        self.opening = false;
        self.publish(window);
        Some(entry)
    }

    /// The transport open started: the previous session is gone and this profile is being opened.
    pub(super) fn opening(&mut self, window: &PilotWindow, entry: &DeviceEntry) {
        self.selected = Some(entry.id);
        self.opening = true;
        self.profile = entry.profile();
        self.open_result = OpenResult::Opening;
        self.publish(window);
    }

    /// The session for the selected profile exists. Its result stays in progress until the session
    /// confirms the device in its own snapshot.
    pub(super) fn opened(&mut self, window: &PilotWindow, entry: &DeviceEntry) {
        self.opening = false;
        self.profile = entry.profile();
        self.publish(window);
    }

    /// The transport could not be resolved or opened, so no session exists for the selected profile.
    pub(super) fn failed(&mut self, window: &PilotWindow, entry: &DeviceEntry, error: OpenError) {
        self.opening = false;
        self.profile = entry.profile();
        self.open_result = OpenResult::Failed(error);
        self.publish(window);
    }

    /// Updates the selected profile's result and returns whether this view confirms it for writes.
    pub(super) fn apply_view(&mut self, window: &PilotWindow, view: &SessionView) -> bool {
        let Some(entry) = self.selected.and_then(|id| self.entries.get(id)) else {
            return false;
        };
        let expected = entry.model;
        let opening = self.open_result == OpenResult::Opening;
        let result = match view.connection {
            ConnectionState::Ready(state) if state.model == expected => OpenResult::Started,
            ConnectionState::Ready(state) => OpenResult::Failed(OpenError::ProfileMismatch {
                expected,
                actual: state.model,
            }),
            ConnectionState::Unidentified(identity) => OpenResult::Failed(match identity.model {
                Some(actual) if actual != expected => {
                    OpenError::ProfileMismatch { expected, actual }
                }
                _ => OpenError::ProfileUnconfirmed(identity.reason),
            }),
            ConnectionState::Failed(error) if opening => {
                OpenResult::Failed(OpenError::Session(error))
            }
            ConnectionState::PoweringOff
            | ConnectionState::PoweredOff
            | ConnectionState::Closed
                if opening =>
            {
                OpenResult::Failed(OpenError::Session(SessionError::Closed))
            }
            _ => return false,
        };
        if self.open_result != result {
            self.open_result = result;
            self.publish(window);
        }
        result == OpenResult::Started
    }

    /// The published typed result of the open attempt, linked to the profile metadata it belongs to.
    fn open_result_text(&self) -> String {
        match self.open_result {
            OpenResult::Idle => String::new(),
            OpenResult::Opening => format!("Opening({})", self.profile),
            OpenResult::Started => format!("Started({})", self.profile),
            OpenResult::Failed(error) => format!("Failed({}, {error:?})", self.profile),
        }
    }

    /// Publishes the list, the selection and the linked metadata/result of the last open attempt.
    pub(super) fn publish(&self, window: &PilotWindow) {
        let global = window.global::<PilotDevices>();
        let devices = self
            .entries
            .iter()
            .map(|entry| PilotDevice {
                id: entry.id as i32,
                label: entry.label.clone().into(),
                demo: entry.demo,
            })
            .collect::<Vec<_>>();
        global.set_devices(ModelRc::new(VecModel::from(devices)));
        global.set_selected(self.selected.map_or(-1, |id| id as i32));
        global.set_opening(self.opening);
        global.set_profile(self.profile.clone().into());
        global.set_open_result(self.open_result_text().into());
        global.set_open_failed(matches!(self.open_result, OpenResult::Failed(_)));
        global.set_catalog_code(self.error_code.into());
    }
}

#[cfg(test)]
mod tests {
    use macaddr::MacAddr6;
    use openscq30_lib::DeviceModel;

    use super::*;

    fn record(mac: [u8; 6], model: DeviceModel, is_demo: bool) -> PairedDevice {
        PairedDevice {
            mac_address: MacAddr6::from(mac),
            model,
            is_demo,
        }
    }

    #[test]
    fn keeps_only_saved_liberty_4_pro_records() {
        let entries = saved_entries(&[
            record([0, 0, 0, 0, 0, 1], DeviceModel::SoundcoreA3954, false),
            // a demonstration record is served by the virtual entry instead
            record([0, 0, 0, 0, 0, 2], DeviceModel::SoundcoreA3954, true),
            // another model keeps using the release client until its own pilot acceptance
            record([0, 0, 0, 0, 0, 3], DeviceModel::SoundcoreA3028, false),
        ]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].model, PILOT_MODEL);
        assert!(!entries[0].demo);
    }

    #[test]
    fn duplicate_labels_get_an_ordinal_without_an_address() {
        let entries = saved_entries(&[
            record([2, 17, 34, 51, 68, 85], DeviceModel::SoundcoreA3954, false),
            record([2, 17, 34, 51, 68, 86], DeviceModel::SoundcoreA3954, false),
        ]);
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            ["Liberty 4 Pro · 1", "Liberty 4 Pro · 2"]
        );
        for entry in &entries {
            let debug = format!("{entry:?}");
            assert!(
                !debug.contains("85"),
                "the address stays out of logs: {debug}"
            );
        }
    }

    #[test]
    fn the_catalog_offers_the_virtual_entry_first_and_numbers_every_entry() {
        let catalog = Catalog::new(
            vec![DeviceEntry::saved_a3954(
                "Liberty 4 Pro".to_owned(),
                RedactedMac::from_octets([0, 0, 0, 0, 0, 1]),
            )],
            None,
        );
        let entries = catalog.entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, 0);
        assert!(entries[0].demo);
        assert_eq!(entries[1].id, 1);
        assert!(!entries[1].demo);
        assert_eq!(entries[1].profile(), "Liberty 4 Pro (A3954)");
    }

    #[tokio::test]
    async fn a_missing_database_offers_only_the_virtual_device() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let catalog = load(directory.path()).await;
        assert_eq!(catalog.entries().len(), 1);
        assert!(catalog.entries()[0].demo);
        assert_eq!(catalog.error_code(), "");
        assert!(
            !directory.path().join(DATABASE_FILE).exists(),
            "the pilot does not create the release database"
        );
    }

    #[tokio::test]
    async fn reads_the_saved_liberty_4_pro_from_the_release_database() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join(DATABASE_FILE);
        {
            let database = OpenSCQ30Database::new_file(path.clone())
                .await
                .expect("open the saved device database");
            database
                .upsert_paired_device(record(
                    [0, 0, 0, 0, 0, 1],
                    DeviceModel::SoundcoreA3954,
                    false,
                ))
                .await
                .expect("save a Liberty 4 Pro record");
            database
                .upsert_paired_device(record(
                    [0, 0, 0, 0, 0, 2],
                    DeviceModel::SoundcoreA3028,
                    false,
                ))
                .await
                .expect("save another saved record");
        }

        let catalog = load(directory.path()).await;
        assert_eq!(catalog.error_code(), "");
        let entries = catalog.entries();
        assert_eq!(entries.len(), 2, "the virtual entry, then the saved one");
        assert_eq!(entries[1].label, "Liberty 4 Pro");
        assert!(matches!(entries[1].source, DeviceSource::Saved(_)));
    }
}
