//! The pilot's device selector.
//!
//! It offers the virtual Liberty 4 Pro used by the reproducible contract tests and the saved records of the
//! release client's 1.x device list. Every saved record is matched to the modular core through the shared
//! [`registry`]: the record's storage model names a public code, and a code with a driver is offered, opened by
//! its address and confirmed by the session. No second table of model codes exists here or in the window: the
//! catalog and the card show what the registry implements. A record whose model has no driver is not dropped
//! silently; it is listed as an [`UnavailableRecord`] with its typed reason, so the window can say why it cannot
//! be opened.
//!
//! A saved device is selected by the address kept with the record, exactly as `cli/src/session.rs` selects a
//! saved device; the record's model is a selection, not a connection hint. The platform transport discovers the
//! RFCOMM service UUID and the session identifies the device from the link itself, so the UUID that names another
//! public code wins over the saved record and the window blocks the record (a later snapshot of that session is
//! not attributed to the record).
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
//! Offering every registered code instead of the Liberty 4 Pro release gate follows the switching conditions
//! agreed in [#142].
//!
//! [#142]: https://github.com/SckraT/OpenSCL4/issues/142

use std::collections::HashMap;
use std::path::Path;

use openscl4_session::{ConnectionState, ModelDriver, SessionError, SessionView, registry};
use openscl4_transport::RedactedMac;
use openscq30_lib::{
    DeviceModel,
    storage::{PairedDevice, SavedDevicesError, SavedDevicesStore},
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::lifecycle::OpenError;
use super::ui::{PilotDevice, PilotDevices, PilotWindow};

/// The model the selector's virtual entry answers as. The virtual responder the reproducible contract tests
/// replay is the Liberty 4 Pro; the session reads that identity from the state response.
const VIRTUAL_MODEL: ModelDriver = ModelDriver::A3954;

/// The saved model record that belongs to [`VIRTUAL_MODEL`], for the window's name, code and art helpers.
const VIRTUAL_STORAGE_MODEL: DeviceModel = DeviceModel::SoundcoreA3954;

/// The database file the release client and the CLI keep their saved devices in, under the config directory.
pub(super) const DATABASE_FILE: &str = "database.sqlite";

/// One selectable device: the virtual test device, or one saved record the modular core implements.
#[derive(Clone)]
pub(super) struct DeviceEntry {
    /// The stable handle the window passes back with a card's action. It is assigned once, so removing another
    /// card neither renames nor shifts it.
    pub(super) id: usize,
    /// The model name without a duplicate ordinal: the card shows it inside [`DeviceEntry::label`].
    pub(super) base_label: String,
    /// The name the card shows: the model name, or its ordinal when the catalog holds several records of it. Never
    /// an identifier.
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
        let label = crate::view::model_name(VIRTUAL_STORAGE_MODEL);
        Self {
            id: 0,
            base_label: label.clone(),
            label,
            model: VIRTUAL_MODEL,
            demo: true,
            source: DeviceSource::Virtual,
        }
    }

    /// One saved record of a model the modular core implements.
    pub(super) fn saved(model: ModelDriver, label: String, mac: RedactedMac) -> Self {
        Self {
            id: 0,
            base_label: label.clone(),
            label,
            model,
            demo: false,
            source: DeviceSource::Saved(mac),
        }
    }

    /// One saved Liberty 4 Pro record; the comparison stand's tests build their entries with it.
    pub(super) fn saved_a3954(label: String, mac: RedactedMac) -> Self {
        Self::saved(VIRTUAL_MODEL, label, mac)
    }

    /// The metadata the window shows next to the result of opening this entry: the model name and the public
    /// code, never the address.
    pub(super) fn profile(&self) -> String {
        format!("{} ({})", self.label, self.model.code())
    }

    /// Whether the app's catalog holds this entry as a saved record, so its card can offer Forget.
    ///
    /// The virtual Liberty 4 Pro is served by the window itself and has no record to remove; every saved entry
    /// (and every saved record without a driver, whose card is built from [`UnavailableRecord`]) does.
    pub(super) fn forgettable(&self) -> bool {
        matches!(self.source, DeviceSource::Saved(_))
    }

    /// The saved record's address, when this entry is one. The address goes only to the storage operation, never to
    /// the window or a log line.
    pub(super) fn saved_mac(&self) -> Option<RedactedMac> {
        match self.source {
            DeviceSource::Saved(mac) => Some(mac),
            DeviceSource::Virtual => None,
        }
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

/// A saved record whose model the modular core has no driver for.
///
/// The record is not offered as a selection: the window lists it with its model and the reason it cannot be
/// opened, so the entry is explained instead of disappearing from the user's device list. It stays a saved record
/// of the app's catalog, so its card can still offer Forget (#301).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct UnavailableRecord {
    /// The storage model the saved record names, for the card's name, code and art.
    pub(super) model: DeviceModel,
    /// Why no selection can open it.
    pub(super) reason: UnavailableReason,
    /// The record's address, kept for the catalog write that removes it and published nowhere.
    pub(super) mac: RedactedMac,
}

impl UnavailableRecord {
    /// A saved record of `model` with the reason its driver is missing.
    pub(super) const fn no_driver(model: DeviceModel, mac: RedactedMac) -> Self {
        Self {
            model,
            reason: UnavailableReason::NoDriver,
            mac,
        }
    }
}

impl std::fmt::Debug for UnavailableRecord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A saved record carries an address elsewhere; this one is only the storage model and the reason.
        f.debug_struct("UnavailableRecord")
            .field("model", &self.model)
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

/// Why a saved record cannot be opened. The stable variant is what the window's reason is keyed by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum UnavailableReason {
    /// The release database has the record, but no modular driver implements its model.
    NoDriver,
}

