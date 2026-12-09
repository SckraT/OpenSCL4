//! The existing Add device dialog in the closed pilot's window, with the release client's own catalog path.
//!
//! The dialog is `desktop/ui/pages/add_device.slint`, unchanged in shape: the exact model first, then which of the
//! platform's paired devices it is. The listing and the write go through [`CatalogPath`]; the production value is
//! the release client's [`openscq30_lib::OpenSCQ30Session`] over the app's own database, so a device the window adds
//! is the same saved record the release client would add and the window's catalog opens it through the same
//! platform transport the release client uses. A model with no modular driver is still written as the release client
//! writes it and its card names the reason instead of disappearing (the catalog's `UnavailableRecord` rule).
//!
//! The dialog's demo mode is not offered in this window: the modular core opens saved records through its transport,
//! and the window's reproducible demo device is the virtual entry (#298). Writing a demo record would be a saved
//! record no transport here could open, so the pilot hides that part of the dialog (`AppState.add-demo-unavailable`)
//! and installs no handler that would write one. The release window keeps its demo mode unchanged.
//!
//! Every request carries a token: closing the dialog or choosing another model abandons the request it was showing,
//! and the result of an abandoned request changes nothing. The session owner is not involved in discovery — only
//! the one [`Lifecycle`](super::lifecycle) worker opens, closes and cancels sessions; this module only lists paired
//! devices and writes/removes the catalog record.

use std::{future::Future, path::PathBuf, pin::Pin, sync::Arc};

use macaddr::MacAddr6;
use openscl4_transport::RedactedMac;
use openscq30_lib::{
    DeviceModel, OpenSCQ30Session, connection::ConnectionDescriptor, device, storage::PairedDevice,
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{Dispatch, Event};
use crate::{
    AppWindow, FailureKind, PairedOption, controller, model::device_art::EarbudsColor, view,
};

/// The future of one catalog operation, boxed so the seam stays usable as a trait object.
pub(super) type CatalogFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Why a catalog operation failed, in the window's typed terms.
///
/// The mapping starts from [`crate::controller::failure`] — the release client's own classification of the same
/// library errors — so the Add dialog tells the user the same causes whichever window asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CatalogFailure {
    /// The platform's Bluetooth adapter is off; the dialog shows the release window's Bluetooth banner.
    BluetoothOff,
    /// The platform does not know the device any more.
    NotFound,
    /// The platform or the storage did not answer in time.
    TimedOut,
    /// The library's own words, for a cause the window has no name for.
    Other(String),
}

impl CatalogFailure {
    /// The typed failure of a library operation, as the window shows it.
    fn of(error: &device::Error) -> Self {
        match controller::failure(error) {
            controller::Failure::BluetoothOff => Self::BluetoothOff,
            controller::Failure::NotFound => Self::NotFound,
            controller::Failure::TimedOut => Self::TimedOut,
            controller::Failure::Other(details) => Self::Other(details),
        }
    }

    /// The dialog's failure tone. Bluetooth-off is the dialog's own banner and has no failure kind.
    fn kind(&self) -> FailureKind {
        match self {
            Self::BluetoothOff | Self::Other(_) => FailureKind::Other,
            Self::NotFound => FailureKind::NotFound,
            Self::TimedOut => FailureKind::TimedOut,
        }
    }

    /// The library's own words, for a cause the window has no name for; empty otherwise.
    fn details(&self) -> String {
        match self {
            Self::Other(details) => details.clone(),
            Self::BluetoothOff | Self::NotFound | Self::TimedOut => String::new(),
        }
    }
}

