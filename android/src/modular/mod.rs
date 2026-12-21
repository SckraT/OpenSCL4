//! UniFFI bridge for the modular-session Android pilot.
//!
//! The bridge owns one `SessionHandle` created with `ReconnectPolicy::External`
//! and publishes its typed revisions to one foreign listener. Kotlin receives
//! confirmed snapshots through the listener and write results from the exported
//! method calls; the session itself stays inside Rust.
//!
//! A published snapshot carries the settings the pilot exposes — the sound-mode
//! options with their positions, the equalizer curve, the LDAC flag and the
//! remembered source tokens — with the write admission the shared core derives
//! from the same confirmed state. The adapter only translates those core values
//! into boundary records; it keeps no client-side copy of a capability or
//! availability rule. Addresses, serial numbers and peer names never cross this
//! boundary.

mod catalog;
#[cfg(test)]
mod catalog_tests;
mod discovery;
#[cfg(test)]
mod discovery_tests;
#[cfg(test)]
mod parity_a3028_a3029_tests;
#[cfg(test)]
mod parity_a3909_tests;
#[cfg(test)]
mod parity_a3931_a3935_tests;
#[cfg(test)]
mod parity_a3951_tests;
#[cfg(test)]
mod parity_a3955_tests;
#[cfg(test)]
mod parity_contract;
#[cfg(test)]
mod parity_tests;
#[cfg(test)]
mod profile_tests;
mod profiles;
mod rfcomm;
#[cfg(test)]
mod rfcomm_tests;
mod saved_devices;
#[cfg(test)]
mod saved_devices_tests;
mod service;
#[cfg(test)]
mod tests;
mod types;
