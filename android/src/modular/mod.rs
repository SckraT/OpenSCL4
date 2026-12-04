//! UniFFI bridge for the modular-session Android pilot.
//!
//! The bridge owns one `SessionHandle` created with `ReconnectPolicy::External`
//! and publishes its typed revisions to one foreign listener. Kotlin receives
//! confirmed snapshots through the listener and write results from the exported
//! method calls; the session itself stays inside Rust.

mod service;
#[cfg(test)]
mod tests;
mod types;