/// The release client's catalog path: the platform discovery and the saved-record store the Add dialog uses.
///
/// The trait is the seam the window tests substitute: the flow, the dialog state and the window's own actions are
/// the production ones, while a test supplies which paired devices the platform lists. The production value is
/// [`ReleaseCatalog`], the release client's `OpenSCQ30Session` over the app's database.
pub(super) trait CatalogPath: Send + Sync + 'static {
    /// The platform's paired devices of `model`, as `OpenSCQ30Session::list_devices` reports them.
    fn discover(
        &self,
        model: DeviceModel,
    ) -> CatalogFuture<Result<Vec<ConnectionDescriptor>, CatalogFailure>>;
    /// Writes the selected record into the app's catalog, as `OpenSCQ30Session::pair` does.
    fn save(&self, record: PairedDevice) -> CatalogFuture<Result<(), CatalogFailure>>;
    /// Removes the saved record, as `OpenSCQ30Session::unpair` does. The address stays opaque to the window.
    fn remove(&self, mac: RedactedMac) -> CatalogFuture<Result<(), CatalogFailure>>;
}

/// The release client's catalog path: the same `OpenSCQ30Session` operations `desktop/src/controller.rs` runs.
///
/// A session is opened per operation, so the pilot never holds the release database open while it is not in use;
/// the startup catalog load stays read-only, and a missing database file is created only by the first operation
/// that opens a session for the Add dialog (discovery, write or removal).
pub(super) struct ReleaseCatalog {
    database: PathBuf,
}

impl ReleaseCatalog {
    pub(super) fn new(database: PathBuf) -> Self {
        Self { database }
    }
}

impl CatalogPath for ReleaseCatalog {
    fn discover(
        &self,
        model: DeviceModel,
    ) -> CatalogFuture<Result<Vec<ConnectionDescriptor>, CatalogFailure>> {
        let database = self.database.clone();
        Box::pin(async move {
            // The debug-only UI Automation seam: one synthetic paired device for the chosen model, so the window's
            // real Add flow (dialog, model choice, catalog write, Connect) can be driven without Bluetooth. The
            // record it writes is a normal saved record; only the discovery answer is substituted. A release build
            // ignores the variable.
            if let Some(found) = test_discovery(model) {
                return Ok(found);
            }
            let session = OpenSCQ30Session::new(database)
                .await
                .map_err(|error| CatalogFailure::of(&error))?;
            session
                .list_devices(model)
                .await
                .map_err(|error| CatalogFailure::of(&error))
        })
    }

    fn save(&self, record: PairedDevice) -> CatalogFuture<Result<(), CatalogFailure>> {
        let database = self.database.clone();
        Box::pin(async move {
            let session = OpenSCQ30Session::new(database)
                .await
                .map_err(|error| CatalogFailure::of(&error))?;
            session
                .pair(record)
                .await
                .map_err(|error| CatalogFailure::of(&error))
        })
    }

    fn remove(&self, mac: RedactedMac) -> CatalogFuture<Result<(), CatalogFailure>> {
        let database = self.database.clone();
        Box::pin(async move {
            let session = OpenSCQ30Session::new(database)
                .await
                .map_err(|error| CatalogFailure::of(&error))?;
            session
                .unpair(MacAddr6::from(mac.octets()))
                .await
                .map_err(|error| CatalogFailure::of(&error))
        })
    }
}