impl UnavailableReason {
    /// The stable code of the reason, for a log line or a diagnostic; never a device identifier.
    pub(super) const fn code(self) -> &'static str {
        match self {
            Self::NoDriver => "SavedDevice(NoDriver)",
        }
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
    /// Saved records whose model has no driver; they are cards with a reason, never selections.
    unavailable: Vec<UnavailableRecord>,
    error: Option<CatalogError>,
}

impl Catalog {
    /// Puts the virtual entry first, numbers the entries and gives every card its model-name label.
    pub(super) fn new(saved: Vec<DeviceEntry>, error: Option<CatalogError>) -> Self {
        let mut entries = Vec::with_capacity(saved.len() + 1);
        entries.push(DeviceEntry::virtual_a3954());
        entries.extend(saved);
        for (id, entry) in entries.iter_mut().enumerate() {
            entry.id = id;
        }
        normalize_labels(&mut entries);
        Self {
            entries,
            unavailable: Vec::new(),
            error,
        }
    }

    pub(super) fn entries(&self) -> &[DeviceEntry] {
        &self.entries
    }

    /// The saved records that cannot be opened, for the cards that name the reason.
    pub(super) fn unavailable(&self) -> &[UnavailableRecord] {
        &self.unavailable
    }

    /// Adds the saved records whose model has no driver. The loading path fills this from the release database;
    /// tests also build a catalog with one to exercise the unavailable card.
    pub(super) fn with_unavailable(mut self, unavailable: Vec<UnavailableRecord>) -> Self {
        self.unavailable = unavailable;
        self
    }

