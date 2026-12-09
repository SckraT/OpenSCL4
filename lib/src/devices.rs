// The release client's shared rules (`crate::client`) read a few legacy registration tables from `soundcore` (the
// factory preset words), so the modules on that path must be reachable from their sibling `client` module. `devices`
// is a private module, so these `pub` declarations add nothing to the crate's external API; `pub(crate)` on them is
// rejected by the workspace `redundant_pub_crate` lint because the effective visibility would be the same, and a
// narrower `pub(super)` cannot reach the sibling module. `cargo clippy -p openscq30-lib --all-targets -- -D warnings`
// keeps this honest.
pub mod soundcore;

mod device_model;
pub use device_model::*;
