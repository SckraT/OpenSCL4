//! UniFFI bridge over the shared Bluetooth discovery for adding a device.
//!
//! The platform adapter on the Kotlin side owns Bluetooth permissions, adapter
//! state and bonded-device enumeration; this module applies the shared model
//! and RFCOMM service selection rules and returns typed connection variants.
//! It never creates `OpenSCQ30Session`, a driver or a connection. Every search
//! carries a generation bound to this instance: cancelling or starting another
//! search invalidates the previous result, and `validate` rejects a stale or
//! foreign snapshot. Refusals are typed `ModularDiscoveryError` values and
//! never substitute a virtual demonstration device.
//!
//! The bridge reports the only virtual demonstration device the Android modular
//! session can open: A3954. A demonstration record of any other model cannot be
//! served by the modular bridge.

#![forbid(unsafe_code)]

use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use async_trait::async_trait;
use openscq30_i18n::Translate;
use openscq30_lib::{
    DeviceModel,
    connection::ConnectionDescriptor,
    discovery::{
        ConnectionVariant, DiscoveredDevice, Discovery, DiscoveryError, DiscoveryRequest,
        DiscoverySnapshot, DiscoverySource, ModelResolution, RedactedMac,
    },
};
use tokio::runtime::Runtime;

use crate::serializable;

/// Typed failure of one discovery search or snapshot validation.
///
/// The variants carry no address, device name, serial number or platform
/// message; Kotlin maps them to a typed `DiscoveryFailure` and logs it, and
/// user-visible text stays out of scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ModularDiscoveryError {
    /// Bluetooth access was denied or its permission was revoked.
    #[error("bluetooth permission denied")]
    PermissionDenied,
    /// The Bluetooth adapter is off or unavailable.
    #[error("bluetooth is disabled")]
    BluetoothDisabled,
    /// The platform discovery capability is unavailable.
    #[error("bluetooth discovery is unavailable")]
    Unavailable,
    /// No devices were discovered, or the request filtered every device out.
    #[error("no bluetooth devices found")]
    Empty,
    /// The caller cancelled the search.
    #[error("discovery was cancelled")]
    Cancelled,
    /// A newer search, cancellation or another instance superseded this result.
    #[error("discovery result is stale")]
    Stale,
    /// The discovery runtime could not be started.
    #[error("discovery runtime unavailable")]
    RuntimeUnavailable,
}

impl From<DiscoveryError> for ModularDiscoveryError {
    fn from(error: DiscoveryError) -> Self {
        match error {
            DiscoveryError::PermissionDenied => Self::PermissionDenied,
            DiscoveryError::BluetoothDisabled => Self::BluetoothDisabled,
            DiscoveryError::Unavailable => Self::Unavailable,
            DiscoveryError::Empty => Self::Empty,
            DiscoveryError::Cancelled => Self::Cancelled,
            DiscoveryError::Stale => Self::Stale,
        }
    }
}

impl From<ModularDiscoveryError> for DiscoveryError {
    fn from(error: ModularDiscoveryError) -> Self {
        match error {
            ModularDiscoveryError::PermissionDenied => Self::PermissionDenied,
            ModularDiscoveryError::BluetoothDisabled => Self::BluetoothDisabled,
            ModularDiscoveryError::Unavailable | ModularDiscoveryError::RuntimeUnavailable => {
                Self::Unavailable
            }
            ModularDiscoveryError::Empty => Self::Empty,
            ModularDiscoveryError::Cancelled => Self::Cancelled,
            ModularDiscoveryError::Stale => Self::Stale,
        }
    }
}

impl From<uniffi::UnexpectedUniFFICallbackError> for ModularDiscoveryError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unavailable
    }
}

/// One Bluetooth device as reported by the Android platform adapter.
///
/// The platform adapter owns permissions, adapter state and enumeration. The
/// record carries only the address, name and RFCOMM service UUIDs needed for
/// the shared selection; its `Debug` output redacts the address and name.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModularDiscoveredDevice {
    /// Bluetooth address reported by the platform.
    pub address: serializable::MacAddr6,
    /// Bluetooth name shown by the platform, empty when the platform reports none.
    pub name: String,
    /// RFCOMM service UUIDs the device exposes.
    pub services: Vec<serializable::Uuid>,
}