    /// The stable code of a saved-list failure, or an empty string when the list was read.
    pub(super) fn error_code(&self) -> &'static str {
        self.error.map_or("", CatalogError::code)
    }

    /// Appends one saved entry and gives every card its model-name label.
    ///
    /// This is the debug-only test seam the UI Automation scenario uses to reach the saved-record path in a fresh
    /// configuration directory; the production catalog is exactly the virtual entry plus the release database's
    /// saved records.
    pub(super) fn with_saved(mut self, mut entry: DeviceEntry) -> Self {
        entry.id = self.entries.len();
        self.entries.push(entry);
        normalize_labels(&mut self.entries);
        self
    }

    /// Drops the saved record of `mac` and renumbers the remaining cards, so a record written into the same store
    /// again is offered once and every card keeps the handle its position gives it.
    ///
    /// The window's live list hands out the next handle as the number of cards it holds, so a gap a dropped record
    /// left behind would let a later Add reuse a handle another card already names. This is the startup catalog,
    /// before the window names any card by a handle; the live list keeps its own handles when a card leaves.
    pub(super) fn without_saved(mut self, mac: RedactedMac) -> Self {
        let octets = mac.octets();
        self.entries
            .retain(|entry| entry.saved_mac().map(|saved| saved.octets()) != Some(octets));
        self.unavailable
            .retain(|record| record.mac.octets() != octets);
        for (id, entry) in self.entries.iter_mut().enumerate() {
            entry.id = id;
        }
        self
    }
}

