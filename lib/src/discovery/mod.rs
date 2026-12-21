//! Platform-independent Bluetooth discovery for adding a device.
//!
//! A platform adapter implements [`DiscoverySource`] and reports devices with
//! their names, addresses and RFCOMM service UUIDs; this module applies the
//! shared model and service selection rules and returns typed connection
//! variants. It is separate from reading saved devices and from opening a
//! management session: it never creates `OpenSCQ30Session`, builds a legacy
//! device registry or opens a connection.
//!
//! Every search has a generation bound to its [`Discovery`] instance. Cancelling
//! or starting another search invalidates the previous result, and
//! [`Discovery::validate`] rejects a stale snapshot before a client attaches it
//! to a new target. Refusals (permission, Bluetooth off, empty list,
//! cancellation, stale result) are returned as [`DiscoveryError`] without
//! substituting a demonstration device. Addresses and Bluetooth names are
//! redacted in debug output and errors.

mod rules;
mod source;
mod stub;
#[cfg(test)]
mod tests;

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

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

static NEXT_INSTANCE_ID: AtomicU64 = AtomicU64::new(1);

/// One compatible connection variant for adding a discovered device.
///
/// The address keeps the platform selected target; the service and model carry
/// the shared selection result. `suggested` is true only when the resolved
/// model equals the requested model. The `Debug` output redacts the address and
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
            requested_model.is_some_and(|requested| model.selected_model() == Some(requested));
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

    /// Whether the device resolves to the model requested by the caller,
    /// sharing the same model and service resolution as the connection target.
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
    /// libcosmic GUI search box. A Desktop caller that shows every discovered
    /// device leaves this unset.
    pub name_query: Option<String>,
    /// The model chosen in the add dialog; devices resolving to it are suggested.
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

    /// Marks devices resolving to the chosen model as suggested.
    ///
    /// `available_models()` excludes `SoundcoreDevelopment`. Requesting it is
    /// accepted, but no discovered device resolves to it and `suggested` stays
    /// `false`; callers iterate the public models from `available_models()`.
    /// This is a known limitation for the #493 client migration.
    pub fn with_requested_model(mut self, model: DeviceModel) -> Self {
        self.requested_model = Some(model);
        self
    }
}

/// Opaque generation of one discovery search.
///
/// A generation carries the owning [`Discovery`] instance as well as the
/// sequence, so equal sequence numbers from independent instances are not
/// interchangeable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SearchGeneration {
    instance: u64,
    sequence: u64,
}

impl SearchGeneration {
    /// Returns the generation's sequence number.
    pub fn sequence(self) -> u64 {
        self.sequence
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
    instance: u64,
    generation: watch::Sender<GenerationState>,
}

/// Cancellable discovery search over a platform source.
///
/// Cloning shares the same instance and generation state, like a session
/// handle: a search started from one clone supersedes a search started earlier
/// on another, and a snapshot from one instance does not validate on another.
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
            state: Arc::new(DiscoveryState {
                instance: NEXT_INSTANCE_ID.fetch_add(1, Ordering::Relaxed),
                generation,
            }),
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
        // Subscribe before publishing the new generation and check the baseline
        // after publishing: a cancellation racing between publishing and waiting
        // is then observed either by the baseline check or by `changed()`.
        let mut superseded = self.state.generation.subscribe();
        let mut sequence = 0;
        self.state.generation.send_modify(|state| {
            state.sequence = state.sequence.wrapping_add(1);
            state.cancelled = false;
            sequence = state.sequence;
        });
        let started = *superseded.borrow_and_update();
        if started.sequence != sequence || started.cancelled {
            return Err(interruption(started));
        }
        let outcome = tokio::select! {
            biased;
            () = async {
                let _ = superseded.changed().await;
            } => return Err(interruption(*superseded.borrow())),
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
            generation: SearchGeneration {
                instance: self.state.instance,
                sequence,
            },
            variants,
        })
    }

    /// Checks that a snapshot still belongs to this discovery instance and the
    /// current search.
    ///
    /// A snapshot from another [`Discovery`] instance, a later search, or a
    /// search superseded by cancellation is rejected as
    /// [`DiscoveryError::Stale`].
    pub fn validate(&self, snapshot: &DiscoverySnapshot) -> Result<(), DiscoveryError> {
        if snapshot.generation.instance != self.state.instance {
            return Err(DiscoveryError::Stale);
        }
        let current = *self.state.generation.borrow();
        if current.sequence == snapshot.generation.sequence && !current.cancelled {
            Ok(())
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