impl fmt::Debug for ModularDiscoveredDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModularDiscoveredDevice")
            .field("address", &"<redacted-mac>")
            .field("name", &"<redacted-name>")
            .field("service_count", &self.services.len())
            .finish()
    }
}

/// Platform discovery source implemented on the Kotlin side.
#[uniffi::export(with_foreign)]
#[async_trait]
pub trait ModularDiscoverySource: Send + Sync {
    /// Enumerates the bonded devices currently available to the platform.
    async fn discover(&self) -> Result<Vec<ModularDiscoveredDevice>, ModularDiscoveryError>;
}

struct ForeignDiscoverySource {
    source: Arc<dyn ModularDiscoverySource>,
}

#[async_trait]
impl DiscoverySource for ForeignDiscoverySource {
    async fn discover(&self) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        let devices = self.source.discover().await?;
        Ok(devices
            .into_iter()
            .map(|device| {
                DiscoveredDevice::new(
                    RedactedMac::from_octets(device.address.0.into_array()),
                    device.name,
                    device.services.into_iter().map(|service| service.0),
                )
            })
            .collect())
    }
}

/// Options for one discovery search.
#[derive(uniffi::Record)]
pub struct ModularDiscoveryRequest {
    /// Optional case-insensitive device-name filter; unset shows every discovered device.
    pub name_query: Option<String>,
    /// The model chosen in the add dialog; devices resolving to it are suggested.
    pub requested_model: Option<serializable::DeviceModel>,
}

impl From<ModularDiscoveryRequest> for DiscoveryRequest {
    fn from(request: ModularDiscoveryRequest) -> Self {
        let mut converted = Self::new();
        if let Some(query) = request.name_query {
            converted = converted.with_name_query(query);
        }
        if let Some(model) = request.requested_model {
            converted = converted.with_requested_model(model.0);
        }
        converted
    }
}

/// One compatible connection variant for adding a discovered device.
///
/// The address keeps the platform target; the service UUID and model carry
/// the shared selection result. `is_suggested` is true only when the resolved
/// model equals the requested model. The `Debug` output redacts the address
/// and Bluetooth name.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModularConnectionVariant {
    /// Bluetooth address of the discovered device. Never formatted into logs or errors.
    pub address: serializable::MacAddr6,
    /// Bluetooth name shown by the platform. Never formatted into logs or errors.
    pub name: String,
    /// RFCOMM service selected for the connection.
    pub service_uuid: serializable::Uuid,
    /// Resolved public model name, when the resolution is unambiguous.
    pub selected_model: Option<String>,
    /// Candidate model names of an ambiguous resolution, in catalog order.
    pub ambiguous_models: Vec<String>,
    /// Whether the resolved model equals the requested model.
    pub is_suggested: bool,
}

impl From<ConnectionVariant> for ModularConnectionVariant {
    fn from(variant: ConnectionVariant) -> Self {
        let (selected_model, ambiguous_models) = match variant.model() {
            ModelResolution::Selected(model) => (Some(model.to_string()), Vec::new()),
            ModelResolution::Unknown => (None, Vec::new()),
            ModelResolution::Ambiguous { candidates } => (
                None,
                candidates.iter().map(|model| model.to_string()).collect(),
            ),
        };
        Self {
            address: serializable::MacAddr6(macaddr::MacAddr6::from(variant.address().octets())),
            name: variant.name().to_owned(),
            service_uuid: serializable::Uuid(variant.service()),
            selected_model,
            ambiguous_models,
            is_suggested: variant.is_suggested(),
        }
    }
}

impl fmt::Debug for ModularConnectionVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModularConnectionVariant")
            .field("address", &"<redacted-mac>")
            .field("name", &"<redacted-name>")
            .field("service_uuid", &self.service_uuid.0)
            .field("selected_model", &self.selected_model)
            .field("ambiguous_models", &self.ambiguous_models)
            .field("is_suggested", &self.is_suggested)
            .finish()
    }
}

/// A successful discovery result bound to its search generation.
///
/// The snapshot is opaque to Kotlin: its variants are read through the
/// exported methods and `ModularDiscovery::validate` checks that it still
/// belongs to this instance and the current search.
#[derive(uniffi::Object)]
pub struct ModularDiscoverySnapshot {
    snapshot: DiscoverySnapshot,
}

