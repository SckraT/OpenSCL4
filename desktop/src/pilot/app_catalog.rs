//! The existing Add device dialog in the closed pilot's window, with the modular catalog path.
//!
//! The dialog is `desktop/ui/pages/add_device.slint`, unchanged in shape: the exact model first, then which of the
//! platform's paired devices it is. Discovery goes through the shared [`openscq30_lib::Discovery`] rules over a
//! platform [`DiscoverySource`] and the write/removal go through the shared
//! [`openscq30_lib::storage::SavedDevicesStore`] over the app's own database. The dialog, the card and the session
//! share the same saved record shape and the saved record is opened through the session's own transport, so a device
//! the window adds is the same saved record the release client would add. A model with no modular driver is still
//! written as the release client writes it and its card names the reason instead of disappearing (the catalog's
//! `UnavailableRecord` rule).
//!
//! The dialog's demo mode is not offered in this window: the modular core opens saved records through its transport,
//! and the window's reproducible demo device is the virtual entry (#298). Writing a demo record would be a saved
//! record no transport here could open, so the pilot hides that part of the dialog (`AppState.add-demo-unavailable`)
//! and installs no handler that would write one. The release window keeps its demo mode unchanged.
//!
//! Every request carries a token. Choosing another model abandons the current request. Closing the dialog clears
//! the window flag. The next add-dialog action or discovery/pairing result triggers sync, which cancels the
//! outstanding search before a late result can change the dialog.
//! A selected paired device is written only while its discovery snapshot is still the catalog's
//! current search, so a stale selection writes no record and opens no card. The session owner is not involved in
//! discovery — only the one [`Lifecycle`](super::lifecycle) worker opens, closes and cancels sessions; this module
//! only discovers devices and writes/removes the catalog record.

use std::{
    future::Future,
    path::PathBuf,
    pin::Pin,
    sync::{Arc, Mutex, PoisonError},
};

use macaddr::MacAddr6;
use openscl4_transport::RedactedMac as TransportRedactedMac;
use openscq30_lib::{
    DeviceModel, DiscoveredDevice, Discovery, DiscoveryError, DiscoveryRequest, DiscoverySnapshot,
    DiscoverySource, RedactedMac, StubDiscoverySource,
    storage::{PairedDevice, SavedDevicesError, SavedDevicesStore},
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Dispatch, Event, catalog_source};
use crate::{AppWindow, FailureKind, PairedOption, model::device_art::EarbudsColor, view};

/// The future of one catalog operation, boxed so the seam stays usable as a trait object.
pub(super) type CatalogFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Why a catalog operation failed, in the window's own typed terms.
///
/// The catalog classifies discovery and storage failures itself; the shared window classification (`FailureKind` and
/// the message keys) stays the one place that turns a cause into a sentence, so the dialog keeps showing the same
/// understandable messages as before without reusing the monolith controller's types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CatalogFailure {
    /// The platform reports Bluetooth off or no usable adapter: the dialog's own banner, no failure kind.
    BluetoothOff,
    /// Discovery listed no device: the dialog names the not-found sentence.
    NotFound,
    /// The platform refused Bluetooth access.
    PermissionDenied,
    /// The platform's discovery capability is unavailable.
    Unavailable,
    /// The catalog store refused the read or write.
    Storage,
    /// The search was abandoned; the dialog shows nothing for it.
    Cancelled,
    /// A result or selection of a superseded search; it changes nothing.
    Stale,
}

impl From<DiscoveryError> for CatalogFailure {
    fn from(error: DiscoveryError) -> Self {
        match error {
            DiscoveryError::PermissionDenied => Self::PermissionDenied,
            DiscoveryError::BluetoothDisabled => Self::BluetoothOff,
            DiscoveryError::Unavailable => Self::Unavailable,
            DiscoveryError::Empty => Self::NotFound,
            DiscoveryError::Cancelled => Self::Cancelled,
            DiscoveryError::Stale => Self::Stale,
        }
    }
}

/// Maps a storage failure to the typed catalog cause; the error formats itself without addresses or names.
fn storage_failure(error: &SavedDevicesError) -> CatalogFailure {
    tracing::warn!("the catalog storage operation failed: {error}");
    CatalogFailure::Storage
}

