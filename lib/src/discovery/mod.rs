//! Platform-independent Bluetooth discovery for adding a device.
//!
//! A platform adapter implements [`DiscoverySource`] and reports devices with
//! their names, addresses and RFCOMM service UUIDs; this module applies the
//! shared model and service selection rules and returns typed connection
//! variants. It is separate from reading saved devices and from opening a
//! management session: it never creates `OpenSCQ30Session`, builds a legacy
//! device registry or opens a connection.
//!
//! Every search has a generation. Cancelling or starting another search
//! invalidates the previous result, and [`Discovery::validate`] rejects a stale
//! snapshot before a client attaches it to a new target. Refusals (permission,
//! Bluetooth off, empty list, cancellation, stale result) are returned as
//! [`DiscoveryError`] without substituting a demonstration device. Addresses and
//! Bluetooth names are redacted in debug output and errors.

mod rules;
mod source;
mod stub;
#[cfg(test)]
mod tests;

use std::{fmt, sync::Arc};

use tokio::sync::watch;
use uuid::Uuid;

use crate::device_model::DeviceModel;

pub use rules::{
    ModelResolution, SERIAL_PORT_UUID, ServiceSelection, available_models, driver_for_model,
    is_soundcore_vendor_service, matches_name_query, model_code, model_matches_name, resolve_model,
    select_service,
};
pub use source::{DiscoveredDevice, DiscoveryError, DiscoverySource, RedactedMac};
pub use stub::{StubDiscoveryGate, StubDiscoverySource};

/// One compatible connection variant for adding a discovered device.
///
/// The address keeps the platform selected target; the service and model carry
/// the shared selection result. The `Debug` output redacts the address and
/// Bluetooth name.
#[derive(Clone, PartialEq, Eq)]
pub struct ConnectionVariant {
    address: RedactedMac,
    name: String,
    service: Uuid,
    model: ModelResolution,
    suggested: bool,
}

impl ConnectionVariant {
    fn from_device(device: DiscoveredDevice, requested_model: Option<DeviceModel>) -> Self {
        let (service, model) = rules::resolve_parts(device.name(), device.services());
        let suggested =
            requested_model.is_some_and(|model| model_matches_name(model, device.name()));
        Self {
            address: device.address(),
            name: device.name().to_owned(),
            service,
            model,
            suggested,
        }
    }

    /// Returns the device address, redacted in every formatting context.
    pub fn address(&self) -> RedactedMac {
        self.address
    }

    /// Returns the Bluetooth name displayed by the platform.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the RFCOMM service selected for the connection.
    pub fn service(&self) -> Uuid {
        self.service
    }

    /// Returns the resolved public model or its typed unknown/ambiguous outcome.
    pub fn model(&self) -> &ModelResolution {
        &self.model
    }

    /// Whether the device name matches the model requested by the caller,
    /// preserving the previous add-dialog suggestion.
    pub fn is_suggested(&self) -> bool {
        self.suggested
    }
}

impl fmt::Debug for ConnectionVariant {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectionVariant")
            .field("address", &self.address)
            .field("name", &"<redacted-name>")
            .field("service", &self.service)
            .field("model", &self.model)
            .field("suggested", &self.suggested)
            .finish()
    }
}

/// Options for one discovery search.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiscoveryRequest {
    /// Optional case-insensitive device-name substring, matching the previous
    /// search box.
    pub name_query: Option<String>,
    /// The model chosen in the add dialog; matching devices are marked suggested.
    pub requested_model: Option<DeviceModel>,
}

impl DiscoveryRequest {
    /// Creates an unrestricted request.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the case-insensitive device-name filter.
    pub fn with_name_query(mut self, query: impl Into<String>) -> Self {
        self.name_query = Some(query.into());
        self
    }

    /// Marks devices matching the chosen model as suggested.
    pub fn with_requested_model(mut self, model: DeviceModel) -> Self {
        self.requested_model = Some(model);
        self
    }
}

/// Opaque generation of one discovery search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SearchGeneration(u64);

impl SearchGeneration {
    /// Returns the generation's sequence number.
    pub fn sequence(self) -> u64 {
        self.0
    }
}

/// A successful discovery result bound to its search generation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoverySnapshot {
    generation: SearchGeneration,
    variants: Vec<ConnectionVariant>,
}

impl DiscoverySnapshot {
    /// Returns the search generation this result belongs to.
    pub fn generation(&self) -> SearchGeneration {
        self.generation
    }