#[uniffi::export]
impl ModularDiscoverySnapshot {
    /// Sequence number of the search that produced this result.
    pub fn generation(&self) -> u64 {
        self.snapshot.generation().sequence()
    }

    /// Compatible connection variants in display order.
    pub fn variants(&self) -> Vec<ModularConnectionVariant> {
        self.snapshot
            .variants()
            .iter()
            .cloned()
            .map(ModularConnectionVariant::from)
            .collect()
    }

    /// Returns the variant for a platform address, when present.
    pub fn variant_for_address(
        &self,
        mac_address: serializable::MacAddr6,
    ) -> Option<ModularConnectionVariant> {
        self.snapshot
            .variant_for_address(RedactedMac::from_octets(mac_address.0.into_array()))
            .cloned()
            .map(ModularConnectionVariant::from)
    }
}

/// Shared discovery over one platform source.
#[derive(uniffi::Object)]
pub struct ModularDiscovery {
    discovery: Discovery,
    runtime: Mutex<Option<Arc<Runtime>>>,
}

#[uniffi::export]
impl ModularDiscovery {
    /// Creates discovery over a platform source without starting a search or a runtime.
    #[uniffi::constructor]
    pub fn new(source: Arc<dyn ModularDiscoverySource>) -> Arc<Self> {
        Arc::new(Self {
            discovery: Discovery::from_source(Arc::new(ForeignDiscoverySource { source })),
            runtime: Mutex::new(None),
        })
    }

    /// Runs one discovery search.
    ///
    /// Starting a search supersedes any earlier in-flight search, which returns
    /// `Cancelled` or `Stale`. An empty platform answer or a filter that removes
    /// every device is `Empty`. No demonstration device is substituted for any
    /// refusal.
    pub fn search(
        &self,
        request: ModularDiscoveryRequest,
    ) -> Result<Arc<ModularDiscoverySnapshot>, ModularDiscoveryError> {
        let runtime = self.runtime()?;
        let snapshot = runtime.block_on(self.discovery.search(request.into()))?;
        Ok(Arc::new(ModularDiscoverySnapshot { snapshot }))
    }

    /// Cancels the current search. A pending search returns `Cancelled` and its platform future is dropped.
    pub fn cancel(&self) {
        self.discovery.cancel();
    }

    /// Checks that a snapshot still belongs to this discovery instance and the current search.
    ///
    /// A snapshot from another instance, a later search, or a search superseded
    /// by cancellation is rejected as `Stale`.
    pub fn validate(
        &self,
        snapshot: Arc<ModularDiscoverySnapshot>,
    ) -> Result<(), ModularDiscoveryError> {
        self.discovery
            .validate(&snapshot.snapshot)
            .map_err(ModularDiscoveryError::from)
    }
}

impl ModularDiscovery {
    fn runtime(&self) -> Result<Arc<Runtime>, ModularDiscoveryError> {
        let mut guard = lock(&self.runtime);
        if let Some(runtime) = guard.as_ref() {
            return Ok(Arc::clone(runtime));
        }
        let runtime = Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .thread_name("openscl4-discovery")
                .build()
                .map_err(|_| ModularDiscoveryError::RuntimeUnavailable)?,
        );
        *guard = Some(Arc::clone(&runtime));
        Ok(runtime)
    }
}

/// Returns the demonstration connection descriptor of the only model the Android modular session can open as a demo.
///
/// A demonstration record of any other model cannot be served by the modular
/// bridge, so the add flow offers no virtual device for it. The descriptor is
/// the shared demo address and the localized model name the legacy demo list
/// uses, so the stored record keeps the same format as an installed 1.x
/// database.
#[uniffi::export]
pub fn modular_demo_descriptor(
    model: serializable::DeviceModel,
) -> Option<serializable::ConnectionDescriptor> {
    let model = model.0;
    if model != DeviceModel::SoundcoreA3954 {
        return None;
    }
    Some(serializable::ConnectionDescriptor(ConnectionDescriptor {
        name: model.translate(),
        mac_address: model.demo_mac_address(),
    }))
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
