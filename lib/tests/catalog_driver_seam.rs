//! Agreement between the separated device-model catalog, the modular driver
//! registry and the discovery rules.
//!
//! The catalog, the registry and the rules are changed by different pull
//! requests, so neither side's own tests can prove that they still agree. A
//! registered driver without a public catalog model, or a public model without
//! a driver, would silently drop a device from discovery while every
//! single-owner suite stays green.

use std::collections::BTreeSet;

use openscl4_models::registry::{DRIVERS, by_code};
use openscq30_lib::{DeviceModel, available_models, driver_for_model, model_code};

#[test]
fn every_registered_driver_is_reachable_from_the_public_catalog() {
    let models = available_models();
    for driver in DRIVERS {
        let code = driver.code();
        let model = models
            .iter()
            .copied()
            .find(|model| model_code(*model) == code)
            .unwrap_or_else(|| panic!("no public catalog model carries the driver code {code}"));
        assert_eq!(
            driver_for_model(model),
            Some(driver),
            "the catalog model of {code} resolves to another driver",
        );
        assert_eq!(by_code(code), Some(driver), "the registry lost {code}");
    }
}

#[test]
fn every_public_model_has_a_unique_code_and_a_registered_driver() {
    let models = available_models();
    assert_eq!(
        models.len(),
        DRIVERS.len(),
        "the public catalog and the modular registry disagree on the model count",
    );
    assert!(!models.contains(&DeviceModel::SoundcoreDevelopment));
    let mut codes = BTreeSet::new();
    for &model in &models {
        let code = model_code(model);
        assert!(!code.is_empty(), "empty public code for {model:?}");
        assert!(codes.insert(code), "duplicate public code {code}");
        assert!(
            driver_for_model(model).is_some(),
            "no modular driver for {code}",
        );
    }
}