/// The dialog's failure tone. Bluetooth-off is the dialog's own banner and has no failure kind.
fn failure_kind(failure: &CatalogFailure) -> FailureKind {
    match failure {
        CatalogFailure::NotFound => FailureKind::NotFound,
        CatalogFailure::BluetoothOff
        | CatalogFailure::PermissionDenied
        | CatalogFailure::Unavailable
        | CatalogFailure::Storage
        | CatalogFailure::Cancelled
        | CatalogFailure::Stale => FailureKind::Other,
    }
}

/// The dialog's failure as a catalog message. A cause with its own sentence reuses the connection-failure sentence;
/// the dialog draws its own lead-in, so the model carries only the key (#319).
fn add_failure_message(failure: Option<&CatalogFailure>) -> crate::UiMessage {
    match failure {
        None | Some(CatalogFailure::Cancelled | CatalogFailure::Stale) => crate::messages::empty(),
        Some(CatalogFailure::NotFound) => crate::messages::connect_not_found(),
        Some(
            CatalogFailure::BluetoothOff
            | CatalogFailure::PermissionDenied
            | CatalogFailure::Unavailable
            | CatalogFailure::Storage,
        ) => crate::messages::add_failed(),
    }
}

/// The modular catalog path: platform discovery and the shared saved-record store the Add dialog uses.
///
/// The trait is the seam the window tests substitute: the flow, the dialog state and the window's own actions are
/// the production ones, while a test supplies which devices the platform reports and observes the catalog write.
/// The production value is [`ModularCatalog`].
pub(super) trait CatalogPath: Send + Sync + 'static {
    /// Runs one discovery search for `model` and returns the generation-bound answer.
    fn discover(
        &self,
        model: DeviceModel,
    ) -> CatalogFuture<Result<DiscoverySnapshot, CatalogFailure>>;
    /// Cancels the current search: a pending platform answer is dropped and its result changes nothing.
    fn cancel(&self);
    /// Whether `snapshot` still belongs to this catalog's current search.
    fn validate(&self, snapshot: &DiscoverySnapshot) -> bool;
    /// Writes the selected record into the app's catalog.
    fn save(&self, record: PairedDevice) -> CatalogFuture<Result<(), CatalogFailure>>;
    /// Removes the saved record. The address stays opaque to the window.
    fn remove(&self, mac: TransportRedactedMac) -> CatalogFuture<Result<(), CatalogFailure>>;
}

/// The modular catalog path: shared discovery over the platform source and the shared saved-record store.
///
/// Every search runs on its own discovery generation; starting a search installs it as current and cancels the
/// previous one, so a platform answer or a selection from an earlier search is stale. The store is a path handle and
/// an ordinary load never creates a missing database; only the first `add` does, exactly as the shared store states.
pub(super) struct ModularCatalog {
    database: PathBuf,
    source: Arc<dyn DiscoverySource>,
    current: Mutex<Option<Discovery>>,
}

impl ModularCatalog {
    pub(super) fn new(database: PathBuf) -> Self {
        Self::with_source(database, catalog_source::platform_source())
    }

    pub(super) fn with_source(database: PathBuf, source: Arc<dyn DiscoverySource>) -> Self {
        Self {
            database,
            source,
            current: Mutex::new(None),
        }
    }

    fn store(&self) -> SavedDevicesStore {
        SavedDevicesStore::new(self.database.clone())
    }

    /// Makes `discovery` the current search and cancels the search it replaces.
    fn install(&self, discovery: Discovery) {
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(previous) = current.replace(discovery) {
            previous.cancel();
        }
    }
}

impl CatalogPath for ModularCatalog {
    fn discover(
        &self,
        model: DeviceModel,
    ) -> CatalogFuture<Result<DiscoverySnapshot, CatalogFailure>> {
        // The debug-only UI Automation seam substitutes the platform source, not the shared discovery rules or
        // the store: the dialog still runs a real search over the synthetic answer, and pairing still writes the
        // same saved record. A release build ignores the variable.
        let source = test_discovery_source(model).unwrap_or_else(|| Arc::clone(&self.source));
        let discovery = Discovery::from_source(source);
        // Install synchronously, before the returned future is polled, so two quick model choices settle in the
        // order the window asked for them and the later choice owns the current generation.
        self.install(discovery.clone());
        Box::pin(async move {
            discovery
                .search(DiscoveryRequest::new().with_requested_model(model))
                .await
                .map_err(CatalogFailure::from)
        })
    }

