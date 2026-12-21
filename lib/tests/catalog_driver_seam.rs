//! Seams between the device-model catalog, the modular driver registry, the
//! discovery rules and the stored model names.
//!
//! The catalog and the registry are already tied together by
//! `lib/src/device_model.rs`
//! (`public_models_map_one_to_one_to_the_modular_registry`), and the rules
//! layer is pinned to the forty public codes by
//! `lib/src/discovery/tests.rs::available_models_are_the_forty_registered_catalog_codes`.
//! Neither owner runs the other side's code, so both directions across the
//! seam are asserted here:
//!
//! * every driver registered in `openscl4_models::registry::DRIVERS` is
//!   reachable through the public discovery surface. The two owners above
//!   imply it together, but neither suite runs both halves, so a registered
//!   driver that nothing exposes cannot disappear from discovery unnoticed;
//! * every model the rules expose survives the stored-name round trip that
//!   `cli/src/session.rs::storage_model` performs (`DeviceModel::from_str` on
//!   `"Soundcore" + code`). No predecessor composes the production
//!   `model_code` with `from_str`, so a catalog variant whose code lost that
//!   prefix fails here instead of at the CLI boundary.

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use openscl4_models::registry::DRIVERS;
    use openscq30_lib::{DeviceModel, available_models, model_code};

    #[test]
    fn every_registered_driver_is_reachable_through_the_public_discovery_surface() {
        let exposed = available_models();
        for driver in DRIVERS {
            let code = driver.code();
            assert!(
                exposed.iter().any(|model| model_code(*model) == code),
                "no model exposed by the discovery rules carries the registered driver {code}",
            );
        }
    }

    #[test]
    fn every_exposed_model_survives_the_stored_name_round_trip() {
        for model in available_models() {
            let stored = format!("Soundcore{}", model_code(model));
            assert_eq!(
                DeviceModel::from_str(&stored).ok(),
                Some(model),
                "{model:?} does not resolve back from its stored name {stored}",
            );
        }
    }
}
