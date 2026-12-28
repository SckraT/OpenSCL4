#[cfg(feature = "legacy-protocol")]
pub mod connection;
#[cfg(feature = "legacy-protocol")]
pub mod device;
pub mod equalizer_profiles;
#[cfg(feature = "legacy-protocol")]
pub mod quick_presets;
#[cfg(feature = "legacy-protocol")]
mod session;
pub mod settings;
#[cfg(feature = "legacy-protocol")]
pub use session::*;
