//! Every registered driver must be reachable through the public discovery rules.

#[cfg(test)]
mod tests {
    use openscl4_models::registry::DRIVERS;
    use openscq30_lib::{available_models, model_code};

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
}
