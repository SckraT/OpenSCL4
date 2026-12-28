// --- clippy::type_complexity ---
// Until this is resolved, there's not really a good workaround for having big types
// https://github.com/rust-lang/rust/issues/8995
// --- async_fn_in_trait ---
// This crate should not be used outside of this git repository, so breaking api changes are fine.
#![allow(clippy::type_complexity, async_fn_in_trait)]
mod api;
pub mod client;
#[cfg(feature = "legacy-protocol")]
mod connection_backend;
mod connection_descriptor;
mod device_model;
#[cfg(feature = "legacy-protocol")]
mod devices;
pub mod discovery;
pub mod i18n;
pub(crate) mod macros;
pub(crate) mod serialization;
pub mod storage;
pub mod util;

pub use api::*;
#[cfg(feature = "legacy-protocol")]
pub use connection_backend::*;
pub use connection_descriptor::ConnectionDescriptor;
pub use device_model::DeviceModel;
pub use discovery::{
    ConnectionVariant, DiscoveredDevice, Discovery, DiscoveryError, DiscoveryRequest,
    DiscoverySnapshot, DiscoverySource, ModelResolution, RedactedMac, SERIAL_PORT_UUID,
    SearchGeneration, ServiceSelection, StubDiscoveryGate, StubDiscoverySource, available_models,
    driver_for_model, is_soundcore_vendor_service, matches_name_query, model_code,
    model_matches_name, resolve_model, select_service,
};

extern crate self as openscq30_lib;