/// Gives every saved entry the label its card shows: the model name while one record of it is in the catalog, and
/// the numbered ordinals `Name · 1`..`Name · N` when several are.
///
/// The startup load and a live add or remove run this same rule, so two records of one model read the same whichever
/// path put them in the catalog, and a record that left does not leave an ordinal behind. The virtual entry is the
/// window's own demo device, not a saved record of that model, so it keeps its model-name label.
pub(super) fn normalize_labels(entries: &mut [DeviceEntry]) {
    let mut totals: HashMap<String, usize> = HashMap::new();
    for entry in entries.iter().filter(|entry| !entry.demo) {
        *totals.entry(entry.base_label.clone()).or_default() += 1;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for entry in entries.iter_mut() {
        let base = entry.base_label.clone();
        if entry.demo || totals.get(&base).copied().unwrap_or_default() < 2 {
            entry.label = base;
            continue;
        }
        let position = seen.entry(base.clone()).or_default();
        *position += 1;
        entry.label = format!("{base} · {position}");
    }
}

/// Import the original profile snapshot before upgrading the catalog. A version-zero database
/// has no profile tables yet. Retry that import only after a successful schema upgrade.
pub(super) async fn load_startup(config_dir: &Path) -> (super::profiles::Store, Catalog) {
    let mut imported = super::migration::run(config_dir);
    let store = SavedDevicesStore::new(config_dir.join(DATABASE_FILE));
    let mut records = store.list().await;
    // Migration 0 creates both profile tables and rolls back if either already exists.
    // Skip automatic startup migration after a failed marker, snapshot, record or store check.
    let sqlite_error = matches!(imported, Err(super::migration::Error::Sqlite));
    if matches!(records, Err(SavedDevicesError::UnmigratedSchema))
        && (imported.is_ok() || sqlite_error)
    {
        records = match store.initialize().await {
            Ok(()) => {
                if sqlite_error {
                    imported = super::migration::run(config_dir);
                }
                store.list().await
            }
            Err(error) => Err(error),
        };
    }
    let mut library = super::open_library_with(config_dir, |_| imported);
    // The TOML predates the SQLite store. Only offer its profiles on explicit request.
    if library.error.is_none() {
        match crate::model::legacy::equalizer_profiles(config_dir).await {
            Ok(profiles) => library.config_profiles = profiles,
            Err(_) => tracing::warn!("could not read EQ profiles from config.toml"),
        }
    }
    let catalog = catalog_from_records(records);
    (library, catalog)
}

#[cfg(test)]
pub(super) async fn load(config_dir: &Path) -> Catalog {
    load_startup(config_dir).await.1
}

/// Maps saved devices through the modular registry without exposing storage errors to the window.
fn catalog_from_records(records: Result<Vec<PairedDevice>, SavedDevicesError>) -> Catalog {
    match records {
        Ok(records) => {
            let (entries, unavailable) = saved_records(&records);
            for record in &unavailable {
                // The public model code and the reason are not identifiers, so the log line stays safe.
                tracing::warn!(
                    "a saved device record cannot be opened: {} ({})",
                    record.model,
                    record.reason.code()
                );
            }
            Catalog::new(entries, None).with_unavailable(unavailable)
        }
        Err(error) => {
            // The storage error formats itself without the database path or device identifiers.
            tracing::warn!("the pilot could not read the saved device list: {error}");
            Catalog::new(Vec::new(), Some(CatalogError::Database))
        }
    }
}

/// Selects the saved records that open through the modular core and names the ones that cannot.
///
/// The record's storage model is matched to a driver through the shared [`registry`]: the catalog holds no model
/// list of its own, so every registered public code (all forty of them) is offered as soon as the core implements
/// it. A model the registry does not implement becomes an [`UnavailableRecord`] with its reason. Demonstration
/// records are not offered: the virtual entry is the reproducible demo device, and the release client's demo
/// devices are not real saved links the platform transport could open. Every entry keeps the model's name; the
/// catalog numbers duplicates when the entries reach it, so no address is needed to tell two records apart.
fn saved_records(records: &[PairedDevice]) -> (Vec<DeviceEntry>, Vec<UnavailableRecord>) {
    let mut entries = Vec::new();
    let mut unavailable = Vec::new();
    for record in records.iter().filter(|record| !record.is_demo) {
        match saved_entry(record) {
            Some(entry) => entries.push(entry),
            None => unavailable.push(UnavailableRecord::no_driver(
                record.model,
                RedactedMac::from_octets(record.mac_address.into_array()),
            )),
        }
    }
    (entries, unavailable)
}

/// The saved entry a record of a model the modular core implements names, or `None` when it has no driver.
///
/// The label is the model's own name; the caller that appends an entry to a live catalog disambiguates duplicates.
pub(super) fn saved_entry(record: &PairedDevice) -> Option<DeviceEntry> {
    let model = driver(record.model)?;
    Some(DeviceEntry::saved(
        model,
        crate::view::model_name(record.model),
        RedactedMac::from_octets(record.mac_address.into_array()),
    ))
}

/// The record a stored catalog write left behind, for the entry the window appends to its live catalog.
///
/// A model the modular core implements becomes a selectable entry; any other saved model becomes an
/// [`UnavailableRecord`] with its reason, exactly as the startup load maps it.
pub(super) enum SavedRecord {
    Entry(DeviceEntry),
    Unavailable(UnavailableRecord),
}

impl SavedRecord {
    pub(super) fn of(record: &PairedDevice) -> Self {
        match saved_entry(record) {
            Some(entry) => Self::Entry(entry),
            None => Self::Unavailable(UnavailableRecord::no_driver(
                record.model,
                RedactedMac::from_octets(record.mac_address.into_array()),
            )),
        }
    }
}

/// Maps a saved storage model to its modular driver, as the CLI does before opening a saved device.
///
/// The mapping goes through the public code and the shared registry, never through a list here: a record is
/// offered exactly when [`registry::by_code`] implements its code.
fn driver(model: DeviceModel) -> Option<ModelDriver> {
    let code: &'static str = model.into();
    registry::by_code(code.strip_prefix("Soundcore")?)
}

/// The session model a snapshot confirms for its attempt.
///
/// Only a session's own identification may attribute a device to a saved record. The connecting stages carry no
/// model; a syncing or ready connection and a read-only identity do, and a recovering connection keeps the model
/// it already confirmed. The window compares that model with the selected record's model, not with the record's
/// name: a mismatch blocks the record instead of publishing the other device's state under it.
pub(super) fn confirmed_model(view: &SessionView) -> Option<ModelDriver> {
    match &view.connection {
        ConnectionState::SyncingLdac(model) | ConnectionState::SyncingState(model) => Some(*model),
        ConnectionState::Ready(state) => Some(state.model),
        ConnectionState::Unidentified(identity) => identity.model,
        ConnectionState::Reconnecting { last_confirmed, .. } => Some(last_confirmed.model),
        ConnectionState::Connecting
        | ConnectionState::ProbingIdentity
        | ConnectionState::ProbingState(_)
        | ConnectionState::PoweringOff
        | ConnectionState::PoweredOff
        | ConnectionState::Closed
        | ConnectionState::Failed(_) => None,
    }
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

/// How many public codes the core registry is expected to carry.
///
/// It is a deliberate tripwire rather than a second list: the catalog tests derive their records from
/// `registry::DRIVERS`, and this number makes a driver added to or removed from that registry fail the tests
/// that assume the current set, so the expected size is changed here once instead of in each assertion.
#[cfg(test)]
pub(super) const REGISTERED_DRIVERS: usize = 40;

#[cfg(test)]
mod tests {
    use macaddr::MacAddr6;
    use openscl4_models::registry;
    use openscq30_lib::{DeviceModel, storage::OpenSCQ30Database};

    use super::*;

    fn record(mac: [u8; 6], model: DeviceModel, is_demo: bool) -> PairedDevice {
        PairedDevice {
            mac_address: MacAddr6::from(mac),
            model,
            is_demo,
        }
    }

    /// The storage model of a driver, through the code the registry and the storage enum share.
    fn storage_model(driver: ModelDriver) -> DeviceModel {
        format!("Soundcore{}", driver.code())
            .parse()
            .unwrap_or_else(|_| panic!("{} has a storage model", driver.code()))
    }

    #[test]
    fn every_registered_code_maps_through_the_core_registry() {
        // The source of truth is the core's own driver list, not a table in this test: a code registered there
        // must be offered as that driver's entry, and the storage model that names it must not be a second list.
        let records: Vec<PairedDevice> = registry::DRIVERS
            .into_iter()
            .enumerate()
            .map(|(index, driver)| {
                let octet = u8::try_from(index + 1).expect("the registered codes fit one octet");
                record([0, 0, 0, 0, 0, octet], storage_model(driver), false)
            })
            .collect();
        assert_eq!(
            REGISTERED_DRIVERS,
            records.len(),
            "the core registry has the expected number of drivers"
        );

        let (entries, unavailable) = saved_records(&records);
        assert_eq!(records.len(), entries.len());
        assert!(unavailable.is_empty());
        for (driver, entry) in registry::DRIVERS.iter().zip(&entries) {
            assert_eq!(*driver, entry.model);
            assert!(!entry.demo);
        }
        assert_eq!(
            registry::DRIVERS.map(ModelDriver::code).as_slice(),
            entries
                .iter()
                .map(|entry| entry.model.code())
                .collect::<Vec<_>>()
                .as_slice()
        );
    }

    #[test]
    fn a_saved_model_without_a_driver_is_listed_with_its_reason() {
        let records = [record(
            [0, 0, 0, 0, 0, 1],
            DeviceModel::SoundcoreDevelopment,
            false,
        )];
        let (entries, unavailable) = saved_records(&records);
        assert!(entries.is_empty(), "an unimplemented model is no selection");
        assert_eq!(
            vec![UnavailableRecord::no_driver(
                DeviceModel::SoundcoreDevelopment,
                RedactedMac::from_octets([0, 0, 0, 0, 0, 1]),
            )],
            unavailable
        );
        assert_eq!(
            "SavedDevice(NoDriver)",
            unavailable[0].reason.code(),
            "the reason has a stable code"
        );
        assert_eq!(
            "UnavailableRecord",
            format!("{:?}", unavailable[0])
                .split(' ')
                .next()
                .unwrap_or(""),
            "the record's address stays out of its debug output"
        );

        // The catalog still starts on the virtual entry and lists the record as a card with its reason.
        let catalog = Catalog::new(entries, None).with_unavailable(unavailable);
        assert_eq!(1, catalog.entries().len());
        assert!(catalog.entries()[0].demo);
        assert_eq!(1, catalog.unavailable().len());
        assert_eq!(
            DeviceModel::SoundcoreDevelopment,
            catalog.unavailable()[0].model
        );
    }

    #[test]
    fn every_saved_record_of_an_implemented_model_is_offered() {
        let (entries, unavailable) = saved_records(&[
            record([0, 0, 0, 0, 0, 1], DeviceModel::SoundcoreA3954, false),
            // a demonstration record is served by the virtual entry instead of a platform transport
            record([0, 0, 0, 0, 0, 2], DeviceModel::SoundcoreA3954, true),
            record([0, 0, 0, 0, 0, 3], DeviceModel::SoundcoreA3062, false),
            record([0, 0, 0, 0, 0, 4], DeviceModel::SoundcoreA3949, false),
        ]);
        assert!(unavailable.is_empty());
        assert_eq!(
            vec![ModelDriver::A3954, ModelDriver::A3062, ModelDriver::A3949],
            entries.iter().map(|entry| entry.model).collect::<Vec<_>>()
        );
        assert!(entries.iter().all(|entry| !entry.demo));
    }

    #[test]
    fn duplicate_labels_get_an_ordinal_without_an_address() {
        let (entries, unavailable) = saved_records(&[
            record([2, 17, 34, 51, 68, 85], DeviceModel::SoundcoreA3954, false),
            record([2, 17, 34, 51, 68, 86], DeviceModel::SoundcoreA3954, false),
            record([2, 17, 34, 51, 68, 87], DeviceModel::SoundcoreA3062, false),
        ]);
        assert!(unavailable.is_empty());
        let catalog = Catalog::new(entries, None);
        assert_eq!(
            catalog
                .entries()
                .iter()
                .map(|entry| entry.label.as_str())
                .collect::<Vec<_>>(),
            [
                "Liberty 4 Pro",
                "Liberty 4 Pro · 1",
                "Liberty 4 Pro · 2",
                "Space One Pro"
            ],
            "two saved records of one model are told apart by an ordinal, the virtual entry stays the demo device"
        );
        for entry in &catalog.entries()[1..] {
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
            vec![
                DeviceEntry::saved(
                    ModelDriver::A3954,
                    "Liberty 4 Pro".to_owned(),
                    RedactedMac::from_octets([0, 0, 0, 0, 0, 1]),
                ),
                DeviceEntry::saved(
                    ModelDriver::A3062,
                    "Space One Pro".to_owned(),
                    RedactedMac::from_octets([0, 0, 0, 0, 0, 2]),
                ),
            ],
            None,
        );
        let entries = catalog.entries();
        assert_eq!(3, entries.len());
        assert_eq!(entries[0].id, 0);
        assert!(entries[0].demo);
        assert_eq!(entries[1].id, 1);
        assert!(!entries[1].demo);
        assert_eq!(entries[1].profile(), "Liberty 4 Pro (A3954)");
        assert_eq!(entries[2].id, 2);
        assert_eq!(entries[2].profile(), "Space One Pro (A3062)");
    }

    #[test]
    fn a_snapshot_names_its_session_model_only_once_the_session_identified_it() {
        use openscl4_session::{
            ConnectionState, SessionError, UnidentifiedReason, UnidentifiedState,
        };

        let state = |model| {
            let fixture = match model {
                ModelDriver::A3954 => {
                    include_bytes!("../../../core/data/a3954-pilot-state.bin").as_slice()
                }
                ModelDriver::A3062 => {
                    include_bytes!("../../../core/data/a3062-pilot-state.bin").as_slice()
                }
                ModelDriver::A3949 => {
                    include_bytes!("../../../core/data/a3949-pilot-state.bin").as_slice()
                }
                other => panic!("no fixture for {}", other.code()),
            };
            let mut decoder = openscl4_protocol::FrameDecoder::default();
            decoder.push(fixture);
            let frame = decoder
                .next_frame()
                .expect("the fixture frame decodes")
                .expect("a complete frame");
            model
                .decode_state(&frame.body)
                .expect("the measured state is valid for its driver")
        };
        let view = |connection| SessionView {
            revision: 1,
            generation: 1,
            connection,
            last_confirmed: None,
            peers: None,
            peer_read_requires_reconnect: false,
        };

        assert_eq!(None, confirmed_model(&view(ConnectionState::Connecting)));
        assert_eq!(
            Some(ModelDriver::A3062),
            confirmed_model(&view(ConnectionState::SyncingState(ModelDriver::A3062)))
        );
        assert_eq!(
            Some(ModelDriver::A3954),
            confirmed_model(&view(ConnectionState::Ready(state(ModelDriver::A3954))))
        );
        assert_eq!(
            Some(ModelDriver::A3949),
            confirmed_model(&view(ConnectionState::Unidentified(UnidentifiedState {
                model: Some(ModelDriver::A3949),
                reason: UnidentifiedReason::IncompatibleState,
            })))
        );
        assert_eq!(
            Some(ModelDriver::A3954),
            confirmed_model(&view(ConnectionState::Reconnecting {
                last_confirmed: state(ModelDriver::A3954),
                reason: SessionError::Closed,
            }))
        );
        assert_eq!(
            None,
            confirmed_model(&view(ConnectionState::Failed(SessionError::Timeout(
                openscl4_session::IoStage::Receive
            ))))
        );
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
    async fn reads_the_saved_models_and_the_ones_without_a_driver_from_the_release_database() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join(DATABASE_FILE);
        {
            let database = OpenSCQ30Database::new_file(path.clone())
                .await
                .expect("open the saved device database");
            for (octet, model) in [
                (1, DeviceModel::SoundcoreA3954),
                (2, DeviceModel::SoundcoreA3062),
                (3, DeviceModel::SoundcoreDevelopment),
            ] {
                database
                    .upsert_paired_device(record([0, 0, 0, 0, 0, octet], model, false))
                    .await
                    .expect("save a record");
            }
        }

        let catalog = load(directory.path()).await;
        assert_eq!(catalog.error_code(), "");
        let entries = catalog.entries();
        assert_eq!(
            3,
            entries.len(),
            "the virtual entry, then the two saved ones"
        );
        assert!(entries[0].demo);
        let saved: Vec<(&str, Option<ModelDriver>)> = entries[1..]
            .iter()
            .map(|entry| (entry.label.as_str(), Some(entry.model)))
            .collect();
        assert!(
            saved.contains(&("Liberty 4 Pro", Some(ModelDriver::A3954)))
                && saved.contains(&("Space One Pro", Some(ModelDriver::A3062))),
            "the database order is not the catalog's order: {saved:?}"
        );
        assert!(
            entries[1..]
                .iter()
                .all(|entry| matches!(entry.source, DeviceSource::Saved(_)))
        );
        assert_eq!(1, catalog.unavailable().len());
        assert_eq!(
            DeviceModel::SoundcoreDevelopment,
            catalog.unavailable()[0].model
        );
    }

    #[tokio::test]
    async fn an_ordinary_load_creates_no_database_or_directory_when_both_are_missing() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let missing = directory.path().join("not-created-yet");
        let catalog = load(&missing).await;
        assert_eq!(catalog.entries().len(), 1);
        assert!(catalog.entries()[0].demo);
        assert_eq!(catalog.error_code(), "");
        assert!(
            !missing.exists(),
            "a load creates no configuration directory"
        );
        assert!(
            !missing.join(DATABASE_FILE).exists(),
            "a load creates no database file"
        );
    }

    #[tokio::test]
    async fn loading_an_existing_empty_database_prepares_it_for_saved_devices() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join(DATABASE_FILE);
        std::fs::write(&path, []).expect("existing version-zero database");

        let (library, catalog) = load_startup(directory.path()).await;
        assert!(
            library.error.is_none(),
            "profile import recovers on the same start"
        );
        assert_eq!("", catalog.error_code());
        assert_eq!(1, catalog.entries().len());
        assert!(catalog.entries()[0].demo);
        assert!(
            SavedDevicesStore::new(path)
                .list()
                .await
                .expect("current schema")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn an_unsupported_import_marker_blocks_automatic_migration_at_startup() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join(DATABASE_FILE);
        std::fs::write(&path, []).expect("existing version-zero database");
        let marker = directory.path().join(crate::pilot::migration::MARKER_FILE);
        std::fs::write(&marker, br#"{"schema_version":2}"#).expect("future marker");
        let (library, catalog) = load_startup(directory.path()).await;
        assert!(library.error.is_some());
        assert_eq!("SavedDevices(Database)", catalog.error_code());
        assert_eq!(0, std::fs::metadata(&path).expect("original file").len());

        std::fs::remove_file(marker).expect("repair marker");
        let (library, catalog) = load_startup(directory.path()).await;
        assert!(library.error.is_none());
        assert_eq!("", catalog.error_code());
    }

    #[tokio::test]
    async fn a_future_catalog_is_refused_without_changing_its_bytes() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join(DATABASE_FILE);
        std::fs::write(&path, []).expect("empty database");
        SavedDevicesStore::new(&path)
            .initialize()
            .await
            .expect("current database");
        let mut bytes = std::fs::read(&path).expect("SQLite file");
        // SQLite stores PRAGMA user_version as a big-endian integer at offset 60.
        bytes[60..64].copy_from_slice(&i32::MAX.to_be_bytes());
        std::fs::write(&path, &bytes).expect("future schema");

        assert_eq!(
            "SavedDevices(Database)",
            load(directory.path()).await.error_code()
        );
        assert_eq!(bytes, std::fs::read(path).expect("untouched database"));
    }

    #[tokio::test]
    async fn an_unreadable_database_is_reported_and_left_untouched() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path().join(DATABASE_FILE);
        std::fs::write(&path, b"not a sqlite database").expect("write the corrupt fixture");
        let catalog = load(directory.path()).await;
        assert_eq!(catalog.entries().len(), 1);
        assert!(catalog.entries()[0].demo);
        assert_eq!(catalog.error_code(), "SavedDevices(Database)");
        assert_eq!(
            b"not a sqlite database".as_slice(),
            std::fs::read(&path)
                .expect("the fixture still reads")
                .as_slice(),
            "the failed read leaves the database untouched"
        );
    }

    #[tokio::test]
    async fn saved_and_demonstration_records_survive_a_restart_with_the_virtual_demo_entry() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let store = SavedDevicesStore::new(directory.path().join(DATABASE_FILE));
        let real = record([0, 0, 0, 0, 0, 1], DeviceModel::SoundcoreA3954, false);
        let demo = record([0, 0, 0, 0, 0, 2], DeviceModel::SoundcoreA3062, true);
        store.add(real).await.expect("save the saved record");
        store
            .add(demo)
            .await
            .expect("save the demonstration record");

        // A fresh store and a fresh catalog load read both records after a restart: the saved record is offered
        // next to the virtual demonstration entry, while a stored demonstration record stays a record of the
        // shared store instead of a second platform entry.
        let reopened = SavedDevicesStore::new(directory.path().join(DATABASE_FILE));
        let records = reopened
            .list()
            .await
            .expect("the records read after a restart");
        assert!(records.contains(&real));
        assert!(records.contains(&demo));
        let catalog = load(directory.path()).await;
        assert_eq!(catalog.error_code(), "");
        let entries = catalog.entries();
        assert_eq!(
            2,
            entries.len(),
            "the virtual demo entry and the saved record"
        );
        assert!(
            entries[0].demo,
            "the virtual demonstration entry is offered"
        );
        assert_eq!(entries[1].label, "Liberty 4 Pro");
        assert!(matches!(entries[1].source, DeviceSource::Saved(_)));
    }
}