/// The debug-only discovery answer of the UI Automation scenario, when it asks for one.
///
/// It is one synthetic paired device of the chosen model: the dialog's suggestion rule matches it to the model, and
/// pairing it writes the same `PairedDevice` row the platform path writes. A release build never calls the seam.
fn test_discovery(model: DeviceModel) -> Option<Vec<ConnectionDescriptor>> {
    if !cfg!(debug_assertions) || std::env::var_os("OPENSCL4_PILOT_TEST_DISCOVERY").is_none() {
        return None;
    }
    Some(vec![ConnectionDescriptor {
        name: view::model_name(model),
        mac_address: MacAddr6::from([0x02, 0, 0, 0, 0, 1]),
    }])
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
    found: Vec<ConnectionDescriptor>,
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
        let model_name = self
            .model
            .map(|model| view::model_name(model).to_lowercase())
            .unwrap_or_default();
        let mut options: Vec<PairedOption> = self
            .found
            .iter()
            .enumerate()
            .map(|(position, device)| PairedOption {
                // The pilot keeps addresses out of the window: the row carries its position in the discovery
                // result, and the pairing request resolves it. A stale row of an abandoned request names no device.
                mac: position.to_string().into(),
                name: device.name.clone().into(),
                suggested: !model_name.is_empty()
                    && device.name.to_lowercase().contains(&model_name),
            })
            .collect();
        options.sort_by_key(|option| !option.suggested);
        state.set_paired_options(ModelRc::new(VecModel::from(options)));
        state.set_add_failure_kind(
            self.failure
                .as_ref()
                .map_or(FailureKind::None, CatalogFailure::kind),
        );
        state.set_add_error(
            self.failure
                .as_ref()
                .map(CatalogFailure::details)
                .unwrap_or_default()
                .into(),
        );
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
        self.found.clear();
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
        self.found.clear();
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
        self.found.clear();
        self.loading = true;
        self.token = self.token.wrapping_add(1);
        Some(self.token)
    }

    /// The typed result of one discovery request; a result of an abandoned request changes nothing.
    fn discovered(
        &mut self,
        token: u64,
        result: Result<Vec<ConnectionDescriptor>, CatalogFailure>,
    ) -> bool {
        if token != self.token || !self.adding || self.pairing {
            return false;
        }
        self.loading = false;
        match result {
            Ok(found) => {
                self.bluetooth_off = false;
                self.failure = None;
                self.found = found;
            }
            Err(CatalogFailure::BluetoothOff) => {
                self.found.clear();
                self.failure = None;
                self.bluetooth_off = true;
            }
            Err(failure) => {
                self.found.clear();
                self.failure = Some(failure);
            }
        }
        true
    }

    /// The record a paired-device row names, with the request token that will write it.
    ///
    /// A row of an abandoned request resolves nothing, and a second click while the first write runs is ignored.
    fn begin_pair(&mut self, handle: &str) -> Option<(PairedDevice, u64)> {
        if !self.adding || self.pairing {
            return None;
        }
        let model = self.model?;
        let position = handle.parse::<usize>().ok()?;
        let device = self.found.get(position)?;
        let record = PairedDevice {
            mac_address: device.mac_address,
            model,
            is_demo: false,
        };
        self.pairing = true;
        self.loading = true;
        self.failure = None;
        self.token = self.token.wrapping_add(1);
        Some((record, self.token))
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
                    self.found.clear();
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
    /// The release dialog closes itself by clearing `AppState.adding` (`pages/add_device.slint`), so the dialog's
    /// backend has to notice that before a result still in flight could publish the open dialog again. That close
    /// is the same abandonment as choosing another model: the request token moves on and a late discovery changes
    /// nothing.
    fn sync(&mut self, window: &AppWindow) {
        if self.add.adding && !window.global::<crate::AppState>().get_adding() {
            self.add.close();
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
        let Some((record, token)) = self.add.begin_pair(handle) else {
            return;
        };
        self.add.publish(window, color);
        let path = Arc::clone(&self.path);
        let dispatch = Arc::clone(&self.dispatch);
        let saved = record;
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
        result: Result<Vec<ConnectionDescriptor>, CatalogFailure>,
    ) {
        self.sync(window);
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
    pub(super) fn remove_record(&self, mac: RedactedMac) {
        let path = Arc::clone(&self.path);
        let dispatch = Arc::clone(&self.dispatch);
        self.runtime.spawn(async move {
            let error = path.remove(mac).await.err();
            dispatch(Event::RecordRemoved { mac, error });
        });
    }

    fn spawn_discovery(&self, model: DeviceModel, token: u64) {
        let path = Arc::clone(&self.path);
        let dispatch = Arc::clone(&self.dispatch);
        self.runtime.spawn(async move {
            let result = path.discover(model).await;
            dispatch(Event::DiscoveryFinished { token, result });
        });
    }
}