    fn cancel(&self) {
        let current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(discovery) = current.as_ref() {
            discovery.cancel();
        }
    }

    fn validate(&self, snapshot: &DiscoverySnapshot) -> bool {
        let current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        current
            .as_ref()
            .is_some_and(|discovery| discovery.validate(snapshot).is_ok())
    }

    fn save(&self, record: PairedDevice) -> CatalogFuture<Result<(), CatalogFailure>> {
        let store = self.store();
        Box::pin(async move {
            store
                .add(record)
                .await
                .map_err(|error| storage_failure(&error))
        })
    }

    fn remove(&self, mac: TransportRedactedMac) -> CatalogFuture<Result<(), CatalogFailure>> {
        let store = self.store();
        Box::pin(async move {
            let address = MacAddr6::from(mac.octets());
            let result = match store.remove(address).await {
                Err(SavedDevicesError::UnmigratedSchema) => {
                    store
                        .initialize()
                        .await
                        .map_err(|error| storage_failure(&error))?;
                    store.remove(address).await
                }
                result => result,
            };
            result.map_err(|error| storage_failure(&error))
        })
    }
}

/// The debug-only discovery answer of the UI Automation scenario, when it asks for one.
///
/// It is one synthetic paired device of the chosen model: the shared suggestion rule matches it to the model, and
/// pairing it writes the same `PairedDevice` row the platform path writes. A value that names a model code (such as
/// `A3005`) makes the discovery of that model answer the window's typed not-found failure instead, so the UI
/// Automation scenario can drive the dialog's translated failure state. A release build never calls the seam.
fn test_discovery_source(model: DeviceModel) -> Option<Arc<dyn DiscoverySource>> {
    // Headless tests inject their own source. A developer's UIA environment must never
    // replace it, even when the test binary was built with debug assertions.
    if cfg!(test) || !cfg!(debug_assertions) {
        return None;
    }
    let requested = std::env::var("OPENSCL4_PILOT_TEST_DISCOVERY").ok()?;
    let stub = StubDiscoverySource::new();
    if requested == view::model_code(model) {
        stub.push_error(DiscoveryError::Empty);
    } else {
        stub.push_devices(vec![DiscoveredDevice::new(
            RedactedMac::from_octets([0x02, 0, 0, 0, 0, 1]),
            view::model_name(model),
            [openscq30_lib::SERIAL_PORT_UUID],
        )]);
    }
    Some(Arc::new(stub))
}

/// The dialog's published state and the request it is showing.
///
/// The state is the release dialog's `AppState` fields one for one; keeping it here instead of in `Backend` means the
/// catalog flow has one owner and the window only publishes it.
#[derive(Default)]
struct AddFlow {
    adding: bool,
    model: Option<DeviceModel>,
    query: String,
    kind: i32,
    /// The discovery or pairing request the dialog currently shows. A result of any other request is abandoned.
    token: u64,
    loading: bool,
    bluetooth_off: bool,
    /// The discovery answer of the current request, bound to its search generation.
    snapshot: Option<DiscoverySnapshot>,
    failure: Option<CatalogFailure>,
    /// Whether the paired device rows are being written to the catalog.
    pairing: bool,
}