    /// Returns the compatible connection variants in display order.
    pub fn variants(&self) -> &[ConnectionVariant] {
        &self.variants
    }

    /// Returns the variant for a platform address, when present.
    pub fn variant_for_address(&self, address: RedactedMac) -> Option<&ConnectionVariant> {
        self.variants
            .iter()
            .find(|variant| variant.address() == address)
    }

    /// Consumes the snapshot and returns its variants.
    pub fn into_variants(self) -> Vec<ConnectionVariant> {
        self.variants
    }
}

#[derive(Clone, Copy, Debug)]
struct GenerationState {
    sequence: u64,
    cancelled: bool,
}

struct DiscoveryState {
    generation: watch::Sender<GenerationState>,
}

/// Cancellable discovery search over a platform source.
///
/// Cloning shares the same generation state, like a session handle: a search
/// started from one clone supersedes a search started earlier on another.
#[derive(Clone)]
pub struct Discovery {
    source: Arc<dyn DiscoverySource>,
    state: Arc<DiscoveryState>,
}

impl Discovery {
    /// Creates discovery over a platform source.
    pub fn new(source: impl DiscoverySource + 'static) -> Self {
        Self::from_source(Arc::new(source))
    }

    /// Creates discovery over a shared platform source.
    pub fn from_source(source: Arc<dyn DiscoverySource>) -> Self {
        let (generation, _) = watch::channel(GenerationState {
            sequence: 0,
            cancelled: false,
        });
        Self {
            source,
            state: Arc::new(DiscoveryState { generation }),
        }
    }

    /// Cancels the current search. A pending search returns
    /// [`DiscoveryError::Cancelled`] and its platform future is dropped.
    pub fn cancel(&self) {
        self.state.generation.send_modify(|state| {
            state.sequence = state.sequence.wrapping_add(1);
            state.cancelled = true;
        });
    }

    /// Runs one discovery search.
    ///
    /// Starting a search supersedes any earlier in-flight search, which returns
    /// [`DiscoveryError::Stale`]. An empty platform answer or a filter that
    /// removes every device is [`DiscoveryError::Empty`]. A demonstration device
    /// is never substituted for any refusal.
    pub async fn search(
        &self,
        request: DiscoveryRequest,
    ) -> Result<DiscoverySnapshot, DiscoveryError> {
        let mut sequence = 0;
        self.state.generation.send_modify(|state| {
            state.sequence = state.sequence.wrapping_add(1);
            state.cancelled = false;
            sequence = state.sequence;
        });
        let mut superseded = self.state.generation.subscribe();
        let outcome = tokio::select! {
            biased;
            () = async {
                let _ = superseded.changed().await;
            } => return Err(interruption(*superseded.borrow_and_update())),
            result = self.source.discover() => result,
        };

        let current = *self.state.generation.borrow();
        if current.sequence != sequence || current.cancelled {
            return Err(interruption(current));
        }
        let devices = outcome?;
        if devices.is_empty() {
            return Err(DiscoveryError::Empty);
        }

        let query = request.name_query.as_deref();
        let mut variants: Vec<ConnectionVariant> = devices
            .into_iter()
            .map(|device| ConnectionVariant::from_device(device, request.requested_model))
            .filter(|variant| query.is_none_or(|query| matches_name_query(variant.name(), query)))
            .collect();
        if variants.is_empty() {
            return Err(DiscoveryError::Empty);
        }
        variants.sort_by_key(|variant| !variant.is_suggested());
        Ok(DiscoverySnapshot {
            generation: SearchGeneration(sequence),
            variants,
        })
    }

    /// Checks that a snapshot still belongs to the current search.
    ///
    /// A later search makes the snapshot [`DiscoveryError::Stale`]; cancelling
    /// makes it [`DiscoveryError::Cancelled`].
    pub fn validate(&self, snapshot: &DiscoverySnapshot) -> Result<(), DiscoveryError> {
        let current = *self.state.generation.borrow();
        if current.sequence == snapshot.generation.0 {
            if current.cancelled {
                Err(DiscoveryError::Cancelled)
            } else {
                Ok(())
            }
        } else if current.cancelled {
            Err(DiscoveryError::Cancelled)
        } else {
            Err(DiscoveryError::Stale)
        }
    }
}

fn interruption(state: GenerationState) -> DiscoveryError {
    if state.cancelled {
        DiscoveryError::Cancelled
    } else {
        DiscoveryError::Stale
    }
}
