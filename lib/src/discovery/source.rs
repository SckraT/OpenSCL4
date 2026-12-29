//! Platform discovery contract and redacted device records.

use std::fmt;

use async_trait::async_trait;
use uuid::Uuid;

/// A device address whose diagnostic formatting hides the address.
///
/// This is a deliberate local duplicate of `openscl4_transport::RedactedMac`.
/// `openscq30-lib` does not depend on `openscl4-transport` directly and the
/// library manifest is out of scope for #489, so the portable discovery module
/// keeps the same redaction contract without changing manifests. Keep
/// `from_octets`, `octets`, `Debug` and `Display` identical to
/// `core/crates/transport/src/lib.rs`; the golden test
/// `redacted_mac_matches_the_transport_golden_contract` pins the literal
/// outputs so the two copies cannot drift silently.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct RedactedMac([u8; 6]);

impl RedactedMac {
    /// Wraps the six bytes returned by Bluetooth discovery.
    pub const fn from_octets(octets: [u8; 6]) -> Self {
        Self(octets)
    }

    /// Returns the bytes needed by a transport to address the device.
    pub const fn octets(self) -> [u8; 6] {
        self.0
    }
}

impl fmt::Debug for RedactedMac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted-mac>")
    }
}

impl fmt::Display for RedactedMac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// Typed reason a discovery search could not return connection variants.
///
/// The variants deliberately carry no Bluetooth address, device name, serial
/// or platform message: they are passed to clients, logs and reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum DiscoveryError {
    /// The platform refused Bluetooth access.
    #[error("Bluetooth permission denied")]
    PermissionDenied,
    /// The Bluetooth adapter is off or disabled.
    #[error("Bluetooth is disabled")]
    BluetoothDisabled,
    /// The platform discovery capability is unavailable.
    #[error("Bluetooth discovery is unavailable")]
    Unavailable,
    /// The platform returned no devices, or the request filtered all of them out.
    #[error("no Bluetooth devices found")]
    Empty,
    /// The caller cancelled the search.
    #[error("discovery was cancelled")]
    Cancelled,
    /// A newer search, cancellation or another instance superseded this result.
    #[error("discovery result is stale")]
    Stale,
}

/// One Bluetooth device as reported by platform discovery.
///
/// The platform adapter owns permissions, adapter state and enumeration. This
/// record only carries the address and the metadata needed to choose a model
/// and an RFCOMM service. Its `Debug` output redacts the address and name.
#[derive(Clone, PartialEq, Eq)]
pub struct DiscoveredDevice {
    address: RedactedMac,
    name: String,
    services: Vec<Uuid>,
}

impl DiscoveredDevice {
    /// Creates a discovered device record from platform-reported data.
    pub fn new(
        address: RedactedMac,
        name: impl Into<String>,
        services: impl IntoIterator<Item = Uuid>,
    ) -> Self {
        Self {
            address,
            name: name.into(),
            services: services.into_iter().collect(),
        }
    }

    /// Returns the address, redacted in every formatting context.
    pub fn address(&self) -> RedactedMac {
        self.address
    }

    /// Returns the Bluetooth name shown by the platform.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the RFCOMM service UUIDs reported by the platform.
    pub fn services(&self) -> &[Uuid] {
        &self.services
    }
}

impl fmt::Debug for DiscoveredDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DiscoveredDevice")
            .field("address", &self.address)
            .field("name", &"<redacted-name>")
            .field("service_count", &self.services.len())
            .finish()
    }
}

/// Platform discovery source.
///
/// Implementations own Bluetooth permissions, adapter state and enumeration
/// and return devices with their service UUIDs. They never open a socket,
/// build a legacy registry or create a management session.
#[async_trait]
pub trait DiscoverySource: Send + Sync + 'static {
    /// Enumerates the devices currently available to the platform.
    async fn discover(&self) -> Result<Vec<DiscoveredDevice>, DiscoveryError>;
}

#[async_trait]
impl<T> DiscoverySource for std::sync::Arc<T>
where
    T: DiscoverySource + ?Sized,
{
    async fn discover(&self) -> Result<Vec<DiscoveredDevice>, DiscoveryError> {
        (**self).discover().await
    }
}