impl AddFlow {
    /// The AppState words of the dialog; the steps the window changes on its own are not set here.
    fn publish(&self, window: &AppWindow, color: EarbudsColor) {
        let state = window.global::<crate::AppState>();
        state.set_adding(self.adding);
        state.set_model_query(self.query.clone().into());
        state.set_model_kind(self.kind);
        // The pilot's dialog has no demo mode; the release window leaves its own choice alone.
        state.set_add_demo(false);
        state.set_add_loading(self.loading);
        state.set_add_bluetooth_off(self.bluetooth_off);
        state.set_models(ModelRc::new(VecModel::from(view::model_options(
            &self.query,
            self.kind,
            color,
        ))));
        if let Some(model) = self.model {
            state.set_add_model_name(view::model_name(model).into());
            state.set_add_model_code(view::model_code(model).into());
            state.set_add_model_art(view::art_image(model, color));
            state.set_add_model_is_speaker(view::is_speaker(model));
        }
        let mut options: Vec<PairedOption> = self
            .snapshot
            .as_ref()
            .map(|snapshot| {
                snapshot
                    .variants()
                    .iter()
                    .enumerate()
                    .map(|(position, device)| PairedOption {
                        // The pilot keeps addresses out of the window: the row carries its position in the
                        // discovery result, and the pairing request resolves it. A stale row of an abandoned
                        // request names no device.
                        mac: position.to_string().into(),
                        name: device.name().to_owned().into(),
                        suggested: device.is_suggested(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        options.sort_by_key(|option| !option.suggested);
        state.set_paired_options(ModelRc::new(VecModel::from(options)));
        state.set_add_failure_kind(
            self.failure
                .as_ref()
                .map_or(FailureKind::None, failure_kind),
        );
        state.set_add_error_message(add_failure_message(self.failure.as_ref()));
    }

    /// Opens the dialog at the model step, abandoning whatever request the previous dialog had in flight.
    fn open(&mut self) {
        let token = self.token.wrapping_add(1);
        *self = Self {
            adding: true,
            token,
            ..Self::default()
        };
    }

    /// Closes the dialog and abandons its request: a discovery that finishes afterwards changes nothing.
    fn close(&mut self) {
        self.adding = false;
        self.loading = false;
        self.pairing = false;
        self.snapshot = None;
        self.token = self.token.wrapping_add(1);
    }

    /// The model search and kind chips: the same shared model list the release window filters.
    fn filter(&mut self, query: &str, kind: i32) {
        self.query = query.to_owned();
        self.kind = kind;
    }

    /// Chooses the exact model and starts discovery of its paired devices; returns the request token.
    fn choose(&mut self, model: DeviceModel) -> u64 {
        self.model = Some(model);
        self.failure = None;
        self.bluetooth_off = false;
        self.snapshot = None;
        self.loading = true;
        self.token = self.token.wrapping_add(1);
        self.token
    }

    /// Runs discovery again for the chosen model; returns the request token, if there is a model to list.
    fn refresh(&mut self) -> Option<u64> {
        if !self.adding || self.pairing {
            return None;
        }
        let _ = self.model?;
        self.failure = None;
        self.bluetooth_off = false;
        self.snapshot = None;
        self.loading = true;
        self.token = self.token.wrapping_add(1);
        Some(self.token)
    }

    /// The typed result of one discovery request; a result of an abandoned request changes nothing.
    fn discovered(
        &mut self,
        token: u64,
        result: Result<DiscoverySnapshot, CatalogFailure>,
    ) -> bool {
        if token != self.token || !self.adding || self.pairing {
            return false;
        }
        // A cancelled or superseded answer is not a failure of the dialog; an abandoned request already moved the
        // token, so this only guards a cancellation racing the result.
        if matches!(
            result,
            Err(CatalogFailure::Cancelled | CatalogFailure::Stale)
        ) {
            return false;
        }
        self.loading = false;
        match result {
            Ok(snapshot) => {
                self.bluetooth_off = false;
                self.failure = None;
                self.snapshot = Some(snapshot);
            }
            Err(CatalogFailure::BluetoothOff) => {
                self.snapshot = None;
                self.failure = None;
                self.bluetooth_off = true;
            }
            Err(failure) => {
                self.snapshot = None;
                self.failure = Some(failure);
            }
        }
        true
    }

    /// The record a paired-device row names and the discovery answer it belongs to.
    ///
    /// A row of an abandoned or cleared answer resolves nothing, and a second click while the first write runs is
    /// ignored. The caller validates the snapshot before the write starts.
    fn selection(&self, handle: &str) -> Option<(PairedDevice, DiscoverySnapshot)> {
        if !self.adding || self.pairing {
            return None;
        }
        let model = self.model?;
        let position = handle.parse::<usize>().ok()?;
        let snapshot = self.snapshot.clone()?;
        let device = snapshot.variants().get(position)?;
        let record = PairedDevice {
            mac_address: MacAddr6::from(device.address().octets()),
            model,
            is_demo: false,
        };
        Some((record, snapshot))
    }

    /// Starts the catalog write for the selected row and returns the request token.
    fn begin_pair(&mut self) -> u64 {
        self.pairing = true;
        self.loading = true;
        self.failure = None;
        self.token = self.token.wrapping_add(1);
        self.token
    }

    /// The typed result of one catalog write.
    ///
    /// The record is returned even when the dialog was closed while the write ran: it is in the catalog either way,
    /// so the window must show its card. Only a request that is still the dialog's own opens the new device.
    fn finish_pair(
        &mut self,
        token: u64,
        result: Result<PairedDevice, CatalogFailure>,
    ) -> Option<PairOutcome> {
        let open = token == self.token;
        self.pairing = false;
        self.loading = false;
        match result {
            Ok(record) => {
                if open {
                    self.adding = false;
                    self.snapshot = None;
                }
                Some(PairOutcome { record, open })
            }
            Err(failure) => {
                // A write that failed keeps the dialog open on its typed cause; the paired rows stay listed so
                // the user can retry. An abandoned dialog is not reopened by its result.
                if open {
                    self.failure = Some(failure);
                } else {
                    tracing::warn!(
                        "a catalog write finished after its dialog was closed: {failure:?}"
                    );
                }
                None
            }
        }
    }
}

/// The record a catalog write stored, and whether it is still the dialog's own selection.
pub(super) struct PairOutcome {
    pub(super) record: PairedDevice,
    /// Whether the window should open the new record: the request is still the dialog's and the user has not
    /// abandoned it.
    pub(super) open: bool,
}

/// The Add device dialog and the catalog path behind it.
pub(super) struct CatalogBinding {
    path: Arc<dyn CatalogPath>,
    dispatch: Dispatch,
    runtime: tokio::runtime::Handle,
    add: AddFlow,
}

impl CatalogBinding {
    pub(super) fn new(
        path: Arc<dyn CatalogPath>,
        dispatch: Dispatch,
        runtime: tokio::runtime::Handle,
    ) -> Self {
        Self {
            path,
            dispatch,
            runtime,
            add: AddFlow::default(),
        }
    }

    /// Follows the window when the dialog's own close button was used.
    ///
    /// The close button clears only `AppState.adding`. The next add-dialog action or
    /// discovery/pairing result calls this method to invalidate the token and cancel the outstanding search.
    fn sync(&mut self, window: &AppWindow) {
        if self.add.adding && !window.global::<crate::AppState>().get_adding() {
            self.add.close();
            self.path.cancel();
        }
    }

    /// Publishes the dialog's current state, e.g. after the window's language changed.
    pub(super) fn publish(&mut self, window: &AppWindow, color: EarbudsColor) {
        self.sync(window);
        self.add.publish(window, color);
    }

    /// Opens the release window's Add device dialog at its model step.
    pub(super) fn open(&mut self, window: &AppWindow, color: EarbudsColor) {
        self.sync(window);
        self.add.open();
        self.add.publish(window, color);
    }

    /// Filters the model list by the search text and the kind chip.
    pub(super) fn filter(
        &mut self,
        window: &AppWindow,
        color: EarbudsColor,
        query: &str,
        kind: i32,
    ) {
        self.sync(window);
        self.add.filter(query, kind);
        self.add.publish(window, color);
    }

    /// Chooses the exact model: the dialog moves to its paired-device step and discovery starts.
    pub(super) fn choose(&mut self, window: &AppWindow, color: EarbudsColor, code: &str) {
        self.sync(window);
        let Some(model) = view::find_model(code) else {
            return;
        };
        let token = self.add.choose(model);
        self.add.publish(window, color);
        self.spawn_discovery(model, token);
    }

    /// Lists the paired devices of the chosen model again.
    pub(super) fn refresh(&mut self, window: &AppWindow, color: EarbudsColor) {
        self.sync(window);
        let Some(model) = self.add.model else {
            return;
        };
        let Some(token) = self.add.refresh() else {
            return;
        };
        self.add.publish(window, color);
        self.spawn_discovery(model, token);
    }

    /// Writes the device a paired-device row names into the app's catalog.
    pub(super) fn pair(&mut self, window: &AppWindow, color: EarbudsColor, handle: &str) {
        self.sync(window);
        let Some((saved, snapshot)) = self.add.selection(handle) else {
            return;
        };
        if !self.path.validate(&snapshot) {
            // A selection of a superseded or cancelled search writes no record and opens no card.
            tracing::debug!("ignored a paired-device selection of a superseded discovery");
            return;
        }
        let token = self.add.begin_pair();
        self.add.publish(window, color);
        let path = Arc::clone(&self.path);
        let dispatch = Arc::clone(&self.dispatch);
        self.runtime.spawn(async move {
            let result = path.save(saved).await.map(|()| saved);
            dispatch(Event::Paired { token, result });
        });
    }

    /// A discovery result from the catalog path.
    pub(super) fn discovered(
        &mut self,
        window: &AppWindow,
        color: EarbudsColor,
        token: u64,
        result: Result<DiscoverySnapshot, CatalogFailure>,
    ) {
        self.sync(window);
        if let Ok(snapshot) = &result
            && !self.path.validate(snapshot)
        {
            // A superseded discovery answer changes nothing.
            return;
        }
        if self.add.discovered(token, result) {
            self.add.publish(window, color);
        }
    }

    /// A catalog write result, or `None` when it failed or was abandoned.
    pub(super) fn paired(
        &mut self,
        window: &AppWindow,
        color: EarbudsColor,
        token: u64,
        result: Result<PairedDevice, CatalogFailure>,
    ) -> Option<PairOutcome> {
        self.sync(window);
        let outcome = self.add.finish_pair(token, result);
        self.add.publish(window, color);
        outcome
    }

    /// Removes one saved record from the app's catalog. The window removes the card from the result's event, so a
    /// storage failure never drops a card the catalog still has.
    pub(super) fn remove_record(&self, mac: TransportRedactedMac) {
        let path = Arc::clone(&self.path);
        let dispatch = Arc::clone(&self.dispatch);
        self.runtime.spawn(async move {
            let error = path.remove(mac).await.err();
            dispatch(Event::RecordRemoved { mac, error });
        });
    }

    fn spawn_discovery(&self, model: DeviceModel, token: u64) {
        let path = Arc::clone(&self.path);
        // Build the discovery future on the UI thread so the catalog installs this search as current in the order
        // the window asked for it, before the background task is polled.
        let discovery = path.discover(model);
        let dispatch = Arc::clone(&self.dispatch);
        self.runtime.spawn(async move {
            let result = discovery.await;
            dispatch(Event::DiscoveryFinished { token, result });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe_device(name: &str) -> DiscoveredDevice {
        DiscoveredDevice::new(
            RedactedMac::from_octets([0x02, 0, 0, 0, 0, 1]),
            name,
            [openscq30_lib::SERIAL_PORT_UUID],
        )
    }

    #[test]
    fn discovery_refusals_map_to_the_typed_catalog_causes() {
        assert_eq!(
            CatalogFailure::PermissionDenied,
            DiscoveryError::PermissionDenied.into()
        );
        assert_eq!(
            CatalogFailure::BluetoothOff,
            DiscoveryError::BluetoothDisabled.into()
        );
        assert_eq!(
            CatalogFailure::Unavailable,
            DiscoveryError::Unavailable.into()
        );
        assert_eq!(CatalogFailure::NotFound, DiscoveryError::Empty.into());
        assert_eq!(CatalogFailure::Cancelled, DiscoveryError::Cancelled.into());
        assert_eq!(CatalogFailure::Stale, DiscoveryError::Stale.into());
        assert_eq!(
            FailureKind::NotFound,
            failure_kind(&CatalogFailure::NotFound)
        );
        for failure in [
            CatalogFailure::BluetoothOff,
            CatalogFailure::PermissionDenied,
            CatalogFailure::Unavailable,
            CatalogFailure::Storage,
        ] {
            assert_eq!(FailureKind::Other, failure_kind(&failure));
            assert_eq!(
                crate::messages::ADD_FAILED,
                add_failure_message(Some(&failure)).key.as_str()
            );
        }
        assert_eq!(
            crate::messages::CONNECT_NOT_FOUND,
            add_failure_message(Some(&CatalogFailure::NotFound))
                .key
                .as_str()
        );
        assert_eq!(
            crate::messages::empty(),
            add_failure_message(Some(&CatalogFailure::Cancelled))
        );
    }

    #[test]
    fn every_storage_error_is_a_typed_storage_failure() {
        for error in [
            SavedDevicesError::NotFound,
            SavedDevicesError::TargetMismatch,
            SavedDevicesError::UnmigratedSchema,
            SavedDevicesError::MissingDatabase,
            SavedDevicesError::TaskFailed,
        ] {
            assert_eq!(CatalogFailure::Storage, storage_failure(&error));
        }
    }

    #[tokio::test]
    async fn constructing_the_catalog_creates_no_database_and_the_store_is_the_only_writer() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = directory.path().join("database.sqlite");
        let catalog =
            ModularCatalog::with_source(database.clone(), Arc::new(StubDiscoverySource::new()));
        assert!(
            !database.exists(),
            "constructing the catalog creates no database"
        );
        let record = PairedDevice {
            mac_address: MacAddr6::from([0x02, 0, 0, 0, 0, 1]),
            model: DeviceModel::SoundcoreA3062,
            is_demo: false,
        };
        catalog.save(record).await.expect("the record is saved");
        let store = SavedDevicesStore::new(&database);
        assert_eq!(
            Some(record),
            store
                .get(record.mac_address)
                .await
                .expect("the record reads")
        );
        catalog
            .remove(TransportRedactedMac::from_octets([0x02, 0, 0, 0, 0, 1]))
            .await
            .expect("the record is removed");
        assert_eq!(
            None,
            store
                .get(record.mac_address)
                .await
                .expect("the removal reads")
        );
        assert_eq!(
            Err(CatalogFailure::Storage),
            catalog
                .remove(TransportRedactedMac::from_octets([0x02, 0, 0, 0, 0, 9]))
                .await,
            "removing a missing record is a typed storage failure"
        );
    }

    #[tokio::test]
    async fn removing_a_missing_record_prepares_an_older_database_without_adding_a_record() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = directory.path().join("database.sqlite");
        std::fs::write(&database, []).expect("existing version-zero database");
        let catalog =
            ModularCatalog::with_source(database.clone(), Arc::new(StubDiscoverySource::new()));
        assert_eq!(
            Err(CatalogFailure::Storage),
            catalog
                .remove(TransportRedactedMac::from_octets([0x02, 0, 0, 0, 0, 9]))
                .await
        );
        assert!(
            SavedDevicesStore::new(database)
                .list()
                .await
                .expect("current schema")
                .is_empty()
        );
    }

    #[tokio::test]
    async fn a_corrupt_database_refuses_the_catalog_write_and_removal() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let database = directory.path().join("database.sqlite");
        std::fs::write(&database, b"not a sqlite database").expect("write the corrupt fixture");
        let catalog = ModularCatalog::with_source(database, Arc::new(StubDiscoverySource::new()));
        let record = PairedDevice {
            mac_address: MacAddr6::from([0x02, 0, 0, 0, 0, 1]),
            model: DeviceModel::SoundcoreA3062,
            is_demo: false,
        };
        assert_eq!(Err(CatalogFailure::Storage), catalog.save(record).await);
        assert_eq!(
            Err(CatalogFailure::Storage),
            catalog
                .remove(TransportRedactedMac::from_octets([0x02, 0, 0, 0, 0, 1]))
                .await
        );
    }

    #[tokio::test]
    async fn a_later_search_or_cancellation_invalidates_the_previous_selection() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let source = Arc::new(StubDiscoverySource::new());
        source.push_devices(vec![probe_device("Space One Pro")]);
        source.push_devices(vec![probe_device("Space One Pro")]);
        let catalog = ModularCatalog::with_source(directory.path().join("database.sqlite"), source);
        let first = catalog
            .discover(DeviceModel::SoundcoreA3062)
            .await
            .expect("the first search lists the device");
        assert!(catalog.validate(&first));
        let second = catalog
            .discover(DeviceModel::SoundcoreA3062)
            .await
            .expect("the second search lists the device");
        assert!(
            !catalog.validate(&first),
            "a selection of the previous search is stale"
        );
        assert!(catalog.validate(&second));
        catalog.cancel();
        assert!(
            !catalog.validate(&second),
            "a selection of a cancelled search is stale"
        );
    }

    #[tokio::test]
    async fn a_cancelled_search_returns_cancelled_and_releases_the_platform_answer() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let source = Arc::new(StubDiscoverySource::new());
        let gate = source.push_held();
        let catalog = Arc::new(ModularCatalog::with_source(
            directory.path().join("database.sqlite"),
            source.clone(),
        ));
        let running = tokio::spawn(catalog.discover(DeviceModel::SoundcoreA3062));
        for _ in 0..100 {
            if source.calls() > 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(1, source.calls(), "the platform source was polled");
        catalog.cancel();
        assert_eq!(
            Err(CatalogFailure::Cancelled),
            running.await.expect("the search task did not panic")
        );
        assert!(
            !gate.release(vec![probe_device("Space One Pro")]),
            "cancellation dropped the pending platform answer"
        );
    }
}
